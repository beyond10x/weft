//! Instances leave `Running` after the node's place restarted (`story:state-upgrade-and-restart`,
//! outcome 2). `tools/local-weft.sh down` and `up` end the substrate daemon, and every part with
//! it; the instances kept `Running` and an apply of the same source started nothing. The node
//! agent's next session now reports each instance of its node that it no longer runs as failed
//! (`weft.workloads.RecordInstanceFailed` as the NodeAgent), and the next apply starts it again.
//!
//! The control host of the test build places the instances with its controller loop; the node
//! agent's run (`weft_agent::agent::run_with`) runs in this test process with the in-memory
//! `workloads` stub of weft-platform as its place. The restart of the place is a new, empty stub
//! under a second run of the agent, beside a control host restarted on the same state file (the
//! first run's control address is gone with it, as `down` ends both). No substrate daemon.

use std::path::Path;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use weft_client::Expect;
use weft_platform::local::stub::{StubEvent, StubWorkloads};
use weft_platform::node::{
    Capacity, Deployer, Exec, ExecError, ExecState, Exited, Facts, Isolation,
    IsolationLevel as PortIsolation, NodeFacts, Process, Workloads,
};
use weft_platform::Refusal;
use weft_testkit::{cloudspec, steps, TempDir};

use crate::host_paths::{deployer, lines, workload_of, World};

/// How long a step may take: a placement by the controller loop, a start by the agent.
pub(crate) const LIMIT: Duration = Duration::from_secs(20);

/// A node with `cpu` cpu, isolation `None` and `Container`, the deployer of the test, and an
/// `exec` port that runs nothing: a process instance never reaches it.
pub(crate) struct Node {
    deployer: Deployer,
    cpu: u64,
}

/// A [`Node`] of `cpu` cpu whose deployer's directories are made under `dir`, for the life of the
/// test process.
pub(crate) fn node(dir: &Path, cpu: u64) -> &'static Node {
    let (reported, home) = deployer(dir);
    Box::leak(Box::new(Node {
        deployer: Deployer {
            user: reported["user"].as_str().expect("the user").to_owned(),
            home,
            runtime_dir: reported["runtime_dir"]
                .as_str()
                .expect("the runtime directory")
                .into(),
        },
        cpu,
    }))
}

/// The parts of the acceptance: a scope placed on the host `node_name` and a process part of
/// shape `daemon` in it, which claims 1 cpu (`weft-bin` `cloudspec_apply`, every profile).
pub(crate) fn daemon_parts(node_name: &str) -> Vec<(&'static str, Value)> {
    vec![
        (
            "workstation",
            json!({"kind": "scope", "placement": {"host": node_name}}),
        ),
        (
            "daemon",
            json!({
                "kind": "process",
                "in": "workstation",
                "isolation": "none",
                "package": {"kind": "process"},
                "shape": "daemon",
                "run_as": {"user": "deployer"},
                "command": ["/usr/bin/sleep", "600"],
            }),
        ),
    ]
}

impl NodeFacts for Node {
    fn observe(&self) -> Result<Facts, Refusal> {
        Ok(Facts {
            capacity: vec![Capacity {
                resource_class: "cpu".to_owned(),
                amount: self.cpu,
            }],
            isolation: Isolation {
                levels: vec![PortIsolation::None, PortIsolation::Container],
                cgroups_delegated: Some(true),
                egress_denied: Some(true),
                kvm_present: Some(false),
                gpu_passthrough: Some(false),
            },
            deployer: Some(self.deployer.clone()),
            devices: Vec::new(),
        })
    }
}

impl Exec for Node {
    fn run(&self, _: &Process, _: &mut dyn FnMut(ExecState)) -> Result<Exited, ExecError> {
        Err(Refusal::NotServed {
            operation: "exec in a substrate-restart test".to_owned(),
        }
        .into())
    }
}

/// Starts a run of the node agent for `node` on the control host of `world` in a thread of this
/// process, with `place` as its `workloads` port, writing its report to `report`.
pub(crate) fn agent(
    world: &World,
    node: &steps::Provisioned,
    node_facts: &'static Node,
    place: &'static StubWorkloads,
    report: &Path,
) {
    let mut options = weft_agent::agent::Options::parse([
        "--control".to_owned(),
        format!("http://{}", world.host.address()),
        "--node-id".to_owned(),
        node.node_id.clone(),
        "--join-token".to_owned(),
        node.join_token.clone(),
        "--substrate".to_owned(),
        "/nonexistent/substrate.sock".to_owned(),
        "--report".to_owned(),
        report.to_string_lossy().into_owned(),
    ])
    .expect("the arguments parse");
    // The pass of the follower tests (`host_paths::PASS`), not the 500 ms of the binary: each
    // step of these tests waits on a pass, and a pass that waits 500 ms costs the step that much.
    options.pass = crate::host_paths::PASS;
    let workloads: &'static (dyn Workloads + Sync) = place;
    std::thread::spawn(move || {
        weft_agent::agent::run_with(&options, node_facts, node_facts, Some(workloads))
    });
}

