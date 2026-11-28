//! The remaining single rules of an architecture run on its node (`story:slot-node-single-rules`):
//! limits and priority, environment files, the parity of facts between scopes, reload by a signal,
//! and the exec `ready` check.
//!
//! The control host's controller loop places the instances; the node agent's follower runs in this
//! test process with the in-memory `workloads` stub, so nothing runs on the host. Environment files
//! and the deployer's home are in a temporary directory of the test; the `exec` port of a check is
//! a stand-in that answers `true` with exit 0 and anything else with exit 1. No substrate daemon,
//! no network beyond loopback.

use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;

use serde_json::{json, Value};
use weft_client::Expect;
use weft_impl::Ports;
use weft_platform::local::stub::{StubEvent, StubWorkloads};
use weft_platform::node::{
    CpuPriority, Exec, ExecError, ExecState, Exited, Process, ProcessLimits, WorkloadKey,
    WorkloadSpec, Workloads,
};
use weft_testkit::{cloudspec, TempDir};
use weft_types::behaviour::NodeSessionStorage;

use crate::host_paths::{
    deployer, follow, follow_with, lines, text_of, wait_until, workload_of, World,
};

/// slot's parity (`docs/design/cloudspec/slot.architecture.yaml` of slot): the scopes
/// `workstation` and `build-node` hold the same toolchains.
fn slot_parity() -> Value {
    json!({
        "scopes": ["workstation", "build-node"],
        "facts": ["rustc_commit", "rust_targets", "rust_components", "go_version", "node_version"],
    })
}

/// The five facts of [`slot_parity`] as a node reports them, with `rustc_commit` as given.
fn facts(rustc_commit: &str) -> Value {
    json!({
        "rustc_commit": rustc_commit,
        "rust_targets": "x86_64-unknown-linux-gnu",
        "rust_components": "clippy,rustfmt",
        "go_version": "go1.25.0",
        "node_version": "v24.1.0",
    })
}

/// The scope `workstation` placed on the host `host`.
fn workstation(host: &str) -> (&'static str, Value) {
    (
        "workstation",
        json!({"block": "scope", "placement": {"host": host}}),
    )
}

/// `parts` submitted with `parity` (none: `null`), planned, made `Ready` and applied.
fn apply(w: &World, parts: &[(&str, Value)], parity: &Value) -> weft_client::Answer {
    let mut bytes = cloudspec::submission_with(parts, &[]);
    if !parity.is_null() {
        bytes = cloudspec::with_architecture_member(&bytes, "parity", parity);
    }
    w.process.apply(&w.client, &bytes)
}

/// A process part of the workstation run as `deployer`, with what acceptance 1 names: limits of
/// 500 millis, 256 MiB and 4096 open files, the CPU priority `background`, two environment files
/// in the deployer's home (`${home}/slot.env`, present; `${home}/missing.env`, missing and
/// optional), the reload by `HUP`, and one environment value of its own.
fn tool() -> Value {
    json!({
        "block": "workloads",
        "kind": "process",
        "in": "workstation",
        "command": ["/usr/local/bin/tool", "serve"],
        "environment": {"SHARED": "from-the-part"},
        "run_as": {"user": "deployer"},
        "isolation": "none",
        "limits": {"cpu_millis": 500, "memory_mib": 256, "open_files": 4096},
        "priority": {"cpu": "background"},
        "environment_files": [
            {"path": "${home}/slot.env"},
            {"path": "${home}/missing.env", "optional": true},
        ],
        "upgrade": {"reload": {"signal": "HUP"}},
    })
}

/// The specs the stub started, in order.
fn started(stub: &StubWorkloads) -> Vec<(WorkloadKey, WorkloadSpec)> {
    stub.events()
        .into_iter()
        .filter_map(|event| match event {
            StubEvent::Started { key, spec } => Some((key, *spec)),
            _ => None,
        })
        .collect()
}

/// `command` as the ReleaseController in the world's scope answers `outcome`.
fn as_release_controller(w: &World, command: &str, input: Value, outcome: &str) {
    let body = w
        .client
        .command(
            command,
            "weft.actors.ReleaseController",
            w.process.caller.clone(),
            input,
        )
        .expect("the control host answers")
        .body;
    assert_eq!(body["outcome"], json!(outcome), "{command}: {body}");
}

