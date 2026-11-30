//! `process` (`story:slot-node-process`): an instance of a workload of package kind `Process` runs
//! through the `workloads` port, here the in-memory stub of `weft_platform::local::stub`. The
//! agent passes the prestart steps, the host user and the stop to the port, records the instance
//! `Running` once the port reads it running, decides each restart itself after the workload's
//! delay and records it with `weft.node.RestartProcess`, keeps the process down on an exit code
//! the workload names, and stops it with the workload's grace and kill scope when its assignment
//! is ordered stopped or released. No substrate daemon runs: the port is the stub. The node's
//! own records (`weft.node`) are the control host's (`story:node-records-on-control-host`),
//! reached through the agent's production adapter ([`HostRecords`] over `ControlRecords`).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use weft_agent::follow::Follower;
use weft_agent::records::{ControlRecords, NodeRecords};
use weft_agent::report::Report;
use weft_client::{Client, Expect};
use weft_impl::behaviour::{LocalEndpointSessionStorage, WorkloadStorage};
use weft_impl::{Ports, Row};
use weft_platform::local::stub::{StubEvent, StubWorkloads};
use weft_platform::node::{
    Exec, ExecError, ExecState, Exited, IsolationLevel as PortIsolation, KillScope,
    PrestartStep as PortPrestart, Process, ProcessExit, RestartRule, StartFailure, StopRule,
    WorkloadKey, WorkloadState, Workloads,
};
use weft_platform::Refusal;
use weft_testkit::cloudspec::{self, ProcessWorld};
use weft_testkit::ControlHost;
use weft_types::node::{
    LocalEndpointSessionData, LocalEndpointSessionSnapshot, LocalEndpointSessionState,
};
use weft_types::primitives::Uuid;
use weft_types::shared::{
    AssignmentId, CloudId, InstanceId, IsolationLevel, LocalEndpointSessionId, NodeId,
};
use weft_types::workloads::{
    Check, CheckKind, CheckRole, KillScope as SpecKill, PrestartStep, ProcessRestart, RestartMode,
    Stop,
};

use crate::seeds::{self, HostProcess, Placed};

/// How long a test waits for what the agent does.
const LIMIT: Duration = Duration::from_secs(20);

/// The time between two passes of the follower in these tests.
const PASS: Duration = Duration::from_millis(20);

/// The scheduler, which orders an assignment stopped (`weft.nodes.Stop`) and releases one whose
/// lease ended.
const SCHEDULER: &str = "weft.actors.Scheduler";

/// An exec port that runs nothing and counts its calls: a process instance never reaches it, so
/// a refusal in the report is the `workloads` port's, not this port's.
#[derive(Default)]
struct NoExec(AtomicUsize);

impl NoExec {
    fn calls(&self) -> usize {
        self.0.load(Ordering::SeqCst)
    }
}

impl Exec for NoExec {
    fn run(&self, _: &Process, _: &mut dyn FnMut(ExecState)) -> Result<Exited, ExecError> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Err(Refusal::NotServed {
            operation: "exec in a process test".to_owned(),
        }
        .into())
    }
}

/// A report file of this test process named `name`, absent.
fn report_path(name: &str) -> PathBuf {
    let path = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("process-{name}-{}.jsonl", std::process::id()));
    let _ = std::fs::remove_file(&path);
    path
}

/// The node's own records (`weft.node`) on the control host of the test, through the agent's
/// production adapter ([`ControlRecords`]): each call is kept with what it answered, the outcome
/// (`started`, `restarted`, `committed`, `stopped`, …) or `refused: <why>`.
struct HostRecords {
    records: ControlRecords<'static>,
    calls: Mutex<Vec<(&'static str, String)>>,
    /// How long each `StartProcess` waits before it reaches the control host.
    start_delay: Duration,
}

impl HostRecords {
    /// Records on `host`.
    fn leaked(host: &ControlHost) -> &'static Self {
        Self::slow(host, Duration::ZERO)
    }

    /// Records on `host` whose `StartProcess` waits `start_delay` before it reaches the control
    /// host: a slow answer, as on a loaded control host.
    fn slow(host: &ControlHost, start_delay: Duration) -> &'static Self {
        let client: &'static Client = Box::leak(Box::new(Client::new(host.address())));
        Box::leak(Box::new(Self {
            records: ControlRecords::new(client),
            calls: Mutex::default(),
            start_delay,
        }))
    }

    /// Each call so far, with what it answered.
    fn calls(&self) -> Vec<(&'static str, String)> {
        self.calls.lock().expect("the calls").clone()
    }

    /// Keeps `command` with `answered` (`taken` names an accepted answer) and hands it on.
    fn keep(
        &self,
        command: &'static str,
        answered: Result<String, String>,
        taken: impl FnOnce(&str) -> String,
    ) -> Result<String, String> {
        let kept = match &answered {
            Ok(answer) => taken(answer),
            Err(refusal) => format!("refused: {refusal}"),
        };
        self.calls.lock().expect("the calls").push((command, kept));
        answered
    }
}

impl NodeRecords for HostRecords {
    fn start_process(
        &self,
        node_id: &str,
        assignment_id: &str,
        instance_id: &str,
        process: &str,
    ) -> Result<String, String> {
        std::thread::sleep(self.start_delay);
        let answered = self
            .records
            .start_process(node_id, assignment_id, instance_id, process);
        self.keep("StartProcess", answered, |_| "started".to_owned())
    }

    fn restart_process(
        &self,
        local_process_id: &str,
        node_id: &str,
        restarts_in_window: i64,
        backoff_seconds: i64,
    ) -> Result<String, String> {
        let answered = self.records.restart_process(
            local_process_id,
            node_id,
            restarts_in_window,
            backoff_seconds,
        );
        self.keep("RestartProcess", answered, str::to_owned)
    }

    fn stop_process(&self, local_process_id: &str, node_id: &str) -> Result<String, String> {
        let answered = self.records.stop_process(local_process_id, node_id);
        self.keep("StopProcess", answered, str::to_owned)
    }
}

