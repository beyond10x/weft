//! The node agent's run (decision A5, `protocols/node-channel.yaml`): it dials the control host
//! over HTTP with the join token `ProvisionPoolNode` issued; the node has no inbound port.
//!
//! 1. It asks its `NodeFacts` port for its capacity and the confinement the node proves, which it
//!    reports as its isolation facts (`weft_platform::node`).
//! 2. `weft.infrastructure.JoinNode` as the NodeAgent with its node id and join token (`joined`,
//!    or `token-used` when it was joined before and restarts).
//! 3. `weft.infrastructure.RecordNodeObservation` as the NodeAgent with its isolation facts,
//!    observed now on its own clock (`ready` the first time, `observed` after), then
//!    `weft.inventory.ReportNodeCapacity` with its capacity at the same instant (`reported`; the
//!    blocks split the capacity out of the node, story:cloud-blocks-layer-refactor-pin), then
//!    `weft.inventory.ReportDevice` for each device the port observed (`story:node-gpu-facts`:
//!    the host's GPUs), each outcome a line of the report file; a refused device does not stop
//!    the agent.
//! 4. A `hello` frame on the node channel (`POST /node/hello`) with the deployer its `NodeFacts`
//!    port observed (`story:slot-node-host-paths`) and the named facts of its fact file (`--facts`,
//!    `story:slot-node-single-rules`); its answer is a line of the report file. As
//!    the protocol model says (`protocols/node-channel.yaml`): a session opens (`session-welcomed`); a refusal ends the agent with a failure (`session-refused`, the node
//!    closes); a lost connection, no answer at all, is dialed again after the redial delay,
//!    3000 ms (`lose-transport-dialing`, `redial`).
//!
//! 5. Once the session opened, the instances of its node that an earlier run of the agent started
//!    and this run does not run (its place restarted under them) are recorded failed
//!    (`weft.workloads.RecordInstanceFailed`, [`Follower::resume`],
//!    `story:state-upgrade-and-restart`), so they no longer read `Running`.
//!
//! In each pass over its work list, every instance of its `Active` assignments that reads
//! `Exited` or `Failed` is reported observed `Stopped` on the session it opened
//! (`weft.nodes.InstanceObserved`, `story:failed-instance-releases-placement`): the assignment
//! ends and its placement is released.
//!
//! Then it follows its work list until it is stopped ([`crate::follow`]): it starts the instances
//! assigned to its node through its `Exec` port and records them running. Heartbeats and lease
//! renewal come with later stories.

use std::net::ToSocketAddrs;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use serde_json::{json, Value};
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;
use weft_client::{Addresses, Answer, Client};
use weft_platform::node::{
    Capacity, Deployer, Device, Exec, Isolation, IsolationLevel, NodeFacts, Workloads,
};

use crate::follow::{Follower, PASS, RETRY_AFTER};
use crate::records::ControlRecords;
use crate::report::Report;

/// The node agent's actor.
pub const NODE_AGENT: &str = "weft.actors.NodeAgent";

/// The version this agent reports in its `hello`.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The redial delay of the protocol model (`protocols/node-channel.yaml`, `redial`).
pub const REDIAL: Duration = Duration::from_millis(3000);

/// The variable a test build of the binary reads its pass from, in whole milliseconds
/// ([`Options::test_timers`]); a release build never reads it.
pub const PASS_VARIABLE: &str = "WEFT_AGENT_TEST_PASS_MS";

/// The variable a test build of the binary reads its redial delay from, in whole milliseconds
/// ([`Options::test_timers`]); a release build never reads it.
pub const REDIAL_VARIABLE: &str = "WEFT_AGENT_TEST_REDIAL_MS";

/// What the agent is started with.
#[derive(Debug, Clone)]
pub struct Options {
    /// Every address the control URL resolves to, in the resolver's order; the agent dials them
    /// in that order (`--control http://<host>:<port>`).
    pub control: Addresses,
    /// The node this agent runs (`--node-id`).
    pub node_id: String,
    /// The join token `ProvisionPoolNode` issued for it (`--join-token`).
    pub join_token: String,
    /// The substrate daemon's Unix socket (`--substrate`).
    pub substrate: PathBuf,
    /// The report file (`--report`).
    pub report: PathBuf,
    /// The substrate daemon's delegated cgroup root (`--host-processes`, its `--cgroup-root`):
    /// given, the agent runs workloads of isolation `None` as the daemon's host processes when
    /// the daemon serves them; absent, it runs exec-only.
    pub host_processes: Option<PathBuf>,
    /// The node's fact file (`--facts`, `story:slot-node-single-rules`): given, its named facts
    /// are read when the agent says `hello` and sent in the frame ([`crate::facts`]).
    pub facts: Option<PathBuf>,
    /// The time between two passes over the work list ([`PASS`] unless a caller of
    /// [`run_with`] in the same process sets another; the binary takes no flag for it).
    pub pass: Duration,
    /// The wait before a `hello` whose connection was lost is sent again ([`REDIAL`] unless a
    /// caller of [`run_with`] or the test timers set another; the binary takes no flag for it).
    pub redial: Duration,
}

