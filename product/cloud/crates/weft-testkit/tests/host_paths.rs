//! Host paths, deployer paths and data links of an architecture on its node
//! (`story:slot-node-host-paths`).
//!
//! A node reports its deployer (user name, home, runtime directory) when it opens its session
//! (`weft.nodes.OpenNodeSession`, `deployer`). An instance of a process workload placed on that
//! node is created with each `${home}` and `${runtime_dir}` of its command words, environment
//! values and host paths written as that deployer's, and `run_as: deployer` as the deployer's user
//! name. The node agent checks each host path before the start: a missing `rw` directory is made,
//! a path it cannot read, or write under `rw`, stops the start and names the path. The data links
//! of the architecture are recorded with their direction (`weft.architecture.Link.data`).
//!
//! The control host's controller loop places the instances; the node agent's follower runs in this
//! test process with the in-memory `workloads` stub, so nothing runs on the host. The deployer's
//! home is a temporary directory of the test. No substrate daemon, no network beyond loopback.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use weft_agent::follow::Follower;
use weft_agent::report::Report;
use weft_client::{Client, Expect};
use weft_impl::behaviour::{ComponentStorage, NodeSessionStorage, WorkloadStorage};
use weft_impl::context::{mint, timestamp};
use weft_impl::Ports;
use weft_platform::local::stub::{StubEvent, StubWorkloads};
use weft_platform::node::{Exec, ExecError, ExecState, Exited, HostVolume, Process, Workloads};
use weft_platform::Refusal;
use weft_testkit::cloudspec::{self, ProcessWorld};
use weft_testkit::steps::{self, CONTROL_PLANE, NODE_AGENT, OPERATOR};
use weft_testkit::{ControlHost, TempDir};
use weft_types::nodes::Deployer;

/// How long a step of a test may take: the controllers place an instance and the follower starts
/// it.
const LIMIT: Duration = Duration::from_secs(20);

/// The time between two passes of the follower.
pub(crate) const PASS: Duration = Duration::from_millis(20);

/// The deployer's user name on the node.
const USER: &str = "u";

/// A control host with zone `z1`, the default cluster of minimum isolation `None`, pools
/// `build-nodes` and `hosts`, the tenant path, formation `site` pinned to the cluster, its
/// environment and the process artifact and runtime.
pub(crate) struct World {
    pub(crate) host: ControlHost,
    pub(crate) cloud_id: String,
    pub(crate) client: Client,
    pub(crate) process: ProcessWorld,
    pub(crate) build_nodes: String,
    pub(crate) hosts: String,
    /// The name of each node [`World::node`] made, by identity: a host placement names a node by
    /// its name (`story:placement-host-by-name`), [`World::name_of`].
    names: RefCell<BTreeMap<String, String>>,
}

impl World {
    pub(crate) fn new() -> Self {
        Self::new_with(&[])
    }

    /// As [`World::new`], the control host started with `args` added
    /// ([`ControlHost::start_with`]).
    pub(crate) fn new_with(args: &[&str]) -> Self {
        Self::start(args, steps::record_account_scope)
    }

    /// As [`World::new_with`], the account acting in the platform's own scope
    /// ([`steps::record_platform_scope`], cloudspec 7cc0c24): its parts are parts of the platform,
    /// the grantees of a `Platform` secret, and its secrets are the ones the providers read.
    pub(crate) fn new_platform_with(args: &[&str]) -> Self {
        Self::start(args, steps::record_platform_scope)
    }