/// Runs a follower of `node_id` on the control host at `host` on a thread of its own, with
/// `workloads` as its `workloads` port and `records` as its records (none: the follower's
/// defaults) and an exec port that counts its calls, writing to the report named `name`: the
/// report's path and the exec port.
fn follow(
    host: &ControlHost,
    node_id: &str,
    workloads: Option<&'static (dyn Workloads + Sync)>,
    records: Option<&'static HostRecords>,
    name: &str,
) -> (PathBuf, &'static NoExec) {
    let report = report_path(name);
    let client: &'static Client = Box::leak(Box::new(Client::new(host.address())));
    let node_id: &'static str = Box::leak(node_id.to_owned().into_boxed_str());
    let open: &'static Mutex<Report> = Box::leak(Box::new(Mutex::new(
        Report::open(&report).expect("the report file opens"),
    )));
    let exec: &'static NoExec = Box::leak(Box::default());
    std::thread::spawn(move || {
        let mut follower = Follower::new(client, node_id, exec, open).pacing(PASS, 4);
        if let Some(workloads) = workloads {
            follower = follower.workloads(workloads);
        }
        if let Some(records) = records {
            follower = follower.records(records);
        }
        follower.follow()
    });
    (report, exec)
}

/// The calls of `command` in `records`, each with its outcome.
fn calls(records: &HostRecords, command: &str) -> Vec<String> {
    records
        .calls()
        .into_iter()
        .filter(|(called, _)| *called == command)
        .map(|(_, outcome)| outcome)
        .collect()
}

/// The complete lines of the report file at `path`.
fn lines(path: &Path) -> Vec<Value> {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let complete = text.rfind('\n').map_or("", |end| &text[..end]);
    complete
        .lines()
        .map(|line| serde_json::from_str(line).expect("a report line"))
        .collect()
}

/// Waits until `done` holds, at most [`LIMIT`]; `what` and `state` name what was missing.
fn wait_until(what: &str, state: impl Fn() -> String, done: impl Fn() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(
            start.elapsed() < LIMIT,
            "{what} after {LIMIT:?}: {}",
            state()
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// The `state` of `instance_id` in `weft.workloads.Instances`.
fn state(client: &Client, instance_id: &str) -> Value {
    let answer = client.view("weft.workloads.Instances", &[]).ok_body(200);
    answer["rows"]
        .as_array()
        .expect("rows")
        .iter()
        .find(|row| row["instance_id"] == json!(instance_id))
        .map(|row| row["state"].clone())
        .unwrap_or(Value::Null)
}

/// How many of `events` are `Restarting`.
fn restarts(events: &[StubEvent]) -> usize {
    events
        .iter()
        .filter(|event| matches!(event, StubEvent::Restarting { .. }))
        .count()
}

/// How many of `events` are `Command`: the starts of the command, the first one included.
fn commands(events: &[StubEvent]) -> usize {
    events
        .iter()
        .filter(|event| matches!(event, StubEvent::Command { .. }))
        .count()
}

/// The stop rules of the `Stopped` events.
fn stops(events: &[StubEvent]) -> Vec<StopRule> {
    events
        .iter()
        .filter_map(|event| match event {
            StubEvent::Stopped { rule, .. } => Some(*rule),
            _ => None,
        })
        .collect()
}

/// The request lines of `operation` in `log`.
fn requests<'a>(log: &'a [Value], operation: &str) -> Vec<&'a Value> {
    log.iter()
        .filter(|line| line["kind"] == "request" && line["operation"] == operation)
        .collect()
}

/// The binding lines of `binding` in `log`.
fn bindings<'a>(log: &'a [Value], binding: &str) -> Vec<&'a Value> {
    log.iter()
        .filter(|line| line["kind"] == "binding" && line["binding"] == binding)
        .collect()
}

/// The event lines of `name` in `log`.
fn events<'a>(log: &'a [Value], name: &str) -> Vec<&'a Value> {
    log.iter()
        .filter(|line| line["kind"] == "event" && line["name"] == name)
        .collect()
}

/// Asserts that `answer` to `weft.nodes.ReleaseAssignment` is its `released` outcome, a `2xx`,
/// with no `unmet obligation` in it (`story:release-assignment-closes-sessions`).
fn released_without_unmet(answer: &weft_client::Answer) {
    assert!(
        (200..300).contains(&answer.status),
        "{} {}",
        answer.status,
        answer.body
    );
    assert_eq!(answer.body["outcome"], json!("released"), "{}", answer.body);
    assert!(
        !answer.body.to_string().contains("unmet obligation"),
        "{}",
        answer.body
    );
}

/// Sets the lease of every assignment of `rows` renewed long ago, so that
/// `weft.nodes.ReleaseAssignment` finds it ended.
fn lease_ended(rows: &mut [Row]) {
    for row in rows {
        if let Row::Assignment(assignment) = row {
            assignment.data.lease_renewed_at =
                weft_types::primitives::Timestamp("2026-01-01T00:00:00Z".to_owned());
        }
    }
}

/// The workload key of the `main` process of `placed`.
fn key(placed: &Placed) -> WorkloadKey {
    WorkloadKey::new(placed.assignment_id.clone(), "main")
}