/// Ends the release `applied` answered as the ReleaseController ends it once the new instances
/// are ready: each running rollout step `CompleteRolloutStep` with its one replica, then
/// `MarkReleaseLive`. No controller of the control host runs these yet; the step is the
/// controller's, done here so that a second release of the same environment may start.
fn go_live(w: &World, applied: &Value) {
    let release_id = applied["release_id"].as_str().expect("a release id");
    let steps = w
        .client
        .view(
            "weft.deployments.ReleaseSteps",
            &[("release_id", release_id)],
        )
        .ok_body(200);
    for step in steps["rows"].as_array().expect("rows") {
        if step["state"] != "Running" {
            continue;
        }
        as_release_controller(
            w,
            "weft.deployments.CompleteRolloutStep",
            json!({"step_id": step["step_id"], "workload_id": step["workload_id"], "ready_replicas": 1}),
            "succeeded",
        );
    }
    as_release_controller(
        w,
        "weft.deployments.MarkReleaseLive",
        json!({"release_id": release_id}),
        "live",
    );
}

/// Waits until an instance of `workload` reads `Running` on `node`.
fn wait_running(w: &World, stub: &StubWorkloads, report: &Path, workload: &str, node: &str) {
    wait_until(
        "the instance does not read Running",
        || {
            format!(
                "{:?} {:?} {:?}",
                w.instances_of(workload),
                stub.events(),
                lines(report)
            )
        },
        || {
            w.instances_of(workload)
                .iter()
                .any(|row| row["state"] == "Running" && row["node_id"] == json!(node))
        },
    );
}

/// Acceptance 1. A process part with limits, a priority, two environment files (one present, one
/// missing and optional) and the reload by `HUP` starts through the stub with those limits and
/// that priority on its spec and the merged environment: the file's `NAME=value` lines, blank
/// lines and `#` comments skipped, no shell expansion (`$HOME` stays as written), and the part's
/// own value over the file's. The values of the file are not recorded on the control host. A
/// second release of the same part sends `HUP` to the running process and starts nothing:
/// `restarts` stays 0 and its new instance reads `Running`.
#[test]
fn a_process_part_starts_with_its_limits_priority_and_files_and_a_second_release_reloads_it() {
    let dir = TempDir::new();
    let (deployer, home) = deployer(dir.path());
    std::fs::write(
        home.join("slot.env"),
        "# toolchain refresh\n\nFROM_FILE=one\nSHARED=from-the-file\nLITERAL=$HOME/x\n",
    )
    .expect("the environment file is written");
    let w = World::new();
    let node = w.node(&w.hosts, &deployer);
    let parts = vec![workstation(&node), ("tool", tool())];
    let first = apply(&w, &parts, &Value::Null);
    assert_eq!(first.status, 202, "{}", first.body);
    let first_workload = workload_of(&first.body, "tool");

    let stub: &'static StubWorkloads = Box::leak(Box::new(StubWorkloads::new()));
    let report = dir.path().join("report.jsonl");
    follow(&w, &node, stub, &report);
    wait_running(&w, stub, &report, &first_workload, &node);

    let starts = started(stub);
    assert_eq!(starts.len(), 1, "{:?}", stub.events());
    let (key, spec) = &starts[0];
    assert_eq!(
        spec.limits,
        ProcessLimits {
            cpu_millis: Some(500),
            memory_mib: Some(256),
            open_files: Some(4096),
        }
    );
    assert_eq!(spec.priority, Some(CpuPriority::Background));
    assert_eq!(
        spec.env.get("FROM_FILE").map(String::as_str),
        Some("one"),
        "{spec:?}"
    );
    assert_eq!(
        spec.env.get("SHARED").map(String::as_str),
        Some("from-the-part"),
        "{spec:?}"
    );
    assert_eq!(
        spec.env.get("LITERAL").map(String::as_str),
        Some("$HOME/x"),
        "{spec:?}"
    );
    let rows = w.instances_of(&first_workload);
    let recorded = serde_json::to_string(&rows).expect("rows write");
    assert!(
        !recorded.contains("from-the-file") && !recorded.contains("FROM_FILE"),
        "a value of the environment file is recorded on the control host: {recorded}"
    );
    assert!(
        recorded.contains(&format!("{}/slot.env", text_of(&home))),
        "the instance's environment file path is not the deployer's: {recorded}"
    );

    // The second release of the environment starts once the first went live; until then the
    // control host refuses it as `ReleaseInProgress`.
    go_live(&w, &first.body);
    let second = apply(&w, &parts, &Value::Null);
    assert_eq!(second.status, 202, "{}", second.body);
    let second_workload = workload_of(&second.body, "tool");
    assert_ne!(first_workload, second_workload);
    wait_running(&w, stub, &report, &second_workload, &node);

    let events = stub.events();
    assert_eq!(started(stub).len(), 1, "a second start: {events:?}");
    assert!(
        events.contains(&StubEvent::Signalled {
            key: key.clone(),
            signal: "HUP".to_owned(),
        }),
        "{events:?}"
    );
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, StubEvent::Restarting { .. })),
        "{events:?}"
    );
    let observed = stub.observe(key).expect("the stub holds the workload");
    assert_eq!(observed.restarts, 0, "{observed:?}");
}