    fn start(args: &[&str], scope: fn(&Client, &str) -> String) -> Self {
        let host = ControlHost::start_with(args);
        let client = host.client();
        let cloud_id = steps::create_cloud(&client);
        steps::declare_zone(&client, &cloud_id, "z1");
        steps::define_priority_class(&client);
        let pool = |name: &str| {
            let body = operator(
                &client,
                "weft.infrastructure.CreateNodePool",
                steps::input::node_pool(&cloud_id, name),
                "created",
            );
            published(&body, "node_pool_id")
        };
        let build_nodes = pool("build-nodes");
        let hosts = pool("hosts");
        let cluster = operator(
            &client,
            "weft.cluster.CreateDefaultCluster",
            json!({"cloud_id": cloud_id, "name": "default", "min_isolation": "None", "zones": ["z1"]}),
            "created",
        );
        let cluster_id = published(&cluster, "cluster_id");
        let tenant_id = steps::create_tenant(&client, "acme");
        let account_id = steps::create_account(&client, &tenant_id);
        let scope_id = scope(&client, &account_id);
        steps::grant_top_quota(&client, &account_id);
        let mut caller = steps::account_caller(&tenant_id, &account_id, &scope_id);
        caller["principal_id"] = json!(mint());
        let formation_id = steps::create_formation(&client, &caller, &scope_id);
        steps::pin_formation(&client, &caller, &scope_id, &cluster_id, &formation_id);
        let environment_id = steps::create_environment(&client, &caller, &formation_id, &scope_id);
        cloudspec::register_process_artifact(&client, &caller, &scope_id);
        let runtime_id = cloudspec::register_process_runtime(&client);
        Self {
            host,
            cloud_id,
            client,
            process: ProcessWorld {
                caller,
                scope_id,
                formation_id,
                environment_id,
                runtime_id,
            },
            build_nodes,
            hosts,
            names: RefCell::new(BTreeMap::new()),
        }
    }

    /// This world with its control host restarted on the same state, `extra` added to its
    /// arguments ([`ControlHost::restart_with`]).
    pub(crate) fn restart_with(mut self, extra: &[&str]) -> Self {
        let host = self.host.restart_with(extra);
        self.client = host.client();
        self.host = host;
        self
    }

    /// The name of the node `node_id` that [`World::node`] made, which a host placement names.
    pub(crate) fn name_of(&self, node_id: &str) -> String {
        self.names
            .borrow()
            .get(node_id)
            .cloned()
            .unwrap_or_else(|| panic!("no node {node_id} made by this world"))
    }

    /// A node of pool `pool`, joined, observed (isolation `None`), with 8 cpu and an open session
    /// that reports `deployer` (`null`: none): its identity.
    pub(crate) fn node(&self, pool: &str, deployer: &Value) -> String {
        self.node_reporting(pool, deployer, &Value::Null)
    }

    /// As [`World::node`], with a session that also reports the named facts `facts`
    /// (`story:slot-node-single-rules`; `null`: none).
    pub(crate) fn node_reporting(&self, pool: &str, deployer: &Value, facts: &Value) -> String {
        let node = steps::provision_pool_node(&self.client, pool);
        self.names
            .borrow_mut()
            .insert(node.node_id.clone(), node.name.clone());
        let joined = steps::join_node(&self.client, &node.node_id, &node.join_token);
        assert_eq!(joined["outcome"], json!("joined"), "{joined}");
        let now = || timestamp(time::OffsetDateTime::now_utc()).0;
        let observed = command(
            &self.client,
            "weft.infrastructure.RecordNodeObservation",
            NODE_AGENT,
            json!({
                "node_id": node.node_id,
                "isolation_facts": {
                    "kvm_present": false,
                    "cgroups_delegated": true,
                    "egress_denied": true,
                    "gpu_passthrough": false,
                    "levels": ["None", "Container"],
                },
                "observed_at": now(),
            }),
        );
        assert_eq!(observed["outcome"], json!("ready"), "{observed}");
        let opened = command(
            &self.client,
            "weft.nodes.OpenNodeSession",
            CONTROL_PLANE,
            json!({
                "node_id": node.node_id,
                "agent_version": "0.1.0",
                "received_at": now(),
                "deployer": deployer,
                "facts": facts,
            }),
        );
        assert_eq!(opened["outcome"], json!("opened"), "{opened}");
        let reported = command(
            &self.client,
            "weft.inventory.ReportNodeCapacity",
            NODE_AGENT,
            json!({
                "node_id": node.node_id,
                "capacity": [{"resource_class": "cpu", "amount": 8}],
                "observed_at": now(),
            }),
        );
        assert_eq!(reported["outcome"], json!("reported"), "{reported}");
        node.node_id
    }

    /// `parts` and `links` submitted, planned, made `Ready` and applied.
    fn apply(&self, parts: &[(&str, Value)], links: &[Value]) -> weft_client::Answer {
        self.process
            .apply(&self.client, &cloudspec::submission_with(parts, links))
    }

