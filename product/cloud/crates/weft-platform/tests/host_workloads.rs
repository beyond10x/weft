//! The `workloads` port on substrate's host processes for isolation `None`
//! (`story:ports-node-workloads-local`, acceptance 1): [`HostWorkloads`] against the stand-in of
//! [`crate::fake_processes`], a fake `/v1/processes` server on a Unix socket in a directory of this
//! test run. No `substrate-daemon`, no request that leaves the host. Restart delays and leases are
//! short (a lease of 1 s, substrate's least), never substrate's 10 s grace.

use std::process::Command;
use std::time::{Duration, Instant};

use serde_json::Value;
use weft_platform::local::host_process::{self, HostProcessClient};
use weft_platform::local::workloads::{HostWorkloads, HostWorkloadsConfig};
use weft_platform::node::{
    CpuPriority, IsolationLevel, KillScope, Observation, PrestartStep, ProcessExit, ProcessLimits,
    RestartMode, RestartRule, StartFailure, StopEnd, StopRule, WorkloadError, WorkloadKey,
    WorkloadSpec, WorkloadState, Workloads,
};
use weft_platform::Refusal;

use crate::fake_processes::FakeProcesses;

/// The substrate daemon's user in these cases.
const USER: &str = "builder";
/// The node agent's session, the owner session of every record.
const SESSION: &str = "weft-agent-node-1";

fn key() -> WorkloadKey {
    WorkloadKey::new("assignment-1", "main")
}

fn config(fake: &FakeProcesses) -> HostWorkloadsConfig {
    HostWorkloadsConfig::new(fake.socket(), fake.cgroup_root(), USER, SESSION)
        .poll(Duration::from_millis(10))
}

fn adapter(fake: &FakeProcesses) -> HostWorkloads {
    HostWorkloads::new(config(fake))
}

/// A spec this adapter runs: isolation `None`, as the daemon's user, a grace of 5 s, kill `Group`.
fn spec<I, S>(argv: I) -> WorkloadSpec
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    WorkloadSpec::new(argv)
        .isolation(IsolationLevel::None)
        .run_as(USER)
        .stop(StopRule::new(Duration::from_secs(5), KillScope::Group))
}

fn observe(port: &dyn Workloads) -> Observation {
    port.observe(&key())
        .expect("the adapter knows the workload")
}