/// Acceptance 1, the other side: an environment file that is missing and not `optional` fails the
/// start as a failed prestart step does: nothing starts, a report line names the path, and the
/// instance does not reach `Running`.
#[test]
fn a_missing_environment_file_that_is_not_optional_fails_the_start_naming_its_path() {
    let dir = TempDir::new();
    let (deployer, home) = deployer(dir.path());
    let w = World::new();
    let node = w.node(&w.hosts, &deployer);
    let mut part = tool();
    part["environment_files"] = json!([{"path": "${home}/absent.env"}]);
    part["limits"] = json!({"cpu_millis": 500});
    let answer = apply(&w, &[workstation(&node), ("tool", part)], &Value::Null);
    assert_eq!(answer.status, 202, "{}", answer.body);
    let workload = workload_of(&answer.body, "tool");

    let stub: &'static StubWorkloads = Box::leak(Box::new(StubWorkloads::new()));
    let report = dir.path().join("report.jsonl");
    follow(&w, &node, stub, &report);
    let path = format!("{}/absent.env", text_of(&home));
    wait_until(
        "no report line names the missing environment file",
        || format!("{:?}", lines(&report)),
        || {
            lines(&report)
                .iter()
                .any(|line| line["failed"] == "environment-file" && line["path"] == json!(path))
        },
    );
    assert!(started(stub).is_empty(), "{:?}", stub.events());
    assert!(
        lines(&report)
            .iter()
            .any(|line| line["refusal"] == "workload-failed"),
        "{:?}",
        lines(&report)
    );
    assert!(
        w.instances_of(&workload)
            .iter()
            .all(|row| row["state"] != "Running"),
        "{:?}",
        w.instances_of(&workload)
    );
}