    /// The rows of `weft.workloads.Instances` of the workload `workload_id`.
    pub(crate) fn instances_of(&self, workload_id: &str) -> Vec<Value> {
        let list = self
            .client
            .view(
                "weft.workloads.InstanceList",
                &[("workload_id", workload_id)],
            )
            .ok_body(200);
        let ids: Vec<Value> = list["rows"]
            .as_array()
            .expect("rows")
            .iter()
            .map(|row| row["instance_id"].clone())
            .collect();
        let all = self
            .client
            .view("weft.workloads.Instances", &[])
            .ok_body(200);
        all["rows"]
            .as_array()
            .expect("rows")
            .iter()
            .filter(|row| ids.contains(&row["instance_id"]))
            .cloned()
            .collect()
    }
}

/// The deployer a node of the test reports: user [`USER`], its home and runtime directory under
/// `dir` (`home/u`, `run/user/1000`), both made.
pub(crate) fn deployer(dir: &Path) -> (Value, PathBuf) {
    let home = dir.join("home").join(USER);
    let runtime = dir.join("run").join("user").join("1000");
    std::fs::create_dir_all(&home).expect("the home is made");
    std::fs::create_dir_all(&runtime).expect("the runtime directory is made");
    (
        json!({"user": USER, "home": text_of(&home), "runtime_dir": text_of(&runtime)}),
        home,
    )
}

pub(crate) fn text_of(path: &Path) -> String {
    path.to_str().expect("a UTF-8 path").to_owned()
}

/// slot's `slot-daemon` (`docs/design/cloudspec/slot.architecture.yaml` of slot) in scope
/// `scope`: run as `deployer`, a `${home}/` command word and environment value, and two host
/// paths `mount: same` under `rw`, `${home}/` and `${home}/.local/state/slot`.
fn slot_daemon(scope: &str) -> Value {
    json!({
        "kind": "process",
        "in": scope,
        "command": ["${home}/.local/bin/slot", "serve"],
        "environment": {"PATH": "${home}/.cargo/bin:${home}/.local/bin:/usr/bin:/bin"},
        "run_as": {"user": "deployer"},
        "isolation": "none",
        "volumes": [
            {"host_path": "${home}/", "mount": "same", "mode": "rw"},
            {"host_path": "${home}/.local/state/slot", "mount": "same", "mode": "rw"},
        ],
    })
}

/// slot's `node-daemon` in scope `build-node`: a named host user, fixed host paths and port 22.
fn node_daemon() -> Value {
    json!({
        "kind": "process",
        "in": "build-node",
        "command": ["/usr/local/bin/slot", "serve"],
        "run_as": {"user": "build"},
        "isolation": "none",
        "ports": [{"port": 22, "bind": "all", "name": "ssh"}],
        "volumes": [
            {"host_path": "/var/lib/slot-build", "mount": "same", "mode": "rw"},
            {"host_path": "/srv/slot", "mount": "same", "mode": "rw"},
        ],
    })
}

/// slot's two data links: the tree pushed from `agent-session` to `node-daemon`, the products
/// pulled back, both over ssh.
fn data_links() -> Vec<Value> {
    vec![
        json!({"from": "agent-session", "to": "node-daemon", "carries": "tree", "protocol": "ssh", "data": "push"}),
        json!({"from": "node-daemon", "to": "agent-session", "carries": "products", "protocol": "ssh", "data": "pull"}),
    ]
}

/// The parts of slot's architecture the story needs: scope `workstation` on the host `host`,
/// scope `build-node` on pool `build-nodes` (no node joins it here), `slot-daemon` in the
/// workstation, `node-daemon` on the build nodes and the actor `agent-session`.
fn slot_parts(host: &str) -> Vec<(&'static str, Value)> {
    vec![
        (
            "workstation",
            json!({"kind": "scope", "placement": {"host": host}}),
        ),
        (
            "build-node",
            json!({"kind": "scope", "placement": {"pool": "build-nodes"}}),
        ),
        ("slot-daemon", slot_daemon("workstation")),
        ("node-daemon", node_daemon()),
        (
            "agent-session",
            json!({"kind": "remote_agent", "in": "workstation", "external": true, "reach": {"name": "agent-session"}}),
        ),
    ]
}