/// Acceptance of `story:slot-node-process`. A submission whose architecture has one `kind:
/// process` part with `environment`, one `prestart` step, `stop: {grace: 2s, kill: group}` and
/// `restart: {policy: always, delay: 1s, keep_down_on_exit: [2]}` is planned and applied; its
/// workload's instance, placed on a node by seed (placement is `story:slot-node-pool-placement`),
/// reaches `Running` through the stub `workloads` port after the prestart step ran. An exit 1 is
/// restarted after 1 s and recorded with `weft.node.RestartProcess`; an exit 2 keeps it down; a
/// stop reaches the port with grace 2 s and kill `Group`.
#[test]
fn a_planned_process_part_runs_restarts_after_its_delay_stays_down_on_its_code_and_stops_with_its_rule(
) {
    let mut host = ControlHost::start();
    let client = host.client();
    let world = ProcessWorld::new(&client);
    let applied = world.apply(
        &client,
        &cloudspec::submission_with_part("daemon", &cloudspec::process_part()),
    );
    assert_eq!(applied.status, 202, "{}", applied.body);
    let workload_id = applied.body["parts"][0]["workload_id"]
        .as_str()
        .expect("the applied part's workload")
        .to_owned();

    host.stop();
    let workload = {
        let ports = Ports::open(&host.state_path()).expect("the state file opens");
        WorkloadStorage::get(
            &ports,
            &weft_types::shared::WorkloadId(Uuid(workload_id.clone())),
        )
        .expect("the applied workload")
        .data
    };
    let mut rows = Vec::new();
    let placed = seeds::assigned(
        &mut rows,
        &CloudId(Uuid(weft_impl::context::mint())),
        &workload,
        IsolationLevel::None,
    );
    weft_testkit::seed(&host.state_path(), rows);
    let host = host.restart();
    let records = HostRecords::leaked(&host);
    let client = host.client();
    let seq = host.last_seq();

    let stub: &'static StubWorkloads = Box::leak(Box::new(StubWorkloads::new()));
    let (report, exec) = follow(
        &host,
        &placed.node_id,
        Some(stub),
        Some(records),
        "acceptance",
    );
    let key = key(&placed);

    // Running through the port, after the prestart step ran.
    wait_until(
        "the instance does not read Running",
        || {
            format!(
                "{} {:?} {:?}",
                state(&client, &placed.instance_id),
                stub.events(),
                lines(&report)
            )
        },
        || state(&client, &placed.instance_id) == json!("Running"),
    );
    let events = stub.events();
    let StubEvent::Started { key: started, spec } = &events[0] else {
        panic!("the first event is no start: {events:?}");
    };
    assert_eq!(started, &key);
    assert_eq!(spec.argv, vec!["poold", "serve"]);
    assert_eq!(
        spec.env
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect::<Vec<_>>(),
        vec![("POOLD_LOG", "info"), ("POOLD_SLOTS", "8")]
    );
    assert_eq!(spec.run_as.as_deref(), Some("deployer"));
    assert_eq!(
        spec.isolation,
        Some(PortIsolation::None),
        "the instance's minimum isolation reaches the port"
    );
    assert_eq!(
        spec.prestart,
        vec![PortPrestart::new(["mkdir", "-p", "/srv/pool"]).privileged(true)]
    );
    assert_eq!(
        spec.stop,
        StopRule::new(Duration::from_secs(2), KillScope::Group)
    );
    assert_eq!(
        spec.restart,
        RestartRule::default(),
        "the agent decides restarts itself and passes Never"
    );
    assert_eq!(
        events[1..3],
        [
            StubEvent::Prestart {
                key: key.clone(),
                step: 0,
                privileged: true
            },
            StubEvent::Command { key: key.clone() },
        ],
        "{events:?}"
    );

    // Exit 1: restarted after the delay of 1 s, and reported. The case needs that value: it is
    // the story's workload (`cloudspec::process_part`), and a workload states its delay in whole
    // seconds (`follow/supervise.rs`), so 1 s is the least it can state
    // (`story:test-step-timer-waits`).
    let exited = Instant::now();
    stub.exit(&key, ProcessExit::Code(1));
    wait_until(
        "no restart",
        || format!("{:?}", stub.events()),
        || restarts(&stub.events()) == 1,
    );
    let waited = exited.elapsed();
    assert!(
        waited >= Duration::from_secs(1),
        "restarted {waited:?} after the exit, before the delay of 1 s"
    );
    wait_until(
        "no RestartProcess",
        || format!("{:?}", records.calls()),
        || !calls(records, "RestartProcess").is_empty(),
    );
    assert_eq!(
        records.calls(),
        vec![
            ("StartProcess", "started".to_owned()),
            ("RestartProcess", "restarted".to_owned()),
        ]
    );
    wait_until(
        "the command does not run again",
        || format!("{:?}", stub.events()),
        || commands(&stub.events()) == 2,
    );
    assert_eq!(
        stub.events()
            .iter()
            .filter(|event| matches!(event, StubEvent::Prestart { .. }))
            .count(),
        2,
        "the prestart step runs again before the command"
    );

    // Exit 2: kept down, past the delay.
    stub.exit(&key, ProcessExit::Code(2));
    wait_until(
        "no line keeps it down",
        || format!("{:?}", lines(&report)),
        || {
            lines(&report).iter().any(|line| {
                line["instance_id"] == json!(placed.instance_id) && line["kept_down"] == true
            })
        },
    );
    std::thread::sleep(Duration::from_millis(1200));
    assert_eq!(restarts(&stub.events()), 1, "{:?}", stub.events());
    assert!(
        requests(&host.log_after(seq), "weft.workloads.RecordInstanceExited").is_empty(),
        "an exit kept down under Always is not recorded Exited"
    );
    assert_eq!(
        stub.observe(&key).expect("the stub holds it").state,
        WorkloadState::Exited
    );

    // A stop reaches the port with grace 2 s and kill Group.
    let ordered = client
        .command(
            "weft.nodes.Stop",
            SCHEDULER,
            json!({}),
            json!({"assignment_id": placed.assignment_id}),
        )
        .expect("the control host answers");
    assert_eq!(
        ordered.body["outcome"],
        json!("ordered"),
        "{}",
        ordered.body
    );
    wait_until(
        "no stop",
        || format!("{:?}", stub.events()),
        || !stops(&stub.events()).is_empty(),
    );
    assert_eq!(
        stops(&stub.events()),
        vec![StopRule::new(Duration::from_secs(2), KillScope::Group)]
    );
    wait_until(
        "no StopProcess",
        || format!("{:?}", records.calls()),
        || !calls(records, "StopProcess").is_empty(),
    );
    assert_eq!(calls(records, "StopProcess"), vec!["stopped"]);
    assert_eq!(exec.calls(), 0, "a process instance reached the exec port");
}