/// The coordinator's addition: an environment file path that names `${home}` or `${runtime_dir}`
/// is written with the deployer of the node the instance runs on, as a host path is; on a node
/// whose session reports no deployer, such a workload gets no instance (`no-deployer`).
#[test]
fn an_environment_file_path_takes_the_deployers_directories_and_needs_a_deployer() {
    let dir = TempDir::new();
    let (deployer_value, home) = deployer(dir.path());
    let runtime = deployer_value["runtime_dir"]
        .as_str()
        .expect("a runtime dir")
        .to_owned();
    let w = World::new();
    let with = w.node(&w.build_nodes, &deployer_value);
    let without = w.node(&w.build_nodes, &Value::Null);
    let part = json!({
        "block": "workloads",
        "kind": "process",
        "in": "build-node",
        "command": ["/usr/local/bin/refresh"],
        "run_as": {"user": "build"},
        "isolation": "none",
        "environment_files": [
            {"path": "${home}/.config/slot/node/toolchains-refresh.env", "optional": true},
            {"path": "${runtime_dir}/refresh.env", "optional": true},
        ],
    });
    let parts = vec![
        (
            "build-node",
            json!({"block": "scope", "placement": {"pool": "build-nodes"}}),
        ),
        ("refresh", part),
    ];
    let answer = apply(&w, &parts, &Value::Null);
    assert_eq!(answer.status, 202, "{}", answer.body);
    let workload = workload_of(&answer.body, "refresh");
    wait_until(
        "no instance on the node with a deployer",
        || format!("{:?}", w.instances_of(&workload)),
        || {
            w.instances_of(&workload)
                .iter()
                .any(|row| row["node_id"] == json!(with))
        },
    );
    std::thread::sleep(Duration::from_millis(1_000));
    let rows = w.instances_of(&workload);
    assert_eq!(
        rows.len(),
        1,
        "an instance for the node without a deployer: {rows:?}"
    );
    let runs = w
        .client
        .view("weft.workloads.NodeInstanceRuns", &[("node_id", &with)])
        .expect("the view answers")
        .body;
    let files = runs["rows"][0]["environment_files"].clone();
    assert_eq!(
        files,
        json!([
            {"path": format!("{}/.config/slot/node/toolchains-refresh.env", text_of(&home)), "optional": true},
            {"path": format!("{runtime}/refresh.env"), "optional": true},
        ]),
        "{runs}"
    );
    let refused = w
        .client
        .command(
            "weft.workloads.CreateInstance",
            "weft.actors.Scheduler",
            json!({}),
            json!({"workload_id": workload, "scope_node_id": without}),
        )
        .expect("the control host answers")
        .body;
    assert_eq!(refused["outcome"], json!("no-deployer"), "{refused}");
}

/// Acceptance 2. With slot's parity between `workstation` and `build-node`, an instance of a
/// `build-node` part is placed on a node whose five facts equal the workstation node's, and the
/// instance of a node whose `rustc_commit` differs gets no node: it is refused `ParityMismatch`,
/// naming the fact, its value on that node and the workstation's.
#[test]
fn a_build_node_instance_is_placed_only_where_the_parity_facts_equal_the_workstations() {
    let w = World::new();
    let host = w.node_reporting(&w.hosts, &Value::Null, &facts("aaaa"));
    let equal = w.node_reporting(&w.build_nodes, &Value::Null, &facts("aaaa"));
    let differs = w.node_reporting(&w.build_nodes, &Value::Null, &facts("bbbb"));
    let node_daemon = json!({
        "block": "workloads",
        "kind": "process",
        "in": "build-node",
        "command": ["/usr/local/bin/slot", "serve"],
        "run_as": {"user": "build"},
        "isolation": "none",
    });
    let parts = vec![
        workstation(&host),
        (
            "build-node",
            json!({"block": "scope", "placement": {"pool": "build-nodes"}}),
        ),
        ("node-daemon", node_daemon),
    ];
    let answer = apply(&w, &parts, &slot_parity());
    assert_eq!(answer.status, 202, "{}", answer.body);
    let workload = workload_of(&answer.body, "node-daemon");

    wait_until(
        "no instance placed on the node with equal facts",
        || format!("{:?}", w.instances_of(&workload)),
        || {
            w.instances_of(&workload)
                .iter()
                .any(|row| row["node_id"] == json!(equal))
        },
    );
    // Five more ticks of the controller loop (200 ms each) place nothing on the other node.
    std::thread::sleep(Duration::from_millis(1_000));
    let rows = w.instances_of(&workload);
    assert_eq!(rows.len(), 2, "one instance per node of the pool: {rows:?}");
    let unplaced: Vec<&Value> = rows.iter().filter(|row| row["node_id"].is_null()).collect();
    assert_eq!(unplaced.len(), 1, "{rows:?}");
    assert!(
        rows.iter().all(|row| row["node_id"] != json!(differs)),
        "{rows:?}"
    );
    let instance_id = unplaced[0]["instance_id"].clone();

    let mut w = w;
    w.host.stop();
    let ports = Ports::open(&w.host.state_path()).expect("the state file opens");
    let refusals = weft_impl::placement::parity_refusals(&ports);
    let refusal = refusals
        .iter()
        .find(|refusal| refusal["instance_id"] == instance_id)
        .unwrap_or_else(|| panic!("no refusal of {instance_id}: {refusals:?}"));
    assert_eq!(refusal["refusal"], json!("ParityMismatch"), "{refusal}");
    assert_eq!(refusal["node_id"], json!(differs), "{refusal}");
    assert_eq!(refusal["fact"], json!("rustc_commit"), "{refusal}");
    assert_eq!(refusal["value"], json!("bbbb"), "{refusal}");
    assert_eq!(refusal["expected"], json!("aaaa"), "{refusal}");
    assert!(
        !refusals
            .iter()
            .any(|refusal| refusal["node_id"] == json!(equal)),
        "{refusals:?}"
    );
}