/// An exec port that runs nothing: a process instance never reaches it.
struct NoExec;

impl Exec for NoExec {
    fn run(&self, _: &Process, _: &mut dyn FnMut(ExecState)) -> Result<Exited, ExecError> {
        Err(Refusal::NotServed {
            operation: "exec in a host-paths test".to_owned(),
        }
        .into())
    }
}

/// Runs the follower of `node_id` on the control host of `world` on a thread of its own, with
/// `stub` as its `workloads` port (the in-memory stub, or another adapter), writing its report to
/// `report`.
pub(crate) fn follow(
    world: &World,
    node_id: &str,
    stub: &'static (dyn Workloads + Sync),
    report: &Path,
) {
    follow_with(world, node_id, stub, &NoExec, report);
}

/// As [`follow`], with `exec` as the follower's `exec` port (`story:slot-node-single-rules`: the
/// port a `Command` check runs through).
pub(crate) fn follow_with(
    world: &World,
    node_id: &str,
    stub: &'static (dyn Workloads + Sync),
    exec: &'static (dyn Exec + Sync),
    report: &Path,
) {
    let client: &'static Client = Box::leak(Box::new(Client::new(world.host.address())));
    let node_id: &'static str = Box::leak(node_id.to_owned().into_boxed_str());
    let open: &'static Mutex<Report> = Box::leak(Box::new(Mutex::new(
        Report::open(report).expect("the report file opens"),
    )));
    std::thread::spawn(move || {
        Follower::new(client, node_id, exec, open)
            .pacing(PASS, 4)
            .workloads(stub)
            .follow()
    });
}

/// The complete lines of the report file at `path`.
pub(crate) fn lines(path: &Path) -> Vec<Value> {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let complete = text.rfind('\n').map_or("", |end| &text[..end]);
    complete
        .lines()
        .map(|line| serde_json::from_str(line).expect("a report line"))
        .collect()
}