/// Observes until `done` holds, at most 5 s.
fn observe_until(port: &dyn Workloads, done: impl Fn(&Observation) -> bool) -> Observation {
    let start = Instant::now();
    loop {
        let observation = observe(port);
        if done(&observation) {
            return observation;
        }
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "after 5 s: {observation:?}"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn starts(fake: &FakeProcesses) -> Vec<Value> {
    fake.requests()
        .into_iter()
        .filter(|request| request.method == "POST" && request.target == "/v1/processes")
        .map(|request| request.body)
        .collect()
}

/// Acceptance 1, first case: a planned process part with two prestart steps starts them in
/// order, each to its end, then the command, each one host process with the profile `host`, the
/// node agent's session as its owner session, the workload key in its reason and a lease; the
/// workload reaches `Running`, and `processes` answers the pids of the record's `cgroup.procs`
/// (`<delegated root>/substrate-hp_<id>`), the root of the tree first: the test process, whose
/// child `sleep` is listed before it.
#[test]
fn two_prestart_steps_run_in_order_then_the_command_runs_and_its_cgroup_names_its_processes() {
    let fake = FakeProcesses::start();
    fake.ends_at_once("/usr/bin/prepare", 0);
    let mut child = Command::new("sleep")
        .arg("30")
        .spawn()
        .expect("sleep starts");
    fake.pids(&[child.id(), std::process::id()]);
    let host = adapter(&fake);
    let port: &dyn Workloads = &host;
    let spec = spec(["/usr/bin/daemon", "serve"])
        .env("DAEMON_LOG", "info")
        .working_dir("/srv/daemon")
        .prestart(PrestartStep::new(["/usr/bin/prepare", "one"]))
        .prestart(PrestartStep::new(["/usr/bin/prepare", "two"]));

    let started = port.start(&key(), &spec).expect("the start is accepted");
    let running = if started.state == WorkloadState::Running {
        started
    } else {
        observe_until(port, |o| o.state == WorkloadState::Running)
    };
    assert_eq!(running.restarts, 0, "{running:?}");
    let processes = port.processes(&key()).expect("the processes are named");
    let _ = child.kill();
    let _ = child.wait();

    assert_eq!(
        fake.started(),
        vec![
            vec!["/usr/bin/prepare".to_owned(), "one".to_owned()],
            vec!["/usr/bin/prepare".to_owned(), "two".to_owned()],
            vec!["/usr/bin/daemon".to_owned(), "serve".to_owned()],
        ]
    );
    let records = fake.records();
    assert_eq!(records[0].ended_by.as_deref(), Some("exit"), "{records:?}");
    assert_eq!(records[1].ended_by.as_deref(), Some("exit"), "{records:?}");
    for input in starts(&fake).iter().map(|body| &body["input"]) {
        assert_eq!(input["profile"], "host", "{input}");
        assert_eq!(input["owner"]["session"], SESSION, "{input}");
        assert_eq!(input["cwd"], "/srv/daemon", "{input}");
        assert_eq!(input["env"]["DAEMON_LOG"], "info", "{input}");
        assert!(
            input["reason"]
                .as_str()
                .is_some_and(|reason| reason.contains("assignment-1/main")),
            "{input}"
        );
        assert!(input["lease"]["ttl_ms"].as_u64().is_some(), "{input}");
    }
    let names: Vec<_> = starts(&fake)
        .iter()
        .map(|body| {
            body["input"]["owner"]["name"]
                .as_str()
                .unwrap_or_default()
                .to_owned()
        })
        .collect();
    assert_eq!(
        names.len(),
        names
            .iter()
            .collect::<std::collections::BTreeSet<_>>()
            .len(),
        "each record has an owner name of its own: {names:?}"
    );
    assert_eq!(processes, vec![std::process::id(), child.id()]);
}

/// Acceptance 1: an exit under restart policy `always` with a delay makes a second record after
/// the delay, not before, and `restarts` counts it. The adapter takes any duration; the case
/// states 300 ms, not the `delay: 1s` of the story's workload, so it does not wait a second
/// (`story:test-step-timer-waits`).
#[test]
fn an_exit_under_restart_always_makes_a_second_record_after_its_delay() {
    let fake = FakeProcesses::start();
    let host = adapter(&fake);
    let port: &dyn Workloads = &host;
    let delay = Duration::from_millis(300);
    let spec = spec(["/usr/bin/daemon"]).restart(RestartRule::new(RestartMode::Always, delay));
    port.start(&key(), &spec).expect("the start is accepted");
    observe_until(port, |o| o.state == WorkloadState::Running);

    fake.exit(0, 3);
    let exited_at = Instant::now();
    let restarting = observe(port);
    assert_eq!(
        restarting.state,
        WorkloadState::Restarting,
        "{restarting:?}"
    );
    assert_eq!(restarting.last_exit, Some(ProcessExit::Code(3)));
    assert_eq!(observe(port).state, WorkloadState::Restarting);
    assert_eq!(fake.started().len(), 1, "no second record before the delay");

    let running = observe_until(port, |o| o.state == WorkloadState::Running);
    assert!(exited_at.elapsed() >= delay, "restarted before its delay");
    assert_eq!(running.restarts, 1, "{running:?}");
    assert_eq!(running.last_exit, Some(ProcessExit::Code(3)), "{running:?}");
    assert_eq!(fake.started().len(), 2, "{:?}", fake.records());
}

/// Acceptance 1: an exit code listed in `keep_down_on_exit` keeps the workload down (`Exited`)
/// under `always`: no second record, also after the delay.
#[test]
fn an_exit_code_listed_in_keep_down_on_exit_stays_down() {
    let fake = FakeProcesses::start();
    let host = adapter(&fake);
    let port: &dyn Workloads = &host;
    let delay = Duration::from_millis(200);
    let spec = spec(["/usr/bin/refresh"])
        .restart(RestartRule::new(RestartMode::Always, delay).keep_down_on_exit([2]));
    port.start(&key(), &spec).expect("the start is accepted");
    observe_until(port, |o| o.state == WorkloadState::Running);

    fake.exit(0, 2);
    let down = observe(port);
    assert_eq!(down.state, WorkloadState::Exited, "{down:?}");
    assert_eq!(down.last_exit, Some(ProcessExit::Code(2)), "{down:?}");
    std::thread::sleep(delay + Duration::from_millis(100));
    assert_eq!(observe(port).state, WorkloadState::Exited);
    assert_eq!(fake.started().len(), 1);
    assert_eq!(
        port.processes(&key()),
        Ok(Vec::new()),
        "an ended record has none"
    );
}

/// Acceptance 1: `stop` sends the record's stop and answers `Stopped`; the record's processes are
/// gone from the answer. A stop of a workload that waits for a restart drops the restart.
#[test]
fn stop_sends_the_records_stop_and_answers_stopped_and_a_waiting_restart_is_dropped() {
    let fake = FakeProcesses::start();
    let host = adapter(&fake);
    let port: &dyn Workloads = &host;
    port.start(&key(), &spec(["/usr/bin/daemon"]))
        .expect("the start is accepted");
    observe_until(port, |o| o.state == WorkloadState::Running);
    let id = fake.records()[0].id.clone();

    let rule = StopRule::new(Duration::from_secs(5), KillScope::Group);
    let stopped = port.stop(&key(), &rule).expect("the stop is accepted");
    assert_eq!(stopped.state, WorkloadState::Stopped, "{stopped:?}");
    assert_eq!(stopped.stopped, Some(StopEnd::WithinGrace), "{stopped:?}");
    assert!(
        fake.requests()
            .iter()
            .any(|r| r.method == "POST" && r.target == format!("/v1/processes/{id}/stop")),
        "{:?}",
        fake.requests()
    );
    assert_eq!(fake.records()[0].ended_by.as_deref(), Some("stop"));
    assert_eq!(observe(port).state, WorkloadState::Stopped);
    assert_eq!(port.processes(&key()), Ok(Vec::new()));

    let other = WorkloadKey::new("assignment-1", "refresh");
    let delay = Duration::from_millis(200);
    let always = spec(["/usr/bin/refresh"]).restart(RestartRule::new(RestartMode::Always, delay));
    port.start(&other, &always).expect("the start is accepted");
    fake.exit(1, 1);
    let restarting = port.observe(&other).expect("known");
    assert_eq!(restarting.state, WorkloadState::Restarting);
    let stopped = port.stop(&other, &rule).expect("the stop is accepted");
    assert_eq!(stopped.state, WorkloadState::Stopped, "{stopped:?}");
    assert_eq!(stopped.stopped, Some(StopEnd::NotRunning), "{stopped:?}");
    std::thread::sleep(delay + Duration::from_millis(100));
    assert_eq!(
        port.observe(&other).expect("known").state,
        WorkloadState::Stopped
    );
    assert_eq!(fake.started().len(), 2, "the restart was dropped");
}

/// Acceptance 1: a lease is renewed before it runs out. With substrate's least TTL, 1 s, each
/// record is renewed at about half of it; over 1.6 s every renewal came within the TTL and no
/// record ended by `lease-expiry`. The case needs that product value: substrate refuses a TTL
/// under its least (`process.lease-invalid`, [`weft_platform::local::host_process::LEASE_BOUNDS`],
/// and so does the fake server), so no lower one can be given (`story:test-step-timer-waits`).
#[test]
fn a_lease_is_renewed_before_it_runs_out() {
    let fake = FakeProcesses::start();
    let ttl = Duration::from_secs(1);
    let host = HostWorkloads::new(config(&fake).lease(ttl));
    let port: &dyn Workloads = &host;
    port.start(&key(), &spec(["/usr/bin/daemon"]))
        .expect("the start is accepted");
    std::thread::sleep(Duration::from_millis(1600));

    let records = fake.records();
    assert_eq!(records.len(), 1, "{records:?}");
    let record = &records[0];
    assert_eq!(starts(&fake)[0]["input"]["lease"]["ttl_ms"], 1000);
    assert!(record.renewals.len() >= 2, "{record:?}");
    assert!(
        record.renewals.iter().all(|gap| *gap < ttl),
        "a renewal came after the TTL: {record:?}"
    );
    assert_eq!(record.state, "running", "{record:?}");
    assert_eq!(observe(port).state, WorkloadState::Running);
}

/// Acceptance 1: a refused renewal is reported as an end: the daemon ended the record (here by
/// `lease-expiry`), the workload is observed `Exited` with the end the record states, and the
/// record is renewed no more. It waits on substrate's least TTL, 1 s, the lowest substrate and
/// the fake server take ([`weft_platform::local::host_process::LEASE_BOUNDS`]): the case needs
/// that product value (`story:test-step-timer-waits`).
#[test]
fn a_refused_renewal_is_reported_as_an_end() {
    let fake = FakeProcesses::start();
    fake.refuse_renewals();
    let host = HostWorkloads::new(config(&fake).lease(Duration::from_secs(1)));
    let port: &dyn Workloads = &host;
    port.start(&key(), &spec(["/usr/bin/daemon"]))
        .expect("the start is accepted");
    let start = Instant::now();
    while fake.records()[0].refused_renewals == 0 {
        assert!(start.elapsed() < Duration::from_secs(3), "no renewal came");
        std::thread::sleep(Duration::from_millis(20));
    }
    let ended = observe(port);
    assert_eq!(ended.state, WorkloadState::Exited, "{ended:?}");
    assert_eq!(ended.last_exit, Some(ProcessExit::Signal), "{ended:?}");
    std::thread::sleep(Duration::from_millis(700));
    assert_eq!(
        fake.records()[0].refused_renewals,
        1,
        "a refused record is renewed again"
    );
    assert_eq!(port.processes(&key()), Ok(Vec::new()));
}

/// Acceptance 1: each field substrate's host processes cannot keep is refused `NotServed` by its
/// name before anything runs, and the fake server records no start: a host user other than the
/// daemon's, a privileged prestart step, a kill of the main process only (`Main`: substrate's
/// stop ends the whole cgroup), an isolation other than `None` (or none named), and an image
/// (`story:node-workloads-by-isolation`: a host process runs none). A grace over
/// substrate's 10 s and the kill `Mixed` are served (`story:host-stop-grace`): the adapter keeps
/// the grace itself.
#[test]
fn each_field_substrate_cannot_keep_is_refused_by_name_and_nothing_starts() {
    let fake = FakeProcesses::start();
    let host = adapter(&fake);
    let base = spec(["/usr/local/bin/slot", "serve"]);
    let mut unnamed = base.clone();
    unnamed.isolation = None;
    let cases = [
        (base.clone().run_as("someone-else"), "run_as"),
        (
            base.clone()
                .prestart(PrestartStep::new(["/bin/sh", "provision.sh"]).privileged(true)),
            "prestart.privileged",
        ),
        (
            base.clone()
                .stop(StopRule::new(Duration::from_secs(5), KillScope::Main)),
            "stop.kill",
        ),
        (
            base.clone().stop(StopRule::new(
                Duration::from_secs(2 * 60 * 60),
                KillScope::Main,
            )),
            "stop.kill",
        ),
        (
            base.clone().isolation(IsolationLevel::Container),
            "isolation",
        ),
        (unnamed, "isolation"),
        // story:node-workloads-by-isolation: a host process runs no image.
        (
            base.clone()
                .image("sha256:4f1d6a3b0c2e5f7a9b8c1d0e3f2a4b6c8d7e9f0a1b3c5d4e6f8a7b9c0d2e1f3a"),
            "image",
        ),
    ];
    for (spec, field) in cases {
        assert_eq!(
            host.start(&key(), &spec),
            Err(WorkloadError::Shared(Refusal::NotServed {
                operation: field.to_owned()
            })),
            "{spec:?}"
        );
    }
    assert!(fake.requests().is_empty(), "{:?}", fake.requests());
    assert_eq!(
        host.observe(&key()),
        Err(WorkloadError::UnknownWorkload(key()))
    );

    assert!(matches!(
        host.stop(
            &key(),
            &StopRule::new(Duration::from_secs(5), KillScope::Main)
        ),
        Err(WorkloadError::Shared(Refusal::NotServed { operation })) if operation == "stop.kill"
    ));

    let own = base.clone();
    host.start(&key(), &own)
        .expect("the daemon's own user, a grace of 5 s and Group are served");
    let served = [
        (
            "drain",
            StopRule::new(Duration::from_secs(2 * 60 * 60), KillScope::Mixed),
        ),
        (
            "long",
            StopRule::new(Duration::from_secs(2 * 60 * 60), KillScope::Group),
        ),
        (
            "short",
            StopRule::new(Duration::from_secs(5), KillScope::Mixed),
        ),
    ];
    for (name, rule) in served {
        host.start(
            &WorkloadKey::new("assignment-1", name),
            &base.clone().stop(rule),
        )
        .unwrap_or_else(|error| panic!("{rule:?} is served: {error}"));
    }
    assert_eq!(fake.started().len(), 4);
}

/// A second start of a live key answers its observation and makes no second record.
#[test]
fn a_second_start_of_a_live_key_answers_its_observation() {
    let fake = FakeProcesses::start();
    let host = adapter(&fake);
    let port: &dyn Workloads = &host;
    let spec = spec(["/usr/bin/daemon"]);
    port.start(&key(), &spec).expect("the start is accepted");
    let running = observe_until(port, |o| o.state == WorkloadState::Running);
    assert_eq!(port.start(&key(), &spec), Ok(running));
    assert_eq!(fake.started().len(), 1);
}

/// A prestart step that exits non-zero fails the start: the later steps and the command never
/// run, the workload is `Failed` with the step and its exit.
#[test]
fn a_prestart_step_that_exits_non_zero_fails_the_start() {
    let fake = FakeProcesses::start();
    fake.ends_at_once("/usr/bin/prepare", 4);
    let host = adapter(&fake);
    let port: &dyn Workloads = &host;
    let spec = spec(["/usr/bin/daemon"])
        .prestart(PrestartStep::new(["/usr/bin/prepare"]))
        .prestart(PrestartStep::new(["/usr/bin/never"]));
    let answer = port.start(&key(), &spec).expect("the start is accepted");
    let failed = if answer.state == WorkloadState::Failed {
        answer
    } else {
        observe_until(port, |o| o.state == WorkloadState::Failed)
    };
    assert_eq!(
        failed.failure,
        Some(StartFailure::Prestart {
            step: 0,
            exit: ProcessExit::Code(4)
        }),
        "{failed:?}"
    );
    assert_eq!(fake.started(), vec![vec!["/usr/bin/prepare".to_owned()]]);
}

/// `restart` stops the running record, and the prestart steps and the command run again as new
/// records under the same key.
#[test]
fn a_restart_stops_the_record_and_starts_new_ones() {
    let fake = FakeProcesses::start();
    fake.ends_at_once("/usr/bin/prepare", 0);
    let host = adapter(&fake);
    let port: &dyn Workloads = &host;
    let spec = spec(["/usr/bin/daemon"]).prestart(PrestartStep::new(["/usr/bin/prepare"]));
    port.start(&key(), &spec).expect("the start is accepted");
    observe_until(port, |o| o.state == WorkloadState::Running);
    let restarting = port.restart(&key()).expect("the restart is accepted");
    assert_eq!(restarting.state, WorkloadState::Restarting);
    let running = observe_until(port, |o| o.state == WorkloadState::Running);
    assert_eq!(running.restarts, 1);
    let records = fake.records();
    assert_eq!(records.len(), 4, "{records:?}");
    assert_eq!(records[1].ended_by.as_deref(), Some("stop"), "{records:?}");
    assert_eq!(records[2].argv(), vec!["/usr/bin/prepare".to_owned()]);
    assert_eq!(records[3].argv(), vec!["/usr/bin/daemon".to_owned()]);
}

/// A refusal of the daemon reaches the port by its code: a daemon whose delegated cgroup is not
/// usable answers every start `process.host-unserved` (the bundle's vector), which is
/// `NotServed` with the operation `process.host`; `connect` refuses so before any start, from
/// the machine facts.
#[test]
fn a_daemon_that_serves_no_host_process_is_refused_not_served() {
    let fake = FakeProcesses::start();
    fake.unserved();
    let not_served = WorkloadError::Shared(Refusal::NotServed {
        operation: "process.host".to_owned(),
    });
    assert_eq!(
        HostWorkloads::connect(config(&fake)).map(|_| ()),
        Err(not_served.clone())
    );
    let host = adapter(&fake);
    assert_eq!(
        host.start(&key(), &spec(["/usr/bin/daemon"])),
        Err(not_served)
    );
    assert_eq!(
        host.observe(&key()),
        Err(WorkloadError::UnknownWorkload(key()))
    );
}

/// The client behind the port: the routes of a record, each answered from the bundle's vectors.
#[test]
fn the_client_lists_reads_and_tails_a_record() {
    let fake = FakeProcesses::start();
    let host = adapter(&fake);
    host.start(&key(), &spec(["/usr/bin/daemon"]))
        .expect("the start is accepted");
    let client = HostProcessClient::new(fake.socket());
    let listed = client.list(Some(SESSION)).expect("the list answers");
    assert_eq!(listed.len(), 1, "{listed:?}");
    let id = listed[0].id.clone();
    assert_eq!(
        client.get(&id).expect("the record answers").state,
        host_process::RecordState::Running
    );
    let logs = client.logs(&id).expect("the logs answer");
    assert_eq!(logs.lines[0].text, "VITE ready on port 5173", "{logs:?}");
    assert!(
        fake.requests()
            .iter()
            .any(|r| r.target == format!("/v1/processes?owner_session={SESSION}")),
        "{:?}",
        fake.requests()
    );
    assert!(matches!(
        client.get("../machine"),
        Err(host_process::HostProcessError::Invalid { .. })
    ));
}

/// Every refusal code of the bundle's host-process operations (the `x-b10x-refusals` of the
/// eight `schemas/inputs/process-*.json` of `substrate-wire/0.30.0`) is mapped to a weft refusal
/// by its own name, not by its class.
#[test]
fn every_process_refusal_of_the_bundle_is_mapped_by_its_code() {
    const BUNDLE: [&str; 23] = [
        "event.cursor-invalid",
        "event.retention-gap",
        "event.source-mismatch",
        "lease.expired",
        "operation.result-limit",
        "process.argv-invalid",
        "process.cwd-invalid",
        "process.env-invalid",
        "process.events-readers-exceeded",
        "process.expires-at-invalid",
        "process.host-posture-refused",
        "process.host-subject-mismatch",
        "process.host-unserved",
        "process.keep-reason-required",
        "process.lease-invalid",
        "process.limit-exceeded",
        "process.name-conflict",
        "process.not-found",
        "process.owner-invalid",
        "process.profile-required",
        "process.profile-unknown",
        "process.reason-required",
        "process.timeout-invalid",
    ];
    let unnamed: Vec<_> = BUNDLE
        .iter()
        .filter(|code| host_process::named_refusal(code, "m").is_none())
        .collect();
    assert!(unnamed.is_empty(), "mapped by class only: {unnamed:?}");
    assert_eq!(
        host_process::named_refusal("process.host-unserved", "m"),
        Some(Refusal::NotServed {
            operation: "process.host".to_owned()
        })
    );
    assert!(matches!(
        host_process::named_refusal("process.cwd-invalid", "m"),
        Some(Refusal::Invalid { field, .. }) if field == "working_dir"
    ));
    assert!(matches!(
        host_process::named_refusal("process.limit-exceeded", "m"),
        Some(Refusal::Unavailable { .. })
    ));
}

/// `story:slot-node-single-rules`, acceptance 4: a spec with a CPU and a memory ceiling and the
/// priority `Background` starts, and right after the start the adapter writes `cpu.max` (500
/// millis: a quota of 50 000 of each 100 000 µs), `memory.max` (256 MiB in bytes) and `cpu.weight`
/// (20) into the record's cgroup, `<delegated root>/substrate-hp_<id>`.
#[test]
fn limits_and_priority_are_written_into_the_records_cgroup_after_the_start() {
    let fake = FakeProcesses::start();
    let host = adapter(&fake);
    let port: &dyn Workloads = &host;
    let spec = spec(["/usr/bin/daemon"])
        .limits(ProcessLimits {
            cpu_millis: Some(500),
            memory_mib: Some(256),
            open_files: None,
        })
        .priority(CpuPriority::Background);

    port.start(&key(), &spec).expect("the start is accepted");

    let records = fake.records();
    assert_eq!(records.len(), 1, "{records:?}");
    let cgroup = fake
        .cgroup_root()
        .join(format!("substrate-hp_{}", records[0].id));
    let read = |file: &str| {
        std::fs::read_to_string(cgroup.join(file))
            .unwrap_or_else(|error| panic!("{file} of {}: {error}", cgroup.display()))
    };
    assert_eq!(read("cpu.max").trim(), "50000 100000");
    assert_eq!(read("memory.max").trim(), "268435456");
    assert_eq!(read("cpu.weight").trim(), "20");
}

/// Acceptance 4: the weights of the three priorities are 20, 100 and 200, and a spec without
/// limits and priority writes none of the three files.
#[test]
fn each_priority_has_its_weight_and_no_limit_writes_no_file() {
    for (priority, weight) in [
        (CpuPriority::Background, "20"),
        (CpuPriority::Normal, "100"),
        (CpuPriority::Interactive, "200"),
    ] {
        let fake = FakeProcesses::start();
        let host = adapter(&fake);
        host.start(&key(), &spec(["/usr/bin/daemon"]).priority(priority))
            .expect("the start is accepted");
        let cgroup = fake
            .cgroup_root()
            .join(format!("substrate-hp_{}", fake.records()[0].id));
        let written = std::fs::read_to_string(cgroup.join("cpu.weight")).unwrap_or_default();
        assert_eq!(written.trim(), weight, "{priority:?}");
        assert!(!cgroup.join("cpu.max").exists(), "{priority:?}");
        assert!(!cgroup.join("memory.max").exists(), "{priority:?}");
    }
    let fake = FakeProcesses::start();
    let host = adapter(&fake);
    host.start(&key(), &spec(["/usr/bin/daemon"]))
        .expect("the start is accepted");
    let cgroup = fake
        .cgroup_root()
        .join(format!("substrate-hp_{}", fake.records()[0].id));
    for file in ["cpu.max", "memory.max", "cpu.weight"] {
        assert!(
            !cgroup.join(file).exists(),
            "{file} written without a limit"
        );
    }
}

/// Acceptance 4: `open_files` must be set before the program runs, and substrate's start takes
/// no open-file limit yet, so a spec that names one is refused `NotServed` with the field
/// `limits.open_files` and nothing is started.
#[test]
fn an_open_file_limit_is_refused_by_name_and_nothing_starts() {
    let fake = FakeProcesses::start();
    let host = adapter(&fake);
    let refused = host.start(
        &key(),
        &spec(["/usr/bin/daemon"]).limits(ProcessLimits {
            cpu_millis: Some(500),
            memory_mib: None,
            open_files: Some(4096),
        }),
    );
    assert_eq!(
        refused,
        Err(WorkloadError::Shared(Refusal::NotServed {
            operation: "limits.open_files".to_owned()
        }))
    );
    assert_eq!(fake.started(), Vec::<Vec<String>>::new());
}

/// `story:slot-node-single-rules`, outcome 4: a signal reaches the leader of the record's cgroup
/// (the first of `processes`, a `sleep` child of this test, of the same uid), which ends by it;
/// the workload is not restarted.
#[test]
fn a_signal_reaches_the_leader_of_the_records_cgroup() {
    use std::os::unix::process::ExitStatusExt;

    let fake = FakeProcesses::start();
    let mut child = Command::new("sleep")
        .arg("30")
        .spawn()
        .expect("sleep starts");
    fake.pids(&[child.id()]);
    let host = adapter(&fake);
    let port: &dyn Workloads = &host;
    port.start(&key(), &spec(["/usr/bin/daemon"]))
        .expect("the start is accepted");

    let signalled = port.signal(&key(), "HUP").expect("the signal is sent");
    let status = child.wait().expect("the sleep ends");

    assert_eq!(status.signal(), Some(1), "{status:?}");
    assert_eq!(signalled.restarts, 0, "{signalled:?}");
    assert_eq!(fake.started().len(), 1);
    assert!(matches!(
        port.signal(&key(), "NOSUCH"),
        Err(WorkloadError::Shared(Refusal::Invalid { field, .. })) if field == "signal"
    ));
    assert!(matches!(
        port.signal(&WorkloadKey::new("other", "main"), "HUP"),
        Err(WorkloadError::UnknownWorkload(_))
    ));
}

/// A shell child of this test that runs `trap` and then waits, its readiness read from its
/// standard output: a stop signal sent before the trap is set would end it at once. It ends on
/// its own after about 8 s, so a case that fails before it ends it leaves no process behind.
fn trapped(trap: &str) -> std::process::Child {
    use std::io::BufRead;

    let script =
        format!("{trap}; echo ready; n=0; while [ $n -lt 160 ]; do sleep 0.05; n=$((n + 1)); done");
    let mut child = Command::new("/bin/sh")
        .args(["-c", &script])
        .stdout(std::process::Stdio::piped())
        .spawn()
        .expect("sh starts");
    let mut line = String::new();
    std::io::BufReader::new(child.stdout.take().expect("its output is piped"))
        .read_line(&mut line)
        .expect("sh says it is ready");
    assert_eq!(line.trim(), "ready");
    child
}

fn stop_requests(fake: &FakeProcesses) -> Vec<String> {
    fake.requests()
        .into_iter()
        .filter(|r| r.method == "POST" && r.target.ends_with("/stop"))
        .map(|r| r.target)
        .collect()
}

/// `story:host-stop-grace`, acceptance 1, first case: with a grace and `kill: mixed`, a leader
/// that exits some time after `SIGTERM` ends within the grace and no substrate stop is sent; only
/// the leader got the signal: a `sleep` beside it in the cgroup still runs. The story states
/// `grace: 2s` and an exit 1 s after the signal; the adapter keeps a grace of any duration, so the
/// case halves both and more (1 s, 300 ms) and waits less (`story:test-step-timer-waits`).
#[test]
fn a_leader_that_exits_on_sigterm_within_the_grace_ends_without_a_substrate_stop() {
    let fake = FakeProcesses::start();
    let leader = trapped("trap 'sleep 0.3; exit 0' TERM");
    let mut beside = Command::new("sleep")
        .arg("8")
        .spawn()
        .expect("sleep starts");
    fake.pids(&[leader.id(), beside.id()]);
    let host = adapter(&fake);
    let port: &dyn Workloads = &host;
    let rule = StopRule::new(Duration::from_secs(1), KillScope::Mixed);
    port.start(&key(), &spec(["/usr/local/bin/slot", "serve"]).stop(rule))
        .expect("a grace of 1 s and kill Mixed are served");
    let ended = fake.ends_with(0, leader);

    let start = Instant::now();
    let stopped = port.stop(&key(), &rule).expect("the stop is accepted");
    let took = start.elapsed();
    let still = beside.try_wait().expect("the sleep is read");
    let _ = beside.kill();
    let _ = beside.wait();

    assert_eq!(stopped.state, WorkloadState::Stopped, "{stopped:?}");
    assert_eq!(stopped.stopped, Some(StopEnd::WithinGrace), "{stopped:?}");
    assert!(
        took >= Duration::from_millis(250) && took < rule.grace,
        "the stop took {took:?}"
    );
    assert_eq!(
        ended.join().expect("the leader's waiter").code(),
        Some(0),
        "the leader ran its trap"
    );
    assert_eq!(stop_requests(&fake), Vec::<String>::new());
    assert_eq!(fake.records()[0].ended_by.as_deref(), Some("exit"));
    assert_eq!(still, None, "the process beside the leader got a signal");
}

/// Acceptance 1, second case: a leader that ignores `SIGTERM` is stopped through substrate's stop
/// once the grace ran out, and the stop answers the kill of the rule's scope; only the leader got
/// the signal. The story states `grace: 2s`; the adapter keeps a grace of any duration, so the
/// case waits 600 ms (`story:test-step-timer-waits`).
#[test]
fn a_leader_that_ignores_sigterm_is_stopped_through_substrate_after_the_grace() {
    let fake = FakeProcesses::start();
    let mut leader = trapped("trap '' TERM");
    let mut beside = Command::new("sleep")
        .arg("8")
        .spawn()
        .expect("sleep starts");
    fake.pids(&[leader.id(), beside.id()]);
    let host = adapter(&fake);
    let port: &dyn Workloads = &host;
    let rule = StopRule::new(Duration::from_millis(600), KillScope::Mixed);
    port.start(&key(), &spec(["/usr/local/bin/slot", "serve"]).stop(rule))
        .expect("a grace of 600 ms and kill Mixed are served");
    let id = fake.records()[0].id.clone();

    let start = Instant::now();
    let stopped = port.stop(&key(), &rule).expect("the stop is accepted");
    let took = start.elapsed();
    let leader_ran = leader.try_wait().expect("the leader is read");
    let beside_ran = beside.try_wait().expect("the sleep is read");
    for child in [&mut leader, &mut beside] {
        let _ = child.kill();
        let _ = child.wait();
    }

    assert_eq!(stopped.state, WorkloadState::Stopped, "{stopped:?}");
    assert_eq!(
        stopped.stopped,
        Some(StopEnd::Killed(KillScope::Mixed)),
        "{stopped:?}"
    );
    assert!(
        took >= rule.grace && took < rule.grace + Duration::from_secs(2),
        "the stop took {took:?}"
    );
    assert_eq!(
        stop_requests(&fake),
        vec![format!("/v1/processes/{id}/stop")]
    );
    assert_eq!(fake.records()[0].ended_by.as_deref(), Some("stop"));
    assert_eq!(leader_ran, None, "the leader ignores SIGTERM");
    assert_eq!(
        beside_ran, None,
        "the process beside the leader got a signal"
    );
}

/// With `kill: group` the stop signal reaches every process of the cgroup: two `sleep`s both end
/// by `SIGTERM`, the record ends within the grace and no substrate stop is sent.
#[test]
fn with_kill_group_every_process_of_the_cgroup_gets_the_stop_signal() {
    use std::os::unix::process::ExitStatusExt;

    let fake = FakeProcesses::start();
    let leader = Command::new("sleep")
        .arg("8")
        .spawn()
        .expect("sleep starts");
    let mut beside = Command::new("sleep")
        .arg("8")
        .spawn()
        .expect("sleep starts");
    fake.pids(&[leader.id(), beside.id()]);
    let host = adapter(&fake);
    let port: &dyn Workloads = &host;
    let rule = StopRule::new(Duration::from_secs(2), KillScope::Group);
    port.start(&key(), &spec(["/usr/local/bin/slot", "serve"]).stop(rule))
        .expect("the start is accepted");
    let ended = fake.ends_with(0, leader);

    let stopped = port.stop(&key(), &rule).expect("the stop is accepted");
    let beside_status = beside.wait().expect("the sleep ends");

    assert_eq!(stopped.stopped, Some(StopEnd::WithinGrace), "{stopped:?}");
    assert_eq!(
        ended.join().expect("the leader's waiter").signal(),
        Some(15)
    );
    assert_eq!(beside_status.signal(), Some(15), "{beside_status:?}");
    assert_eq!(stop_requests(&fake), Vec::<String>::new());
}

/// Acceptance 2, the slow lane only (`tools/slow.d/40-host-processes.sh`, never `task check`):
/// against a real `substrate-daemon` that serves host processes, started by the lane in a
/// delegated cgroup, whose socket and cgroup root the lane passes in `WEFT_HOST_PROCESS_SOCKET`
/// and `WEFT_HOST_PROCESS_CGROUP_ROOT`.
mod slow_lane {
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    use weft_platform::local::host_process::{
        EndedBy, HostProcessClient, ProcessRecord, RecordExit, RecordState,
    };
    use weft_platform::local::workloads::{HostWorkloads, HostWorkloadsConfig};
    use weft_platform::node::{
        IsolationLevel, KillScope, StopEnd, StopRule, WorkloadKey, WorkloadSpec, WorkloadState,
        Workloads,
    };

    fn variable(name: &str) -> PathBuf {
        PathBuf::from(std::env::var_os(name).unwrap_or_else(|| {
            panic!(
                "{name} is unset: run tools/slow.d/40-host-processes.sh, which starts the daemon"
            )
        }))
    }

    /// The program `name` on `PATH`: the daemon executes `argv[0]` directly, without a search.
    fn program(name: &str) -> String {
        std::env::var_os("PATH")
            .iter()
            .flat_map(std::env::split_paths)
            .map(|dir| dir.join(name))
            .find(|path| path.is_file())
            .and_then(|path| path.to_str().map(str::to_owned))
            .unwrap_or_else(|| panic!("no {name} on PATH"))
    }

    /// The adapter on the lane's daemon, its records under the owner session `session`, and the
    /// daemon's user.
    fn connect(session: &str) -> (HostWorkloads, String) {
        let socket = variable("WEFT_HOST_PROCESS_SOCKET");
        let root = variable("WEFT_HOST_PROCESS_CGROUP_ROOT");
        let user = HostWorkloadsConfig::daemon_user(&socket).expect("the daemon's user is known");
        let config = HostWorkloadsConfig::new(&socket, &root, user.clone(), session)
            .lease(Duration::from_secs(5))
            .poll(Duration::from_millis(50));
        let host = HostWorkloads::connect(config).expect("the daemon serves host processes");
        (host, user)
    }

    /// Observes `key` until it runs, at most 10 s.
    fn running(port: &dyn Workloads, key: &WorkloadKey) {
        let start = Instant::now();
        let mut observation = port.observe(key).expect("known");
        while observation.state != WorkloadState::Running {
            assert!(start.elapsed() < Duration::from_secs(10), "{observation:?}");
            std::thread::sleep(Duration::from_millis(50));
            observation = port.observe(key).expect("known");
        }
    }

    /// The daemon's record of the first start of `key` under `session`.
    fn record_of(session: &str, key: &WorkloadKey) -> ProcessRecord {
        let client = HostProcessClient::new(variable("WEFT_HOST_PROCESS_SOCKET"));
        let records = client.list(Some(session)).expect("the records are listed");
        let name = format!("{key}#1");
        records
            .iter()
            .find(|record| {
                record
                    .owner
                    .as_ref()
                    .is_some_and(|owner| owner.name == name)
            })
            .cloned()
            .unwrap_or_else(|| panic!("no record {name} of {session}: {records:?}"))
    }

    /// A `sleep` starts as a host process, is observed `Running` with its pid in `processes`,
    /// and ends `Stopped` after `stop`, its cgroup's processes gone.
    #[test]
    #[ignore = "slow lane: tools/slow.d/40-host-processes.sh starts the substrate-daemon"]
    fn a_sleep_runs_on_a_real_daemon_and_ends_stopped() {
        let (host, user) = connect("weft-slow-lane");
        let port: &dyn Workloads = &host;
        let key = WorkloadKey::new("slow-lane", "sleep");
        let spec = WorkloadSpec::new([program("sleep"), "30".to_owned()])
            .isolation(IsolationLevel::None)
            .run_as(user)
            .stop(StopRule::new(Duration::from_secs(5), KillScope::Group));

        port.start(&key, &spec).expect("the start is accepted");
        running(port, &key);
        let processes = port.processes(&key).expect("the processes are named");
        let leader = *processes.first().expect("the cgroup has a member");
        let command = std::fs::read_to_string(format!("/proc/{leader}/comm")).unwrap_or_default();
        assert_eq!(command.trim(), "sleep", "{processes:?}");

        let rule = StopRule::new(Duration::from_secs(5), KillScope::Group);
        let stopped = port.stop(&key, &rule).expect("the stop is accepted");
        assert_eq!(stopped.state, WorkloadState::Stopped, "{stopped:?}");
        assert_eq!(stopped.stopped, Some(StopEnd::WithinGrace), "{stopped:?}");
        assert_eq!(port.processes(&key), Ok(Vec::new()));
        assert!(
            !std::path::Path::new(&format!("/proc/{leader}")).exists()
                || std::fs::read_to_string(format!("/proc/{leader}/comm"))
                    .is_ok_and(|comm| comm.trim() != "sleep"),
            "the sleep {leader} still runs"
        );
    }

    /// `story:host-stop-grace`, acceptance 2: a `sleep` with slot-daemon's stop rule, a grace of
    /// 2 h (over substrate's 10 s) and kill `Mixed`, starts, and its stop ends it by the adapter's
    /// own `SIGTERM` to the leader, within the grace: the daemon's record ended without its stop.
    #[test]
    #[ignore = "slow lane: tools/slow.d/40-host-processes.sh starts the substrate-daemon"]
    fn a_sleep_with_a_grace_over_ten_seconds_is_stopped_by_the_adapters_signal() {
        let session = "weft-slow-lane-grace";
        let (host, user) = connect(session);
        let port: &dyn Workloads = &host;
        let key = WorkloadKey::new("slow-lane", "drain");
        let rule = StopRule::new(Duration::from_secs(2 * 60 * 60), KillScope::Mixed);
        let spec = WorkloadSpec::new([program("sleep"), "30".to_owned()])
            .isolation(IsolationLevel::None)
            .run_as(user)
            .stop(rule);

        port.start(&key, &spec)
            .expect("a grace of 2 h and kill Mixed are served");
        running(port, &key);
        let leader = *port
            .processes(&key)
            .expect("the processes are named")
            .first()
            .expect("the cgroup has a member");

        let start = Instant::now();
        let stopped = port.stop(&key, &rule).expect("the stop is accepted");
        let took = start.elapsed();
        assert_eq!(stopped.state, WorkloadState::Stopped, "{stopped:?}");
        assert_eq!(stopped.stopped, Some(StopEnd::WithinGrace), "{stopped:?}");
        assert!(took < Duration::from_secs(5), "the stop took {took:?}");
        assert_eq!(port.processes(&key), Ok(Vec::new()));
        let record = record_of(session, &key);
        assert_eq!(record.state, RecordState::Ended, "{record:?}");
        assert_ne!(record.ended_by, Some(EndedBy::Stop), "{record:?}");
        assert!(
            !std::path::Path::new(&format!("/proc/{leader}")).exists()
                || std::fs::read_to_string(format!("/proc/{leader}/comm"))
                    .is_ok_and(|comm| comm.trim() != "sleep"),
            "the sleep {leader} still runs"
        );
    }

    /// Acceptance 2: a grace over substrate's 10 s is kept, not cut to substrate's: a shell that
    /// ends 11 s after `SIGTERM` (its trap runs `sleep 11`) ends with code 0 under a grace of 15 s
    /// and kill `Mixed`, past the 10 s at which substrate's own stop would have killed it.
    #[test]
    #[ignore = "slow lane: tools/slow.d/40-host-processes.sh starts the substrate-daemon"]
    fn a_process_that_ends_eleven_seconds_after_sigterm_ends_within_a_grace_of_fifteen() {
        let session = "weft-slow-lane-eleven";
        let (host, user) = connect(session);
        let port: &dyn Workloads = &host;
        let key = WorkloadKey::new("slow-lane", "eleven");
        let rule = StopRule::new(Duration::from_secs(15), KillScope::Mixed);
        let sleep = program("sleep");
        let script = format!(
            "trap '{sleep} 11; exit 0' TERM; echo ready; n=0; \
             while [ $n -lt 600 ]; do {sleep} 0.1; n=$((n + 1)); done"
        );
        let spec = WorkloadSpec::new([program("sh"), "-c".to_owned(), script])
            .isolation(IsolationLevel::None)
            .run_as(user)
            .stop(rule);

        port.start(&key, &spec).expect("the start is accepted");
        running(port, &key);
        let id = record_of(session, &key).id;
        let client = HostProcessClient::new(variable("WEFT_HOST_PROCESS_SOCKET"));
        let start = Instant::now();
        while !client
            .logs(&id)
            .expect("the log answers")
            .lines
            .iter()
            .any(|line| line.text.trim() == "ready")
        {
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "the shell set no trap"
            );
            std::thread::sleep(Duration::from_millis(50));
        }

        let start = Instant::now();
        let stopped = port.stop(&key, &rule).expect("the stop is accepted");
        let took = start.elapsed();
        assert_eq!(stopped.stopped, Some(StopEnd::WithinGrace), "{stopped:?}");
        assert!(
            took >= Duration::from_secs(10) && took < Duration::from_secs(15),
            "the stop took {took:?}"
        );
        let record = record_of(session, &key);
        assert_eq!(record.state, RecordState::Ended, "{record:?}");
        assert_ne!(record.ended_by, Some(EndedBy::Stop), "{record:?}");
        assert_eq!(record.exit, Some(RecordExit::Code(0)), "{record:?}");
    }
}