/// A node that reports none of a named fact does not match: the instance of a build node whose
/// session names no facts gets no node either.
#[test]
fn a_node_that_reports_no_parity_fact_does_not_match() {
    let w = World::new();
    let host = w.node_reporting(&w.hosts, &Value::Null, &facts("aaaa"));
    let silent = w.node_reporting(&w.build_nodes, &Value::Null, &Value::Null);
    let node_daemon = json!({
        "block": "workloads",
        "kind": "process",
        "in": "build-node",
        "command": ["/usr/local/bin/slot", "serve"],
        "run_as": {"user": "build"},
        "isolation": "none",
    });
    let parts = vec![
        workstation(&host),
        (
            "build-node",
            json!({"block": "scope", "placement": {"pool": "build-nodes"}}),
        ),
        ("node-daemon", node_daemon),
    ];
    let answer = apply(&w, &parts, &slot_parity());
    assert_eq!(answer.status, 202, "{}", answer.body);
    let workload = workload_of(&answer.body, "node-daemon");
    wait_until(
        "no instance made for the build node",
        || format!("{:?}", w.instances_of(&workload)),
        || !w.instances_of(&workload).is_empty(),
    );
    std::thread::sleep(Duration::from_millis(1_000));
    let rows = w.instances_of(&workload);
    assert!(rows.iter().all(|row| row["node_id"].is_null()), "{rows:?}");
    let mut w = w;
    w.host.stop();
    let ports = Ports::open(&w.host.state_path()).expect("the state file opens");
    let refusals = weft_impl::placement::parity_refusals(&ports);
    assert!(
        refusals
            .iter()
            .any(|refusal| refusal["node_id"] == json!(silent)
                && refusal["fact"] == json!("rustc_commit")
                && refusal["value"].is_null()),
        "{refusals:?}"
    );
}

/// A node's `hello` frame names its facts, and the control host keeps them on the session it opens
/// (`weft.nodes.NodeSession.facts`).
#[test]
fn a_hello_frame_records_the_nodes_facts_on_its_session() {
    let mut w = World::new();
    let node = weft_testkit::steps::provision_pool_node(&w.client, &w.hosts);
    let joined = weft_testkit::steps::join_node(&w.client, &node.node_id, &node.join_token);
    assert_eq!(joined["outcome"], json!("joined"), "{joined}");
    let frame = json!({"node_id": node.node_id, "agent_version": "0.1.0", "facts": facts("aaaa")});
    let answer = w.client.post("/node/hello", &frame).expect("an answer");
    assert_eq!(answer.status, 200, "{}", answer.body);
    w.host.stop();
    let ports = Ports::open(&w.host.state_path()).expect("the state file opens");
    let session = NodeSessionStorage::list(&ports)
        .into_iter()
        .find(|session| session.data.node_id.0 .0 == node.node_id)
        .expect("a session");
    let held = session.data.facts.expect("the session keeps the facts");
    assert_eq!(held.get("rustc_commit").map(String::as_str), Some("aaaa"));
    assert_eq!(held.len(), 5, "{held:?}");
}

/// The `exec` port of a check: a command whose program is `passes` exits 0, anything else exits 1;
/// each run is counted.
pub(crate) struct Checks {
    passes: &'static str,
    runs: Mutex<Vec<Vec<String>>>,
}