/// The usage line.
pub const USAGE: &str =
    "usage: weft-agent --control http://<host>:<port> --node-id <id> --join-token <token> --substrate <socket> --report <path> [--host-processes <cgroup root>] [--facts <fact file>]";

impl Options {
    /// The options `args` (without the program name) give.
    ///
    /// # Errors
    ///
    /// An unknown argument, a missing value, or a control URL that names no address.
    pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Self, String> {
        let (mut control, mut node_id, mut join_token, mut substrate, mut report) =
            (None, None, None, None, None);
        let mut host_processes = None;
        let mut facts = None;
        let mut args = args.into_iter();
        while let Some(arg) = args.next() {
            let mut value = || args.next().ok_or_else(|| format!("{arg} needs a value"));
            match arg.as_str() {
                "--control" => control = Some(address(&value()?)?),
                "--node-id" => node_id = Some(value()?),
                "--join-token" => join_token = Some(value()?),
                "--substrate" => substrate = Some(PathBuf::from(value()?)),
                "--report" => report = Some(PathBuf::from(value()?)),
                "--host-processes" => host_processes = Some(PathBuf::from(value()?)),
                "--facts" => facts = Some(PathBuf::from(value()?)),
                other => return Err(format!("unknown argument {other}")),
            }
        }
        let missing = |name: &str| format!("{name} is required");
        Ok(Self {
            control: control.ok_or_else(|| missing("--control"))?,
            node_id: node_id.ok_or_else(|| missing("--node-id"))?,
            join_token: join_token.ok_or_else(|| missing("--join-token"))?,
            substrate: substrate.ok_or_else(|| missing("--substrate"))?,
            report: report.ok_or_else(|| missing("--report"))?,
            host_processes,
            facts,
            pass: PASS,
            redial: REDIAL,
        })
    }

    /// These options with the test timers `lookup` names (`story:test-step-timer-waits`): the
    /// pass from [`PASS_VARIABLE`] and the redial delay from [`REDIAL_VARIABLE`], each in whole
    /// milliseconds; a timer `lookup` does not name keeps its value. The binary calls it with its
    /// environment only in a build with debug assertions, the build of the tests, so the tests
    /// wait on lowered timers and a release build keeps the product's.
    ///
    /// # Errors
    ///
    /// A named value that is not a whole number of milliseconds.
    pub fn test_timers(mut self, lookup: impl Fn(&str) -> Option<String>) -> Result<Self, String> {
        let millis = |name: &str| -> Result<Option<Duration>, String> {
            lookup(name)
                .map(|value| {
                    value
                        .parse::<u64>()
                        .map(Duration::from_millis)
                        .map_err(|_| {
                            format!("{name}={value:?} is not a whole number of milliseconds")
                        })
                })
                .transpose()
        };
        if let Some(pass) = millis(PASS_VARIABLE)? {
            self.pass = pass;
        }
        if let Some(redial) = millis(REDIAL_VARIABLE)? {
            self.redial = redial;
        }
        Ok(self)
    }
}

/// Every address the control URL `http://<host>:<port>[/]` resolves to, in order.
fn address(url: &str) -> Result<Addresses, String> {
    let authority = url
        .strip_prefix("http://")
        .ok_or_else(|| format!("--control {url}: not an http:// URL"))?
        .trim_end_matches('/');
    let addresses = authority
        .to_socket_addrs()
        .map_err(|error| format!("--control {url}: {error}"))?
        .collect::<Vec<_>>();
    if addresses.is_empty() {
        return Err(format!("--control {url} names no address"));
    }
    Ok(Addresses::from(addresses))
}

/// Runs the agent: join, observe, open the session, then follow its work list. Returns only on a
/// failure. It reaches the node through its ports only: `node` for what it observes about
/// itself, and `exec` for the processes of its instances, which it runs on threads of its own.
///
/// # Errors
///
/// The node facts are unavailable, the join or the observation is refused, the control host
/// cannot be reached for them, or the report file cannot be written.
pub fn run(
    options: &Options,
    exec: &(dyn Exec + Sync),
    node: &dyn NodeFacts,
) -> Result<(), String> {
    run_with(options, exec, node, None)
}