/// One prestart step running `mkdir -p /srv/pool`, privileged as `privileged` says.
fn one_step(privileged: bool) -> Option<Vec<PrestartStep>> {
    Some(vec![PrestartStep {
        command: vec!["mkdir".to_owned(), "-p".to_owned(), "/srv/pool".to_owned()],
        privileged: Some(privileged),
    }])
}

/// The report lines of `instance_id` that carry `field`.
fn with(report: &Path, instance_id: &str, field: &str) -> Vec<Value> {
    lines(report)
        .into_iter()
        .filter(|line| line["instance_id"] == json!(instance_id) && line.get(field).is_some())
        .collect()
}

/// Waits until the report holds a `pass` line numbered `passes` higher than the highest one
/// now: the agent has looked at its work list that many more times.
fn passes_later(report: &Path, passes: u64) {
    let pass = |lines: &[Value]| {
        lines
            .iter()
            .filter(|line| line.get("started").is_none())
            .filter_map(|line| line["pass"].as_u64())
            .max()
            .unwrap_or(0)
    };
    let target = pass(&lines(report)) + passes;
    wait_until(
        "the agent does not pass over its work list",
        || format!("{:?}", lines(report)),
        || pass(&lines(report)) >= target,
    );
}

/// Outcome 2: a prestart step that exits non-zero stops the start. The later steps and the
/// command do not run, the failure is one report line, and the instance never reads `Running`;
/// `RecordInstanceRunning` is never sent.
#[test]
fn a_failing_prestart_step_stops_the_start_and_the_instance_never_runs() {
    let (rows, placed) = seeds::process_on_one_node(
        HostProcess {
            prestart: one_step(false),
            ..HostProcess::default()
        },
        RestartMode::Always,
    );
    let host = ControlHost::start_seeded(rows);
    let seq = host.last_seq();
    let stub: &'static StubWorkloads = Box::leak(Box::new(StubWorkloads::new()));
    let key = key(&placed);
    stub.fail_start(
        &key,
        StartFailure::Prestart {
            step: 0,
            exit: ProcessExit::Code(1),
        },
    );
    let (report, exec) = follow(&host, &placed.node_id, Some(stub), None, "prestart-fails");
    wait_until(
        "no failure line",
        || format!("{:?}", lines(&report)),
        || !with(&report, &placed.instance_id, "failed").is_empty(),
    );
    assert_eq!(
        with(&report, &placed.instance_id, "failed"),
        vec![json!({
            "instance_id": placed.instance_id,
            "process": "main",
            "failed": "prestart",
            "step": 0,
            "exit_code": 1,
        })]
    );
    passes_later(&report, 3);
    let events = stub.events();
    assert!(
        events
            .iter()
            .all(|event| !matches!(event, StubEvent::Command { .. })),
        "{events:?}"
    );
    assert!(
        events.contains(&StubEvent::Prestart {
            key,
            step: 0,
            privileged: false
        }),
        "{events:?}"
    );
    assert_eq!(
        state(&host.client(), &placed.instance_id),
        json!("Starting")
    );
    assert_eq!(
        requests(&host.log_after(seq), "weft.workloads.RecordInstanceRunning").len(),
        0
    );
    assert_eq!(exec.calls(), 0, "a process instance reached the exec port");
}

/// Outcome 2: a privileged prestart step goes to the port as such; a port that cannot run one
/// refuses the start `NotServed`, which the report names, and nothing starts.
#[test]
fn a_privileged_step_on_a_port_that_cannot_run_it_is_refused_not_served() {
    let (rows, placed) = seeds::process_on_one_node(
        HostProcess {
            prestart: one_step(true),
            ..HostProcess::default()
        },
        RestartMode::Never,
    );
    let host = ControlHost::start_seeded(rows);
    let stub: &'static StubWorkloads = Box::leak(Box::new(StubWorkloads::without_privileged()));
    let (report, exec) = follow(&host, &placed.node_id, Some(stub), None, "privileged");
    wait_until(
        "no refusal line",
        || format!("{:?}", lines(&report)),
        || !with(&report, &placed.instance_id, "refusal").is_empty(),
    );
    assert_eq!(
        with(&report, &placed.instance_id, "refusal"),
        vec![json!({"instance_id": placed.instance_id, "refusal": "not-served"})]
    );
    assert_eq!(stub.events(), Vec::new());
    passes_later(&report, 2);
    assert_eq!(
        state(&host.client(), &placed.instance_id),
        json!("Starting")
    );
    assert_eq!(exec.calls(), 0, "a process instance reached the exec port");
}

/// Default deny: an agent given no `workloads` port starts no process workload; its start is
/// refused `NotServed` and reported.
#[test]
fn without_a_workloads_port_a_process_instance_is_refused_not_served() {
    let (rows, placed) = seeds::process_on_one_node(HostProcess::default(), RestartMode::Never);
    let host = ControlHost::start_seeded(rows);
    let (report, exec) = follow(&host, &placed.node_id, None, None, "no-port");
    wait_until(
        "no refusal line",
        || format!("{:?}", lines(&report)),
        || !with(&report, &placed.instance_id, "refusal").is_empty(),
    );
    assert_eq!(
        with(&report, &placed.instance_id, "refusal"),
        vec![json!({"instance_id": placed.instance_id, "refusal": "not-served"})]
    );
    assert_eq!(exec.calls(), 0, "a process instance reached the exec port");
}