/// Waits until `done` holds, at most [`LIMIT`]; `state` says what there was.
pub(crate) fn wait_until(what: &str, state: impl Fn() -> String, done: impl Fn() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(
            start.elapsed() < LIMIT,
            "{what} after {LIMIT:?}: {}",
            state()
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn command(client: &Client, name: &str, actor: &str, input: Value) -> Value {
    client
        .command(name, actor, json!({}), input)
        .expect("the control host answers")
        .body
}

pub(crate) fn operator(client: &Client, name: &str, input: Value, outcome: &str) -> Value {
    let body = command(client, name, OPERATOR, input);
    assert_eq!(body["outcome"], json!(outcome), "{name}: {body}");
    body
}

fn published(body: &Value, field: &str) -> String {
    body["published"][0]["payload"][field]
        .as_str()
        .unwrap_or_else(|| panic!("no {field} in {body}"))
        .to_owned()
}

/// The workload of the part `part` in the apply answer `applied`.
pub(crate) fn workload_of(applied: &Value, part: &str) -> String {
    applied["parts"]
        .as_array()
        .expect("parts")
        .iter()
        .find(|row| row["part"] == part)
        .and_then(|row| row["workload_id"].as_str())
        .unwrap_or_else(|| panic!("no part {part} in {applied}"))
        .to_owned()
}

/// The story's acceptance. slot's `slot-daemon`, run as `deployer` with a `${home}/` command word
/// and two `mount: same` host paths under `rw`, applied in a scope placed on a node whose session
/// reports deployer `u`: its instance starts on that node with the command, the environment and
/// both paths in `u`'s home there, as user `u`, and the missing `${home}/.local/state/slot` is made
/// before the start. slot's two data links are recorded, the tree as `Push` and the products as
/// `Pull`, both over `Ssh`.
#[test]
fn a_deployer_process_runs_with_its_paths_in_the_deployers_home_and_its_data_links_are_recorded() {
    let dir = TempDir::new();
    let (deployer, home) = deployer(dir.path());
    let home_text = text_of(&home);
    let w = World::new();
    let workstation = w.node(&w.hosts, &deployer);
    let answer = w.apply(&slot_parts(&w.name_of(&workstation)), &data_links());
    assert_eq!(answer.status, 202, "{}", answer.body);
    let slot_daemon = workload_of(&answer.body, "slot-daemon");

    let stub: &'static StubWorkloads = Box::leak(Box::new(StubWorkloads::new()));
    let report = dir.path().join("report.jsonl");
    follow(&w, &workstation, stub, &report);
    wait_until(
        "the slot-daemon instance does not read Running",
        || {
            format!(
                "{:?} {:?} {:?}",
                w.instances_of(&slot_daemon),
                stub.events(),
                lines(&report)
            )
        },
        || {
            w.instances_of(&slot_daemon)
                .iter()
                .any(|row| row["state"] == "Running" && row["node_id"] == json!(workstation))
        },
    );
    let events = stub.events();
    let started: Vec<_> = events
        .iter()
        .filter_map(|event| match event {
            StubEvent::Started { spec, .. } => Some(spec.as_ref().clone()),
            _ => None,
        })
        .collect();
    assert_eq!(started.len(), 1, "{events:?}");
    let spec = &started[0];
    assert_eq!(
        spec.argv,
        vec![format!("{home_text}/.local/bin/slot"), "serve".to_owned()]
    );
    assert_eq!(
        spec.env.get("PATH").map(String::as_str),
        Some(format!("{home_text}/.cargo/bin:{home_text}/.local/bin:/usr/bin:/bin").as_str())
    );
    assert_eq!(spec.run_as.as_deref(), Some(USER));
    let state = home.join(".local/state/slot");
    assert_eq!(
        spec.volumes,
        vec![
            HostVolume::new(format!("{home_text}/"), format!("{home_text}/"), true),
            HostVolume::new(&state, &state, true),
        ]
    );
    assert!(
        home.join(".local/state/slot").is_dir(),
        "the missing rw directory was not made: {:?}",
        lines(&report)
    );

    let mut w = w;
    w.host.stop();
    let ports = Ports::open(&w.host.state_path()).expect("the state file opens");
    let names: BTreeMap<String, String> = ComponentStorage::list(&ports)
        .into_iter()
        .map(|row| (row.data.component_id.0 .0, row.data.name.0))
        .collect();
    let mut links: Vec<(String, String, String, String)> = weft_impl::links::list(&ports)
        .into_iter()
        .map(|row| {
            (
                names[&row.data.caller_component_id.0 .0].clone(),
                names[&row.data.target_component_id.0 .0].clone(),
                format!("{:?}", row.data.protocol),
                format!("{:?}", row.data.data),
            )
        })
        .collect();
    links.sort();
    let link = |from: &str, to: &str, data: &str| {
        (
            from.to_owned(),
            to.to_owned(),
            "Some(Ssh)".to_owned(),
            data.to_owned(),
        )
    };
    assert_eq!(
        links,
        vec![
            link("agent-session", "node-daemon", "Some(Push)"),
            link("node-daemon", "agent-session", "Some(Pull)"),
        ]
    );
}

/// The check of a host directory before a start (`HostVolume::prepare`), in a temporary
/// directory: a missing `rw` directory is made with its parents; a missing `ro` one, a relative
/// path and a directory this process cannot write under `rw` each fail, naming the path.
#[test]
fn the_host_path_check_makes_a_missing_rw_directory_and_names_a_path_it_cannot_use() {
    let dir = TempDir::new();
    let made = dir.path().join("home/u/.local/state/slot");
    HostVolume::new(&made, &made, true)
        .prepare()
        .expect("a missing rw directory is made");
    assert!(made.is_dir());
    assert_eq!(
        std::fs::read_dir(&made).expect("it reads").count(),
        0,
        "the write probe is removed"
    );

    let missing = dir.path().join("absent");
    let error = HostVolume::new(&missing, &missing, false)
        .prepare()
        .expect_err("a missing ro directory fails");
    assert_eq!(
        (error.path.as_path(), error.reason.as_str()),
        (missing.as_path(), "does not exist")
    );
    assert!(!missing.exists(), "a ro directory is not made");

    let relative = HostVolume::new("relative/dir", "relative/dir", true)
        .prepare()
        .expect_err("a relative path fails");
    assert_eq!(relative.reason, "not an absolute path");

    let locked = dir.path().join("locked");
    std::fs::create_dir(&locked).expect("the directory is made");
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o555))
        .expect("the mode is set");
    let unwritable = HostVolume::new(&locked, &locked, true).prepare();
    let readable = HostVolume::new(&locked, &locked, false).prepare();
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755))
        .expect("the mode is set back");
    let error = unwritable.expect_err("an unwritable rw directory fails");
    assert_eq!(error.path, locked);
    assert!(
        error.reason.starts_with("cannot be written"),
        "{}",
        error.reason
    );
    readable.expect("the same directory under ro passes");
}