impl Checks {
    /// A port, kept for the whole test run, on which only `passes` exits 0.
    pub(crate) fn passing(passes: &'static str) -> &'static Self {
        Box::leak(Box::new(Self {
            passes,
            runs: Mutex::new(Vec::new()),
        }))
    }

    /// Whether `argv` ran on this port at least once.
    pub(crate) fn ran(&self, argv: &[&str]) -> bool {
        self.runs
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .any(|run| run.iter().map(String::as_str).eq(argv.iter().copied()))
    }
}

impl Exec for Checks {
    fn run(
        &self,
        process: &Process,
        on_state: &mut dyn FnMut(ExecState),
    ) -> Result<Exited, ExecError> {
        self.runs
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(process.argv.clone());
        on_state(ExecState::Accepted);
        on_state(ExecState::Running);
        on_state(ExecState::Exited);
        Ok(Exited {
            code: Some(u8::from(
                process.argv.first().map(String::as_str) != Some(self.passes),
            )),
            stdout: Vec::new(),
            stderr: Vec::new(),
            truncated: false,
        })
    }
}

/// A process part of the workstation with a `ready` check of kind `exec` running `command`,
/// every second, its first run at once, success threshold 1 and failure threshold 2.
fn checked(command: &str) -> Value {
    json!({
        "block": "workloads",
        "kind": "process",
        "in": "workstation",
        "command": ["/usr/local/bin/daemon"],
        "run_as": {"user": "deployer"},
        "isolation": "none",
        "checks": {"ready": {
            "kind": "exec",
            "command": [command],
            "period": "1s",
            "success_threshold": 1,
            "failure_threshold": 2,
        }},
    })
}

/// Runs a part with [`checked`]`(command)` on a node with the [`Checks`] port: the world, the
/// workload, the port and the report path.
fn run_checked(dir: &Path, command: &str) -> (World, String, &'static Checks, std::path::PathBuf) {
    let (deployer, _) = deployer(dir);
    let w = World::new();
    let node = w.node(&w.hosts, &deployer);
    let answer = apply(
        &w,
        &[workstation(&node), ("daemon", checked(command))],
        &Value::Null,
    );
    assert_eq!(answer.status, 202, "{}", answer.body);
    let workload = workload_of(&answer.body, "daemon");
    let stub: &'static StubWorkloads = Box::leak(Box::new(StubWorkloads::new()));
    let checks = Checks::passing("true");
    let report = dir.join("report.jsonl");
    follow_with(&w, &node, stub, checks, &report);
    (w, workload, checks, report)
}

/// Acceptance 3, first case: a `ready` check of kind `Command` running `true` (period 1 s, success
/// threshold 1) runs on the node through the `exec` port and the instance goes Ready after one
/// run.
#[test]
fn a_passing_exec_ready_check_makes_the_instance_ready_after_one_run() {
    let dir = TempDir::new();
    let (w, workload, checks, report) = run_checked(dir.path(), "true");
    wait_until(
        "the instance is not Ready",
        || format!("{:?} {:?}", w.instances_of(&workload), lines(&report)),
        || {
            w.instances_of(&workload)
                .iter()
                .any(|row| row["state"] == "Running" && row["health"] == "Ready")
        },
    );
    let runs = checks
        .runs
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone();
    assert!(!runs.is_empty(), "the check never ran");
    assert_eq!(runs[0], vec!["true".to_owned()]);
}

/// Acceptance 3, second case: with `false` and failure threshold 2 the instance runs but stays short
/// of Ready: after two failed runs its health is `NotReady`, and it does not become Ready.
#[test]
fn a_failing_exec_ready_check_keeps_the_instance_short_of_ready() {
    let dir = TempDir::new();
    let (w, workload, checks, report) = run_checked(dir.path(), "false");
    wait_until(
        "the instance is not NotReady after two failed runs",
        || format!("{:?} {:?}", w.instances_of(&workload), lines(&report)),
        || {
            w.instances_of(&workload)
                .iter()
                .any(|row| row["state"] == "Running" && row["health"] == "not-ready")
        },
    );
    let ran = checks
        .runs
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .len();
    assert!(ran >= 2, "NotReady after {ran} runs");
    let rows = w.instances_of(&workload);
    assert!(
        rows.iter()
            .all(|row| row["health"] != "Ready" && row["ready"] != json!(true)),
        "{rows:?}"
    );
}