/// Outcome 4 under `OnFailure` with no delay: an exit 1 is restarted at once and reported, with
/// the policy's initial backoff as the wait (`RestartProcess` refuses a wait below it); an exit 0
/// keeps the process down.
#[test]
fn on_failure_restarts_an_exit_1_and_keeps_an_exit_0_down() {
    let (rows, placed) = seeds::process_on_one_node(
        HostProcess {
            restart: Some(ProcessRestart {
                policy: RestartMode::OnFailure,
                delay: Some("0s".to_owned()),
                keep_down_on_exit: None,
            }),
            ..HostProcess::default()
        },
        RestartMode::OnFailure,
    );
    let host = ControlHost::start_seeded(rows);
    let records = HostRecords::leaked(&host);
    let stub: &'static StubWorkloads = Box::leak(Box::new(StubWorkloads::new()));
    let key = key(&placed);
    let (report, exec) = follow(
        &host,
        &placed.node_id,
        Some(stub),
        Some(records),
        "on-failure",
    );
    wait_until(
        "the instance does not read Running",
        || format!("{:?} {:?}", stub.events(), lines(&report)),
        || state(&host.client(), &placed.instance_id) == json!("Running"),
    );

    stub.exit(&key, ProcessExit::Code(1));
    wait_until(
        "the command does not run again",
        || format!("{:?}", stub.events()),
        || commands(&stub.events()) == 2,
    );
    wait_until(
        "no restarted line",
        || format!("{:?}", lines(&report)),
        || !with(&report, &placed.instance_id, "restarted").is_empty(),
    );
    wait_until(
        "no RestartProcess",
        || format!("{:?}", records.calls()),
        || !calls(records, "RestartProcess").is_empty(),
    );
    assert_eq!(calls(records, "RestartProcess"), vec!["restarted"]);

    stub.exit(&key, ProcessExit::Code(0));
    wait_until(
        "no line keeps it down",
        || format!("{:?}", lines(&report)),
        || {
            with(&report, &placed.instance_id, "kept_down")
                .iter()
                .any(|line| line["kept_down"] == true)
        },
    );
    passes_later(&report, 5);
    assert_eq!(restarts(&stub.events()), 1, "{:?}", stub.events());
    assert_eq!(
        with(&report, &placed.instance_id, "kept_down"),
        vec![
            json!({"instance_id": placed.instance_id, "process": "main", "exit_code": 1, "kept_down": false}),
            json!({"instance_id": placed.instance_id, "process": "main", "exit_code": 0, "kept_down": true}),
        ]
    );
    assert_eq!(exec.calls(), 0, "a process instance reached the exec port");
}

/// An exit seen through the `workloads` port goes the exec path's exit way
/// (`story:cloudspec-submission-job-exit`): a process of an instance of restart mode `Never`
/// that exits 0 is kept down, not restarted, and the instance is recorded with
/// `RecordInstanceExited` once and reads `Exited`.
#[test]
fn an_exit_0_under_never_is_kept_down_and_recorded_exited() {
    let (rows, placed) = seeds::process_on_one_node(HostProcess::default(), RestartMode::Never);
    let host = ControlHost::start_seeded(rows);
    let seq = host.last_seq();
    let stub: &'static StubWorkloads = Box::leak(Box::new(StubWorkloads::new()));
    let key = key(&placed);
    let (report, exec) = follow(&host, &placed.node_id, Some(stub), None, "never-exit");
    wait_until(
        "the instance does not read Running",
        || format!("{:?} {:?}", stub.events(), lines(&report)),
        || state(&host.client(), &placed.instance_id) == json!("Running"),
    );
    stub.exit(&key, ProcessExit::Code(0));
    wait_until(
        "the instance does not read Exited",
        || format!("{:?} {:?}", lines(&report), host.log_after(seq)),
        || state(&host.client(), &placed.instance_id) == json!("Exited"),
    );
    passes_later(&report, 3);
    let log = host.log_after(seq);
    assert_eq!(
        requests(&log, "weft.workloads.RecordInstanceExited").len(),
        1,
        "{log:?}"
    );
    assert_eq!(restarts(&stub.events()), 0, "{:?}", stub.events());
    assert_eq!(
        with(&report, &placed.instance_id, "kept_down"),
        vec![
            json!({"instance_id": placed.instance_id, "process": "main", "exit_code": 0, "kept_down": true})
        ]
    );
    assert_eq!(exec.calls(), 0, "a process instance reached the exec port");
}

/// Outcome 3 and the per-node decision: the assignment of a running process is released (its
/// lease ended, as when its node leaves the pool), and the agent stops the process through the
/// port with the workload's grace (`5m`) and kill scope (`Mixed`), and starts it nowhere else.
#[test]
fn a_released_assignment_stops_its_process_with_the_workloads_grace_and_kill_scope() {
    released_stops_its_process(Duration::ZERO, "released");
}

/// A `workloads` port whose stop waits, as `HostWorkloads` waits out the rule's grace for a
/// process that drains (`story:host-stop-grace`), until the case lets it end
/// ([`Draining::drained`]), then the stub stops the workload: the case decides when the grace has
/// passed, so it neither sleeps the grace nor depends on how fast the host runs
/// (`story:test-step-timer-waits`). It counts the stops begun, and the key of each.
struct Draining {
    stub: StubWorkloads,
    stopping: AtomicUsize,
    /// The key of each stop begun, in order.
    keys: Mutex<Vec<WorkloadKey>>,
    /// Whether the stops may end: false until [`Draining::drained`].
    drained: Mutex<bool>,
    /// Told when `drained` turns true.
    ended: Condvar,
}

impl Draining {
    /// Lets every stop begun and to come end.
    fn drained(&self) {
        *self
            .drained
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = true;
        self.ended.notify_all();
    }
}

impl Workloads for Draining {
    fn start(
        &self,
        key: &WorkloadKey,
        spec: &weft_platform::node::WorkloadSpec,
    ) -> Result<weft_platform::node::Observation, weft_platform::node::WorkloadError> {
        self.stub.start(key, spec)
    }