/// A host directory the node cannot write under `rw` stops the start: the follower reports the
/// refusal `host-path` naming the path, the `workloads` port starts nothing, and the instance does
/// not read `Running`.
#[test]
fn an_unwritable_rw_directory_stops_the_start_and_the_report_names_its_path() {
    let dir = TempDir::new();
    let (deployer, home) = deployer(dir.path());
    let home_text = text_of(&home);
    let w = World::new();
    let workstation = w.node(&w.hosts, &deployer);
    let mut daemon = slot_daemon("workstation");
    daemon["volumes"] = json!([{"host_path": "${home}/", "mount": "same", "mode": "rw"}]);
    let mut parts = slot_parts(&w.name_of(&workstation));
    parts.retain(|(key, _)| *key != "slot-daemon");
    parts.push(("slot-daemon", daemon));
    let answer = w.apply(&parts, &[]);
    assert_eq!(answer.status, 202, "{}", answer.body);
    let slot_daemon = workload_of(&answer.body, "slot-daemon");

    std::fs::set_permissions(&home, std::fs::Permissions::from_mode(0o555))
        .expect("the mode is set");
    let stub: &'static StubWorkloads = Box::leak(Box::new(StubWorkloads::new()));
    let report = dir.path().join("report.jsonl");
    follow(&w, &workstation, stub, &report);
    let refused = |lines: &[Value]| {
        lines
            .iter()
            .find(|line| line["refusal"] == "host-path")
            .cloned()
    };
    wait_until(
        "no host-path refusal in the report",
        || format!("{:?} {:?}", lines(&report), stub.events()),
        || refused(&lines(&report)).is_some(),
    );
    let line = refused(&lines(&report)).expect("the refusal");
    let started = stub
        .events()
        .iter()
        .any(|event| matches!(event, StubEvent::Started { .. }));
    let states: Vec<Value> = w
        .instances_of(&slot_daemon)
        .iter()
        .map(|row| row["state"].clone())
        .collect();
    std::fs::set_permissions(&home, std::fs::Permissions::from_mode(0o755))
        .expect("the mode is set back");
    assert_eq!(line["path"], json!(format!("{home_text}/")), "{line}");
    assert!(
        line["reason"]
            .as_str()
            .is_some_and(|reason| reason.starts_with("cannot be written")),
        "{line}"
    );
    assert!(
        !started,
        "the port started the workload: {:?}",
        stub.events()
    );
    assert!(!states.contains(&json!("Running")), "{states:?}");
}