/// As [`run`], with the `workloads` port when the node has one, as its adapter of isolation
/// `None` (the host-process one): [`run_by_isolation`] with that one adapter.
///
/// # Errors
///
/// As [`run`].
pub fn run_with(
    options: &Options,
    exec: &(dyn Exec + Sync),
    node: &dyn NodeFacts,
    workloads: Option<&(dyn Workloads + Sync)>,
) -> Result<(), String> {
    let adapters: Vec<_> = workloads
        .map(|workloads| (IsolationLevel::None, workloads))
        .into_iter()
        .collect();
    run_by_isolation(options, exec, node, &adapters)
}

/// As [`run`], with one adapter of the `workloads` port per isolation level the node serves
/// (`story:node-workloads-by-isolation`, [`Follower::workloads_at`]): the processes of a
/// `Service` replica (`story:workload-environment-and-args`), of a process workload
/// (`story:slot-node-process`) and of an image workload start through the adapter of their
/// instance's `minimum_isolation`. An image or process workload of a level with no adapter is
/// refused `not-served`, never started through another adapter or the `exec` port; a `Service`
/// replica of another package kind, and every other process, runs through `exec`. The node's
/// own records (`weft.node`: `StartProcess`, `RestartProcess` and `StopProcess` of a process
/// workload's processes) go to the control host through [`ControlRecords`]
/// ([`Follower::records`], `story:node-records-on-control-host`).
///
/// # Errors
///
/// As [`run`].
pub fn run_by_isolation(
    options: &Options,
    exec: &(dyn Exec + Sync),
    node: &dyn NodeFacts,
    adapters: &[(IsolationLevel, &(dyn Workloads + Sync))],
) -> Result<(), String> {
    let facts = node
        .observe()
        .map_err(|error| format!("node facts: {error}"))?;
    let mut report = Report::open(&options.report)
        .map_err(|error| format!("report {}: {error}", options.report.display()))?;
    let client = Client::new(options.control.clone());

    let joined = command(
        &client,
        "weft.infrastructure.JoinNode",
        json!({"node_id": options.node_id, "join_token": options.join_token}),
    )?;
    expect(&joined, "JoinNode", &["joined", "token-used"])?;

    let observed_at = now();
    let observed = command(
        &client,
        "weft.infrastructure.RecordNodeObservation",
        json!({
            "node_id": options.node_id,
            "isolation_facts": isolation_facts(&facts.isolation),
            "observed_at": observed_at,
        }),
    )?;
    expect(&observed, "RecordNodeObservation", &["ready", "observed"])?;
    // The capacity is its own report since the blocks split it out of the node
    // (story:cloud-blocks-layer-refactor-pin), with the same instant as the observation.
    let reported = command(
        &client,
        "weft.inventory.ReportNodeCapacity",
        json!({
            "node_id": options.node_id,
            "capacity": capacity(&facts.capacity),
            "observed_at": observed_at,
        }),
    )?;
    expect(&reported, "ReportNodeCapacity", &["reported"])?;
    for device in &facts.devices {
        report_device(&client, &options.node_id, device, &mut report)?;
    }

    let hello = json!({
        "node_id": options.node_id,
        "agent_version": VERSION,
        "deployer": facts.deployer.as_ref().map(deployer),
        "facts": named_facts(options.facts.as_deref()),
    });
    let session_id = loop {
        match client.post("/node/hello", &hello) {
            Ok(answer) if answer.status == 200 => {
                write(
                    &mut report,
                    &json!({"hello": "opened", "session_id": answer.body["session_id"]}),
                )?;
                break answer.body["session_id"].as_str().map(str::to_owned);
            }
            Ok(answer) => {
                write(
                    &mut report,
                    &json!({"hello": "refused", "status": answer.status}),
                )?;
                return Err(format!("hello refused: {} {}", answer.status, answer.body));
            }
            Err(error) => {
                eprintln!(
                    "weft-agent: hello: the connection was lost, dialing again in {:?}: {error}",
                    options.redial
                );
                std::thread::sleep(options.redial);
            }
        }
    };
    let report = Mutex::new(report);
    let records = ControlRecords::new(&client);
    let follower = Follower::new(&client, &options.node_id, exec, &report)
        .records(&records)
        .pacing(options.pass, RETRY_AFTER);
    let follower = adapters
        .iter()
        .fold(follower, |follower, (level, workloads)| {
            follower.workloads_at(*level, *workloads)
        });
    let follower = match session_id.as_deref() {
        Some(session_id) => follower.session(session_id),
        None => follower,
    };
    follower.resume()?;
    follower.follow()
}