/// Waits until `done` answers, at most [`LIMIT`]; `state` says what there was.
pub(crate) fn wait<T>(
    what: &str,
    state: impl Fn() -> String,
    mut done: impl FnMut() -> Option<T>,
) -> T {
    let start = Instant::now();
    loop {
        if let Some(value) = done() {
            return value;
        }
        assert!(
            start.elapsed() < LIMIT,
            "{what} after {LIMIT:?}: {}",
            state()
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// The identity of the instance of `workload_id` that reads `Running` on `node_id`, if any.
pub(crate) fn running(world: &World, workload_id: &str, node_id: &str) -> Option<String> {
    world
        .instances_of(workload_id)
        .iter()
        .find(|row| row["state"] == "Running" && row["node_id"] == json!(node_id))
        .and_then(|row| row["instance_id"].as_str().map(str::to_owned))
}

/// The state of the instance `instance_id` of `workload_id`.
pub(crate) fn state_of(world: &World, workload_id: &str, instance_id: &str) -> Value {
    world
        .instances_of(workload_id)
        .iter()
        .find(|row| row["instance_id"] == json!(instance_id))
        .map_or(Value::Null, |row| row["state"].clone())
}

/// The rows of `weft.deployments.Releases` of the world's environment.
pub(crate) fn releases(world: &World) -> Vec<Value> {
    world
        .client
        .view(
            "weft.deployments.Releases",
            &[("environment_id", world.process.environment_id.as_str())],
        )
        .ok_body(200)["rows"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// How many workloads the stub started.
pub(crate) fn started(place: &StubWorkloads) -> usize {
    place
        .events()
        .iter()
        .filter(|event| matches!(event, StubEvent::Started { .. }))
        .count()
}

/// A control host with one node of `cpu` cpu whose agent runs in this process with an in-memory
/// place, and the parts of [`daemon_parts`] applied and running on it.
pub(crate) struct FirstRun {
    pub(crate) dir: TempDir,
    pub(crate) world: World,
    pub(crate) node: steps::Provisioned,
    pub(crate) node_facts: &'static Node,
    /// The submission of the parts, applied once.
    pub(crate) bytes: Vec<u8>,
    /// The workload of the part `daemon`.
    pub(crate) workload: String,
    /// Its instance, `Running` on the node.
    pub(crate) instance: String,
}

impl FirstRun {
    /// The first run, up to the part's instance `Running` and its release `Live` (as on the local
    /// weft, the release runs when its place restarts).
    pub(crate) fn start(cpu: u64) -> Self {
        let dir = TempDir::new();
        let node_facts = node(dir.path(), cpu);
        // The control host's tick of the binary (200 ms), not the shorter one of the other tests
        // (`weft_testkit::TICK_MS`): these cases apply the same source again after the instance
        // ended, and that apply must retire the first workload before the controllers' level
        // step makes it a new instance, which takes the node's capacity. At a 50 ms tick the
        // level step came first in 7 of 12 runs (`story:test-step-load-margin`).
        let w = World::new_with(&["--tick-ms", "200"]);
        let node = steps::provision_pool_node(&w.client, &w.hosts);
        let first_place: &'static StubWorkloads = Box::leak(Box::new(StubWorkloads::new()));
        let first_report = dir.path().join("first.jsonl");
        agent(&w, &node, node_facts, first_place, &first_report);
        wait(
            "the first run opened no session",
            || format!("{:?}", lines(&first_report)),
            || {
                lines(&first_report)
                    .iter()
                    .any(|line| line["hello"] == "opened")
                    .then_some(())
            },
        );
        let bytes = cloudspec::submission_with(&daemon_parts(&node.name), &[]);
        let applied = w.process.apply(&w.client, &bytes);
        assert_eq!(applied.status, 202, "{}", applied.body);
        let workload = workload_of(&applied.body, "daemon");
        let instance = wait(
            "the part's instance does not read Running",
            || format!("{:?} {:?}", w.instances_of(&workload), lines(&first_report)),
            || running(&w, &workload, &node.node_id),
        );
        let release = applied.body["release_id"].clone();
        wait(
            "the release does not go Live",
            || format!("{:?}", releases(&w)),
            || {
                releases(&w)
                    .iter()
                    .any(|row| row["release_id"] == release && row["state"] == "Live")
                    .then_some(())
            },
        );
        Self {
            dir,
            world: w,
            node,
            node_facts,
            bytes,
            workload,
            instance,
        }
    }
}

/// Acceptance 2: a process part runs on the node; the node's place restarts under it (a new,
/// empty place under the agent's next run, beside a restarted control host). After the agent's
/// next session the instance no longer reads `Running`; an apply of the same source then starts
/// an instance of the part on the node again, through the new place.
#[test]
fn an_instance_leaves_running_after_its_place_restarted_and_the_same_apply_starts_it_again() {
    let FirstRun {
        dir,
        world: w,
        node,
        node_facts,
        bytes,
        workload: first,
        instance,
    } = FirstRun::start(8);

    // The place restarts: what it ran is gone, and so is the control address of the first run.
    let w = w.restart_with(&[]);
    let second_place: &'static StubWorkloads = Box::leak(Box::new(StubWorkloads::new()));
    let second_report = dir.path().join("second.jsonl");
    agent(&w, &node, node_facts, second_place, &second_report);
    wait(
        "the instance still reads Running after the agent's next session",
        || {
            format!(
                "{} {:?}",
                state_of(&w, &first, &instance),
                lines(&second_report)
            )
        },
        || (state_of(&w, &first, &instance) != json!("Running")).then_some(()),
    );
    assert_eq!(state_of(&w, &first, &instance), json!("Failed"));
    assert!(
        lines(&second_report)
            .iter()
            .any(|line| line["instance_id"] == json!(instance) && line["ended"].is_string()),
        "{:?}",
        lines(&second_report)
    );

    let again = w.process.apply(&w.client, &bytes);
    assert_eq!(again.status, 202, "{}", again.body);
    let second = workload_of(&again.body, "daemon");
    wait(
        "the same apply started no instance of the part again",
        || {
            format!(
                "{:?} {:?} {:?}",
                w.instances_of(&second),
                second_place.events(),
                lines(&second_report)
            )
        },
        || running(&w, &second, &node.node_id),
    );
    assert_eq!(started(second_place), 1, "{:?}", second_place.events());
}