    fn stop(
        &self,
        key: &WorkloadKey,
        rule: &StopRule,
    ) -> Result<weft_platform::node::Observation, weft_platform::node::WorkloadError> {
        self.keys
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(key.clone());
        self.stopping.fetch_add(1, Ordering::SeqCst);
        let drained = self
            .drained
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        // At most the case's limit: a case that fails before it lets the stops end leaves no
        // thread waiting for ever.
        let (_drained, _) = self
            .ended
            .wait_timeout_while(drained, LIMIT, |drained| !*drained)
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        self.stub.stop(key, rule)
    }

    fn restart(
        &self,
        key: &WorkloadKey,
    ) -> Result<weft_platform::node::Observation, weft_platform::node::WorkloadError> {
        self.stub.restart(key)
    }

    fn observe(
        &self,
        key: &WorkloadKey,
    ) -> Result<weft_platform::node::Observation, weft_platform::node::WorkloadError> {
        self.stub.observe(key)
    }
}

/// `story:host-stop-grace`: a stop that waits out a long grace does not hold up the agent. The
/// assignment of one of two processes on the node is released and its stop, with the workload's
/// grace of 3 s (`grace: 3s`, kill `Mixed`), waits until the case lets it end ([`Draining`]);
/// meanwhile the other process exits and the agent sees it: its `kept_down` line is written while
/// the first stop still waits, and the first is reported stopped once it ended. The other
/// process's recorded exit ends its assignment (`story:terminal-instance-ends-assignment`), so it
/// is stopped once too, and neither twice.
#[test]
fn a_stop_that_waits_out_its_grace_does_not_hold_up_the_other_processes() {
    let (mut rows, first, second) = seeds::two_processes_on_one_node(
        HostProcess {
            stop: Some(Stop {
                grace: Some("3s".to_owned()),
                kill: Some(SpecKill::Mixed),
            }),
            ..HostProcess::default()
        },
        RestartMode::Never,
    );
    for row in &mut rows {
        if let Row::Assignment(assignment) = row {
            if assignment.data.assignment_id.0 .0 == first.assignment_id {
                assignment.data.lease_renewed_at =
                    weft_types::primitives::Timestamp("2026-01-01T00:00:00Z".to_owned());
            }
        }
    }
    let host = ControlHost::start_seeded(rows);
    let client = host.client();
    let port: &'static Draining = Box::leak(Box::new(Draining {
        stub: StubWorkloads::new(),
        stopping: AtomicUsize::new(0),
        keys: Mutex::new(Vec::new()),
        drained: Mutex::new(false),
        ended: Condvar::new(),
    }));
    let (report, _) = follow(&host, &first.node_id, Some(port), None, "draining");
    wait_until(
        "the instances do not read Running",
        || format!("{:?} {:?}", port.stub.events(), lines(&report)),
        || {
            state(&client, &first.instance_id) == json!("Running")
                && state(&client, &second.instance_id) == json!("Running")
        },
    );
    let released = client
        .command(
            "weft.nodes.ReleaseAssignment",
            SCHEDULER,
            json!({}),
            json!({"assignment_id": first.assignment_id}),
        )
        .expect("the control host answers");
    released_without_unmet(&released);
    wait_until(
        "the stop does not begin",
        || format!("{:?}", lines(&report)),
        || port.stopping.load(Ordering::SeqCst) == 1,
    );

    port.stub.exit(&key(&second), ProcessExit::Code(0));
    wait_until(
        "the other process's exit is not seen",
        || format!("{:?} {:?}", port.stub.events(), lines(&report)),
        || !with(&report, &second.instance_id, "kept_down").is_empty(),
    );
    assert!(
        stops(&port.stub.events()).is_empty(),
        "a stop ended before the case let it: {:?}",
        port.stub.events()
    );
    assert!(with(&report, &first.instance_id, "stopped").is_empty());

    port.drained();
    wait_until(
        "no stopped line",
        || format!("{:?}", lines(&report)),
        || !with(&report, &first.instance_id, "stopped").is_empty(),
    );
    let first_stops: Vec<StopRule> = port
        .stub
        .events()
        .iter()
        .filter_map(|event| match event {
            StubEvent::Stopped {
                key: stopped, rule, ..
            } if *stopped == key(&first) => Some(*rule),
            _ => None,
        })
        .collect();
    assert_eq!(
        first_stops,
        vec![StopRule::new(Duration::from_secs(3), KillScope::Mixed)],
        "the released process's stop reaches the port with the workload's grace and kill scope"
    );
    // story:terminal-instance-ends-assignment: the other instance's recorded exit ends its
    // assignment, so the agent stops its process too (a process whose assignment no longer reads
    // `Active`, the rule of `follow/supervise.rs`). No process's stop begins twice.
    let begun_for = |placed: &Placed| {
        port.keys
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .filter(|stopped| **stopped == key(placed))
            .count()
    };
    wait_until(
        "the stop of the exited process does not begin",
        || format!("{:?}", port.keys.lock().map(|keys| keys.clone())),
        || begun_for(&second) > 0,
    );
    assert_eq!(
        begun_for(&first),
        1,
        "a second stop of the released process began"
    );
    assert_eq!(
        begun_for(&second),
        1,
        "a second stop of the exited process began"
    );
}

/// `story:released-assignment-start-race`: the instance reads `Running` only once the node's
/// records hold its process (`weft.node.StartProcess` answered), so an assignment released after
/// the instance reads `Running` finds its process recorded and stopped, however slowly the
/// control host answers `StartProcess` (here 300 ms later). Before, the agent recorded the
/// instance `Running` first, and a release in between made `StartProcess` answer 409
/// `assignment-not-held`.
#[test]
fn a_released_assignment_stops_its_process_also_when_its_start_is_recorded_slowly() {
    released_stops_its_process(Duration::from_millis(300), "released-slow");
}