/// A node whose session reports no deployer gets no instance of a workload that runs as
/// `deployer`, while a node of the same pool that reports one gets its instance with its home
/// written in; `CreateInstance` for the first node answers `no-deployer` with the error
/// `weft.workloads.NoDeployer`.
#[test]
fn a_node_without_a_deployer_gets_no_instance_and_the_refusal_names_why() {
    let dir = TempDir::new();
    let (deployer, home) = deployer(dir.path());
    let home_text = text_of(&home);
    let w = World::new();
    let with = w.node(&w.build_nodes, &deployer);
    let without = w.node(&w.build_nodes, &Value::Null);
    let mut tool = slot_daemon("build-node");
    tool["volumes"] = json!([]);
    let parts = vec![
        (
            "build-node",
            json!({"kind": "scope", "placement": {"pool": "build-nodes"}}),
        ),
        ("tool", tool),
    ];
    let answer = w.apply(&parts, &[]);
    assert_eq!(answer.status, 202, "{}", answer.body);
    let tool = workload_of(&answer.body, "tool");

    let placed = |rows: &[Value]| rows.iter().any(|row| row["node_id"] == json!(with));
    wait_until(
        "no instance placed on the node with a deployer",
        || format!("{:?}", w.instances_of(&tool)),
        || placed(&w.instances_of(&tool)),
    );
    // Ten more ticks of the controller loop make none for the other node.
    std::thread::sleep(Duration::from_millis(10 * weft_testkit::TICK_MS));
    let rows = w.instances_of(&tool);
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(
        rows[0]["processes"][0]["command"][0],
        json!(format!("{home_text}/.local/bin/slot")),
        "{rows:?}"
    );

    let refused = command(
        &w.client,
        "weft.workloads.CreateInstance",
        "weft.actors.Scheduler",
        json!({"workload_id": tool, "scope_node_id": without}),
    );
    assert_eq!(refused["outcome"], json!("no-deployer"), "{refused}");
    assert_eq!(
        refused["error"],
        json!("weft.workloads.NoDeployer"),
        "{refused}"
    );
}

/// A host directory a process part sees elsewhere than at its own path is refused at apply by
/// name (isolation `None` sees the host without a mount), and nothing is written.
#[test]
fn a_mount_other_than_same_is_refused_at_apply_by_name() {
    let mut w = World::new();
    let workstation = w.node(&w.hosts, &Value::Null);
    let mut daemon = slot_daemon("workstation");
    daemon["volumes"][1]["mount"] = json!("/elsewhere");
    let mut parts = slot_parts(&w.name_of(&workstation));
    parts.retain(|(key, _)| *key != "slot-daemon");
    parts.push(("slot-daemon", daemon));
    let answer = w.apply(&parts, &data_links());
    assert_eq!(
        (answer.status, answer.body.clone()),
        (
            422,
            json!({
                "refusal": "MountNotSame",
                "part": "slot-daemon",
                "host_path": "${home}/.local/state/slot",
                "mount": "/elsewhere",
            })
        )
    );
    w.host.stop();
    let ports = Ports::open(&w.host.state_path()).expect("the state file opens");
    assert_eq!(WorkloadStorage::list(&ports), Vec::new(), "a workload");
    assert_eq!(weft_impl::links::list(&ports), Vec::new(), "a link");
}

/// A node's `hello` frame names its deployer, and the control host records it on the session it
/// opens (`weft.nodes.NodeSession.deployer`); a frame without one opens a session without it.
#[test]
fn a_hello_frame_records_the_nodes_deployer_on_its_session() {
    let mut w = World::new();
    let with = steps::provision_pool_node(&w.client, &w.hosts);
    let without = steps::provision_pool_node(&w.client, &w.hosts);
    let deployer = json!({"user": "u", "home": "/var/lib/deploy", "runtime_dir": "/run/user/1000"});
    for (node, frame) in [
        (
            &with,
            json!({"node_id": with.node_id, "agent_version": "0.1.0", "deployer": deployer}),
        ),
        (
            &without,
            json!({"node_id": without.node_id, "agent_version": "0.1.0"}),
        ),
    ] {
        let joined = steps::join_node(&w.client, &node.node_id, &node.join_token);
        assert_eq!(joined["outcome"], json!("joined"), "{joined}");
        let answer = w.client.post("/node/hello", &frame).expect("an answer");
        assert_eq!(answer.status, 200, "{}", answer.body);
    }
    w.host.stop();
    let ports = Ports::open(&w.host.state_path()).expect("the state file opens");
    let deployer_of = |node: &str| {
        NodeSessionStorage::list(&ports)
            .into_iter()
            .find(|session| session.data.node_id.0 .0 == node)
            .map(|session| session.data.deployer)
    };
    assert_eq!(
        deployer_of(&with.node_id),
        Some(Some(Deployer {
            user: "u".to_owned(),
            home: "/var/lib/deploy".to_owned(),
            runtime_dir: "/run/user/1000".to_owned(),
        }))
    );
    assert_eq!(deployer_of(&without.node_id), Some(None));
}