fn write(report: &mut Report, line: &Value) -> Result<(), String> {
    report
        .line(line)
        .map_err(|error| format!("report: {error}"))
}

fn command(client: &Client, command: &str, input: Value) -> Result<Answer, String> {
    client
        .command(command, NODE_AGENT, json!({}), input)
        .map_err(|error| format!("{command}: the control host did not answer: {error}"))
}

fn expect(answer: &Answer, command: &str, outcomes: &[&str]) -> Result<(), String> {
    match answer.body["outcome"].as_str() {
        Some(outcome) if outcomes.contains(&outcome) => Ok(()),
        _ => Err(format!(
            "{command} answered {}: {}",
            answer.status, answer.body
        )),
    }
}

/// Now on the node's clock, in RFC 3339.
pub(crate) fn now() -> String {
    OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .expect("an instant formats in RFC 3339")
}

/// The node's capacity as `ReportNodeCapacity` takes it (`weft.shared.ResourceAmount`).
fn capacity(capacity: &[Capacity]) -> Value {
    capacity
        .iter()
        .map(|amount| json!({"resource_class": amount.resource_class, "amount": amount.amount}))
        .collect()
}

/// Sends `weft.inventory.ReportDevice` for `device` of node `node_id` as the NodeAgent
/// (`story:node-gpu-facts`) and writes its outcome to the report file
/// ([`Report::device`]). Every outcome lets the agent go on: `reported` the first time, `known`
/// after a restart, and a refusal (`unknown-class` before the operator defined the device's class,
/// `class-retired`) is said on standard error; the node runs without that device in the
/// inventory.
///
/// # Errors
///
/// The control host cannot be reached, or the report file cannot be written.
fn report_device(
    client: &Client,
    node_id: &str,
    device: &Device,
    report: &mut Report,
) -> Result<(), String> {
    let answer = command(
        client,
        "weft.inventory.ReportDevice",
        json!({
            "node_id": node_id,
            "class_name": device.class_name,
            "hardware_id": device.hardware_id,
            "vendor": device.vendor,
            "model": device.model,
            "memory_bytes": device.memory_bytes,
            "driver_version": device.driver_version,
            "parent_device_id": null,
            "interconnect_id": null,
        }),
    )?;
    let outcome = answer.body["outcome"]
        .as_str()
        .map_or_else(|| format!("status {}", answer.status), str::to_owned);
    if !matches!(outcome.as_str(), "reported" | "known") {
        eprintln!(
            "weft-agent: the {} device {} is not in the inventory: ReportDevice answered {}: {}",
            device.class_name, device.hardware_id, answer.status, answer.body
        );
    }
    report
        .device(&device.hardware_id, &outcome)
        .map_err(|error| format!("report: {error}"))
}

/// The deployer as the `hello` frame names it (`weft.nodes.Deployer`,
/// `story:slot-node-host-paths`): its user name, home and runtime directory, each path as text (a
/// path not in UTF-8 lossily).
fn deployer(deployer: &Deployer) -> Value {
    json!({
        "user": deployer.user,
        "home": deployer.home.to_string_lossy(),
        "runtime_dir": deployer.runtime_dir.to_string_lossy(),
    })
}

/// The named facts of the fact file at `path` as the `hello` frame names them
/// (`story:slot-node-single-rules`): `null` without a fact file, or when it cannot be read (logged;
/// the node then matches no parity).
fn named_facts(path: Option<&std::path::Path>) -> Value {
    let Some(path) = path else {
        return Value::Null;
    };
    match crate::facts::read(path) {
        Ok(facts) => json!(facts),
        Err(error) => {
            eprintln!("weft-agent: {error}");
            Value::Null
        }
    }
}

/// The isolation facts as `RecordNodeObservation` takes them (`weft.shared.IsolationFacts`).
/// Each of its facts is a required Boolean there: a fact the port answers absent is reported
/// `false`, a capability the node does not claim (default deny).
fn isolation_facts(isolation: &Isolation) -> Value {
    let claimed = |fact: Option<bool>| fact.unwrap_or(false);
    let levels: Vec<&str> = isolation.levels.iter().map(|level| level.name()).collect();
    json!({
        "kvm_present": claimed(isolation.kvm_present),
        "cgroups_delegated": claimed(isolation.cgroups_delegated),
        "egress_denied": claimed(isolation.egress_denied),
        "gpu_passthrough": claimed(isolation.gpu_passthrough),
        "levels": levels,
    })
}