/// The released-assignment case, with `StartProcess` answered `start_delay` late, writing to the
/// report named `name`.
fn released_stops_its_process(start_delay: Duration, name: &str) {
    let (mut rows, placed) = seeds::process_on_one_node(
        HostProcess {
            stop: Some(Stop {
                grace: Some("5m".to_owned()),
                kill: Some(SpecKill::Mixed),
            }),
            ..HostProcess::default()
        },
        RestartMode::Never,
    );
    lease_ended(&mut rows);
    let host = ControlHost::start_seeded(rows);
    let records = HostRecords::slow(&host, start_delay);
    let client = host.client();
    let seq = host.last_seq();
    let stub: &'static StubWorkloads = Box::leak(Box::new(StubWorkloads::new()));
    let (report, exec) = follow(&host, &placed.node_id, Some(stub), Some(records), name);
    wait_until(
        "the instance does not read Running",
        || format!("{:?} {:?}", stub.events(), lines(&report)),
        || state(&client, &placed.instance_id) == json!("Running"),
    );
    // `story:released-assignment-start-race`: an instance that reads `Running` has its process
    // recorded already, so the release below cannot overtake `StartProcess`.
    assert_eq!(
        calls(records, "StartProcess"),
        vec!["started".to_owned()],
        "{:?}",
        records.calls()
    );
    let released = client
        .command(
            "weft.nodes.ReleaseAssignment",
            SCHEDULER,
            json!({}),
            json!({"assignment_id": placed.assignment_id}),
        )
        .expect("the control host answers");
    // `story:release-assignment-closes-sessions`: the release answers `released`, and delivering
    // its `AssignmentReleased` meets no unmet obligation. The instance opened no endpoint session,
    // so `node-close-endpoint-on-release` invokes nothing; its process's record is `Running`, so
    // `node-stop-processes-on-release` stops that record on the control host
    // (`weft.node.StopAssignmentProcesses`) before the agent sees the release.
    released_without_unmet(&released);
    let log = host.log_after(seq);
    assert!(
        bindings(&log, "node-close-endpoint-on-release").is_empty(),
        "{log:?}"
    );
    let stopping = bindings(&log, "node-stop-processes-on-release");
    assert_eq!(stopping.len(), 1, "{log:?}");
    assert_eq!(stopping[0]["result"], json!("applied"), "{log:?}");
    assert_eq!(
        events(&log, "weft.node.LocalProcessStopped").len(),
        1,
        "{log:?}"
    );
    wait_until(
        "no stop",
        || format!("{:?}", stub.events()),
        || !stops(&stub.events()).is_empty(),
    );
    assert_eq!(
        stops(&stub.events()),
        vec![StopRule::new(Duration::from_secs(300), KillScope::Mixed)]
    );
    wait_until(
        "no stopped line",
        || format!("{:?}", lines(&report)),
        || !with(&report, &placed.instance_id, "stopped").is_empty(),
    );
    passes_later(&report, 3);
    let started = stub
        .events()
        .iter()
        .filter(|event| matches!(event, StubEvent::Started { .. }))
        .count();
    assert_eq!(started, 1, "{:?}", stub.events());
    assert_eq!(stops(&stub.events()).len(), 1, "{:?}", stub.events());
    // The agent's own record of the stop finds it recorded by the release: `already-stopped`,
    // which it takes as done.
    assert_eq!(
        records.calls(),
        vec![
            ("StartProcess", "started".to_owned()),
            ("StopProcess", "already-stopped".to_owned()),
        ]
    );
    assert_eq!(exec.calls(), 0, "a process instance reached the exec port");
}

/// `story:release-assignment-closes-sessions`: the release of an assignment whose instance holds
/// an `Open` session on its node's local endpoint answers `released` with no unmet obligation,
/// and `node-close-endpoint-on-release` closes that session through
/// `weft.node.CloseAssignmentEndpointSessions`: it reads `Closed` and its
/// `LocalEndpointSessionClosed` is on the log. No node agent runs.
#[test]
fn a_released_assignment_closes_its_open_endpoint_session() {
    let (mut rows, placed) = seeds::process_on_one_node(HostProcess::default(), RestartMode::Never);
    lease_ended(&mut rows);
    let session_id = weft_impl::context::mint();
    rows.push(Row::LocalEndpointSession(LocalEndpointSessionSnapshot {
        state: LocalEndpointSessionState::Open,
        data: LocalEndpointSessionData {
            endpoint_session_id: LocalEndpointSessionId(Uuid(session_id.clone())),
            node_id: NodeId(Uuid(placed.node_id.clone())),
            assignment_id: AssignmentId(Uuid(placed.assignment_id.clone())),
            instance_id: InstanceId(Uuid(placed.instance_id.clone())),
            identity_requests: 1,
            secret_requests: 0,
            opened_at: weft_types::primitives::Timestamp("2026-01-01T00:00:00Z".to_owned()),
        },
    }));
    let mut host = ControlHost::start_seeded(rows);
    let client = host.client();
    let seq = host.last_seq();
    let released = client
        .command(
            "weft.nodes.ReleaseAssignment",
            SCHEDULER,
            json!({}),
            json!({"assignment_id": placed.assignment_id}),
        )
        .expect("the control host answers");
    released_without_unmet(&released);
    let log = host.log_after(seq);
    let closing = bindings(&log, "node-close-endpoint-on-release");
    assert_eq!(closing.len(), 1, "{log:?}");
    assert_eq!(closing[0]["result"], json!("applied"), "{log:?}");
    // No agent ran, so no process record exists and `node-stop-processes-on-release` invokes
    // nothing.
    assert!(
        bindings(&log, "node-stop-processes-on-release").is_empty(),
        "{log:?}"
    );
    assert_eq!(
        events(&log, "weft.node.LocalEndpointSessionClosed").len(),
        1,
        "{log:?}"
    );
    host.stop();
    let ports = Ports::open(&host.state_path()).expect("the state file opens");
    let session =
        LocalEndpointSessionStorage::get(&ports, &LocalEndpointSessionId(Uuid(session_id.clone())))
            .expect("the session row");
    assert_eq!(session.state, LocalEndpointSessionState::Closed);
    assert_eq!(session.data.identity_requests, 1);
}

/// A duration of `u64::MAX` seconds as a workload states it: no `Instant` can be advanced by it.
fn past_the_longest() -> String {
    format!("{}s", u64::MAX)
}

/// A `workloads` port whose stop sets its deadline as `HostWorkloads` does (the current instant
/// plus the rule's grace, `story:host-stop-grace`), then lets the stub stop the workload.
struct Deadline(StubWorkloads);

impl Workloads for Deadline {
    fn start(
        &self,
        key: &WorkloadKey,
        spec: &weft_platform::node::WorkloadSpec,
    ) -> Result<weft_platform::node::Observation, weft_platform::node::WorkloadError> {
        self.0.start(key, spec)
    }

    fn stop(
        &self,
        key: &WorkloadKey,
        rule: &StopRule,
    ) -> Result<weft_platform::node::Observation, weft_platform::node::WorkloadError> {
        let deadline = Instant::now() + rule.grace;
        assert!(deadline >= Instant::now());
        self.0.stop(key, rule)
    }

    fn restart(
        &self,
        key: &WorkloadKey,
    ) -> Result<weft_platform::node::Observation, weft_platform::node::WorkloadError> {
        self.0.restart(key)
    }

    fn observe(
        &self,
        key: &WorkloadKey,
    ) -> Result<weft_platform::node::Observation, weft_platform::node::WorkloadError> {
        self.0.observe(key)
    }
}

/// `story:stop-grace-overflow`, acceptance 1: a workload stating `stop.grace:
/// 18446744073709551615s` is stopped with the default grace (a grace past the longest is not
/// understood), so the port's deadline does not overflow and the stop is reported.
#[test]
fn a_stop_grace_past_the_longest_stops_with_the_default_grace() {
    let (mut rows, placed) = seeds::process_on_one_node(
        HostProcess {
            stop: Some(Stop {
                grace: Some(past_the_longest()),
                kill: Some(SpecKill::Mixed),
            }),
            ..HostProcess::default()
        },
        RestartMode::Never,
    );
    lease_ended(&mut rows);
    let host = ControlHost::start_seeded(rows);
    let client = host.client();
    let port: &'static Deadline = Box::leak(Box::new(Deadline(StubWorkloads::new())));
    let (report, _) = follow(&host, &placed.node_id, Some(port), None, "grace-overflow");
    wait_until(
        "the instance does not read Running",
        || format!("{:?} {:?}", port.0.events(), lines(&report)),
        || state(&client, &placed.instance_id) == json!("Running"),
    );
    let released = client
        .command(
            "weft.nodes.ReleaseAssignment",
            SCHEDULER,
            json!({}),
            json!({"assignment_id": placed.assignment_id}),
        )
        .expect("the control host answers");
    released_without_unmet(&released);
    wait_until(
        "no stopped line",
        || format!("{:?} {:?}", port.0.events(), lines(&report)),
        || !with(&report, &placed.instance_id, "stopped").is_empty(),
    );
    assert_eq!(
        stops(&port.0.events()),
        vec![StopRule::new(StopRule::DEFAULT_GRACE, KillScope::Mixed)]
    );
}

/// `story:stop-grace-overflow`, acceptance 2: a workload stating `restart.delay:
/// 18446744073709551615s` under `OnFailure` restarts an exit 1 with no delay (a delay past the
/// longest is not understood), and the agent's restart deadline does not overflow.
#[test]
fn a_restart_delay_past_the_longest_restarts_without_delay() {
    let (rows, placed) = seeds::process_on_one_node(
        HostProcess {
            restart: Some(ProcessRestart {
                policy: RestartMode::OnFailure,
                delay: Some(past_the_longest()),
                keep_down_on_exit: None,
            }),
            ..HostProcess::default()
        },
        RestartMode::OnFailure,
    );
    let host = ControlHost::start_seeded(rows);
    let records = HostRecords::leaked(&host);
    let stub: &'static StubWorkloads = Box::leak(Box::new(StubWorkloads::new()));
    let (report, _) = follow(
        &host,
        &placed.node_id,
        Some(stub),
        Some(records),
        "delay-overflow",
    );
    wait_until(
        "the instance does not read Running",
        || format!("{:?} {:?}", stub.events(), lines(&report)),
        || state(&host.client(), &placed.instance_id) == json!("Running"),
    );
    stub.exit(&key(&placed), ProcessExit::Code(1));
    wait_until(
        "the command does not run again",
        || format!("{:?} {:?}", stub.events(), lines(&report)),
        || commands(&stub.events()) == 2,
    );
    assert_eq!(restarts(&stub.events()), 1, "{:?}", stub.events());
}

/// `story:stop-grace-overflow`, outcome 2: a `Ready` check of kind `Command` stating
/// `initial_delay_seconds` and `period_seconds` of `i64::MAX` (past the longest) takes their
/// least (at once, every second), so the probe's pauses do not overflow and it runs twice.
#[test]
fn ready_check_seconds_past_the_longest_take_their_least() {
    let (mut rows, placed) = seeds::process_on_one_node(HostProcess::default(), RestartMode::Never);
    for row in &mut rows {
        if let Row::Instance(instance) = row {
            for process in &mut instance.data.processes {
                process.checks.push(Check {
                    role: CheckRole::Ready,
                    kind: CheckKind::Command,
                    port: None,
                    path: None,
                    command: Some(vec!["true".to_owned()]),
                    service: None,
                    initial_delay_seconds: i64::MAX,
                    period_seconds: i64::MAX,
                    timeout_seconds: 1,
                    failure_threshold: 3,
                    success_threshold: 1,
                });
            }
        }
    }
    let host = ControlHost::start_seeded(rows);
    let stub: &'static StubWorkloads = Box::leak(Box::new(StubWorkloads::new()));
    let (report, exec) = follow(&host, &placed.node_id, Some(stub), None, "check-overflow");
    wait_until(
        "the check does not run twice",
        || format!("{} {:?}", exec.calls(), lines(&report)),
        || exec.calls() >= 2,
    );
}
