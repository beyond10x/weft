//! Ports, links, egress, border and unix or FIFO sockets of an architecture on its node
//! (`story:slot-node-network`).
//!
//! Apply (acceptance 1): slot's architecture (`network/slot.architecture.yaml`, a copy of
//! `docs/design/cloudspec/slot.architecture.yaml` of slot at `0876e9f3`, written in
//! `cloudspec-architecture/2` form: each part one `kind` and no `block`, the actor
//! `agent-session` of kind `remote_agent`; `story:cloudspec-goldens-kind-only`) is applied: each
//! link is admitted on the port that carries it and recorded with it, the border's part is put on
//! the border, and an egress to `<host>:<port>` is declared as an `egress` claim of its part. A
//! link to a port no part serves, a socket-activated port and an egress naming no link are each
//! refused by name, and nothing is written.
//!
//! Node (acceptance 3): a process part with a TCP, a unix and a FIFO port runs through the stub
//! `workloads` port as the test's own process, which holds a listener on `127.0.0.1` at a free
//! port, a unix listener and an open FIFO in a directory of this test run; the node agent reads
//! them from `/proc` and the control host records the three ports observed on the instance. No
//! substrate daemon, no network beyond loopback.

use std::collections::BTreeMap;
use std::net::TcpListener;
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{json, Value};
use weft_impl::behaviour::{ClaimStorage, ComponentStorage, InstanceStorage, WorkloadStorage};
use weft_impl::context::mint;
use weft_impl::{Ports, Row};
use weft_platform::local::stub::StubWorkloads;
use weft_testkit::cloudspec;
use weft_testkit::steps::OPERATOR;
use weft_types::claims::ClaimHolder;
use weft_types::primitives::Uuid;
use weft_types::shared::{InstanceId, NodeId};
use weft_types::workloads::obligations::{
    RecordInstanceRunningBehavior, RecordPortObservationsBehavior,
};
use weft_types::workloads::{
    InstanceHealth, InstanceState, PortObservation, PortObservationOutcome, RecordInstanceRunning,
    RecordInstanceRunningOutcome, RecordPortObservations, RecordPortObservationsOutcome,
    RestartMode, ServedPort,
};

use crate::host_paths::{
    follow, follow_with, lines, operator, text_of, wait_until, workload_of, World,
};
use crate::node_records::instance_row;
use crate::single_rules::Checks;

/// slot's architecture as cloudspec reads it.
const SLOT: &str = include_str!("network/slot.architecture.yaml");

/// slot's architecture with its scope `workstation` placed on the node `host`.
fn slot_architecture(host: &str) -> Value {
    let mut architecture: Value = serde_norway::from_str(SLOT).expect("the architecture reads");
    architecture["parts"]["workstation"]["placement"]["host"] = json!(host);
    architecture
}

/// The resource class `egress` an egress claim is of: a network allowance, counted, held
/// exclusively by its component.
fn define_egress_class(w: &World) {
    operator(
        &w.client,
        "weft.inventory.DefineResourceClass",
        json!({
            "class_name": "egress",
            "category": "Network",
            "unit": "Count",
            "divisible": false,
            "sharing": ["Exclusive"],
            "scope": "Cluster",
            "lifetime": "Independent",
        }),
        "defined",
    );
}

/// A world with the `egress` class and a workstation node whose session reports a deployer: the
/// world and the node.
fn world() -> (World, String) {
    let w = World::new();
    define_egress_class(&w);
    let deployer = json!({"user": "u", "home": "/var/lib/deploy", "runtime_dir": "/run/user/1000"});
    let workstation = w.node(&w.hosts, &deployer);
    (w, workstation)
}

/// `architecture` submitted, planned, made `Ready` and applied.
fn apply(w: &World, architecture: &Value) -> weft_client::Answer {
    w.process
        .apply(&w.client, &cloudspec::submission_of(architecture, &[]))
}

/// The state file of `w`'s control host, after it stopped.
fn stopped(mut w: World) -> Ports {
    w.host.stop();
    Ports::open(&w.host.state_path()).expect("the state file opens")
}

/// Asserts that `answer` is the `422` `refusal` and that the apply wrote no workload, link or
/// claim.
fn assert_refused_and_nothing_written(w: World, answer: &weft_client::Answer, refusal: &Value) {
    assert_eq!((answer.status, &answer.body), (422, refusal));
    let ports = stopped(w);
    assert_eq!(WorkloadStorage::list(&ports), Vec::new(), "a workload");
    assert_eq!(weft_impl::links::list(&ports), Vec::new(), "a link");
    assert_eq!(ClaimStorage::list(&ports), Vec::new(), "a claim");
}

/// Acceptance 1. slot's architecture is applied: six links, each recorded with the port that
/// carries it (the unix port `jobs` of `slot-daemon` for the agent session's jobs, 7411 for the
/// operator's view, 22 for the jobs to the build node and for both data links, 4226 for the
/// compile cache), `slot-daemon` alone on the border, and `node-daemon`'s egress `crates.io:443`
/// declared as its `egress` claim.
#[test]
fn slots_architecture_is_applied_with_carried_links_its_border_and_an_egress_claim() {
    let (w, workstation) = world();
    let answer = apply(&w, &slot_architecture(&w.name_of(&workstation)));
    assert_eq!(answer.status, 202, "{}", answer.body);
    let node_daemon = workload_of(&answer.body, "node-daemon");

    let ports = stopped(w);
    let components: BTreeMap<String, (String, bool)> = ComponentStorage::list(&ports)
        .into_iter()
        .map(|row| {
            (
                row.data.component_id.0 .0,
                (row.data.name.0, row.data.on_border),
            )
        })
        .collect();
    let name = |id: &str| components[id].0.clone();
    /// caller, target, data, port, named port.
    type Recorded = (String, String, String, Option<i64>, Option<String>);
    let mut links: Vec<Recorded> = weft_impl::links::carried(&ports)
        .into_iter()
        .map(|(row, to_port)| {
            (
                name(&row.data.caller_component_id.0 .0),
                name(&row.data.target_component_id.0 .0),
                format!("{:?}", row.data.data),
                row.data.port.map(|port| port.0),
                to_port,
            )
        })
        .collect();
    links.sort();
    let link = |from: &str, to: &str, data: &str, port: Option<i64>, to_port: &str| {
        (
            from.to_owned(),
            to.to_owned(),
            data.to_owned(),
            port,
            Some(to_port.to_owned()),
        )
    };
    assert_eq!(
        links,
        vec![
            link(
                "agent-session",
                "node-daemon",
                "Some(Push)",
                Some(22),
                "ssh"
            ),
            link("agent-session", "slot-daemon", "None", None, "jobs"),
            link(
                "node-daemon",
                "agent-session",
                "Some(Pull)",
                Some(22),
                "ssh"
            ),
            link("operator", "slot-daemon", "None", Some(7411), "web"),
            link("slot-daemon", "node-daemon", "None", Some(22), "ssh"),
            link("slot-daemon", "sccache", "None", Some(4226), "cache"),
        ]
    );
    let bordered: Vec<String> = components
        .values()
        .filter(|(_, on_border)| *on_border)
        .map(|(name, _)| name.clone())
        .collect();
    assert_eq!(bordered, vec!["slot-daemon".to_owned()]);

    let claims = ClaimStorage::list(&ports);
    assert_eq!(claims.len(), 1, "{claims:?}");
    let claim = &claims[0].data;
    assert_eq!(claim.class_name.0, "egress");
    let identity = WorkloadStorage::list(&ports)
        .into_iter()
        .find(|row| row.data.workload_id.0 .0 == node_daemon)
        .map(|row| row.data.identity)
        .expect("node-daemon's workload");
    match &claim.holder {
        ClaimHolder::Component(holder) => assert_eq!(holder.identity, identity),
        ClaimHolder::Instance(holder) => panic!("an instance holds the claim: {holder:?}"),
    }
    let allowed: Vec<(String, i64)> = claim
        .egress_allow
        .iter()
        .map(|rule| (rule.host.clone(), rule.port))
        .collect();
    assert_eq!(allowed, vec![("crates.io".to_owned(), 443)]);
}

/// A link whose `to_port` names no port of its target is refused `LinkPortNotServed` with the
/// link and the port it names, and nothing is written.
#[test]
fn a_link_to_a_port_its_target_does_not_serve_is_refused_and_nothing_is_written() {
    let (w, workstation) = world();
    let mut architecture = slot_architecture(&w.name_of(&workstation));
    architecture["links"][0]["to_port"] = json!("nope");
    let answer = apply(&w, &architecture);
    assert_refused_and_nothing_written(
        w,
        &answer,
        &json!({
            "refusal": "LinkPortNotServed",
            "link": "agent-session -> slot-daemon carries job",
            "to_port": "nope",
        }),
    );
}

/// A unix port with `activation: socket` is refused `SocketActivationUnsupported` with its part
/// and its name, and nothing is written.
#[test]
fn a_socket_activated_unix_port_is_refused_by_name_and_nothing_is_written() {
    let (w, workstation) = world();
    let mut architecture = slot_architecture(&w.name_of(&workstation));
    architecture["parts"]["slot-daemon"]["ports"][1]["activation"] = json!("socket");
    let answer = apply(&w, &architecture);
    assert_refused_and_nothing_written(
        w,
        &answer,
        &json!({
            "refusal": "SocketActivationUnsupported",
            "part": "slot-daemon",
            "port": "jobs",
        }),
    );
}

/// An egress whose `link` names no link of the architecture is refused `EgressLinkMissing` with
/// its part and its name, and nothing is written.
#[test]
fn an_egress_whose_link_names_no_link_is_refused_and_nothing_is_written() {
    let (w, workstation) = world();
    let mut architecture = slot_architecture(&w.name_of(&workstation));
    architecture["parts"]["slot-daemon"]["egress"][0]["link"] =
        json!("slot-daemon -> node-daemon carries nothing");
    let answer = apply(&w, &architecture);
    assert_refused_and_nothing_written(
        w,
        &answer,
        &json!({
            "refusal": "EgressLinkMissing",
            "part": "slot-daemon",
            "egress": "build-node-ssh",
        }),
    );
}

/// A new, empty directory of this test process under `CARGO_TARGET_TMPDIR`, short enough for a
/// socket path below it (`sun_path` holds 108 bytes).
fn short_dir() -> PathBuf {
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("n{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).expect("the directory is made");
    path
}

/// Acceptance 3. slot's `slot-daemon` with its three ports (its web port moved to a free port of
/// the test's listener on `127.0.0.1`) runs on a node whose deployer's home and runtime directory
/// are directories of this test: through the stub `workloads` port it reaches `Running`, the
/// follower reads the ports of the test's own process, and the control host records the three
/// observed on the instance, the web port with its address, the socket and the FIFO with their
/// paths in the deployer's directories; the instance reads `Ready` once they are and its `ready`
/// check (`slot status`, through an `exec` port that passes it) ran.
#[test]
fn a_process_part_with_three_ports_runs_and_its_instance_records_them_observed() {
    let dir = short_dir();
    let home = dir.join("h");
    let runtime = dir.join("r");
    let state = home.join(".local/state/slot");
    std::fs::create_dir_all(&state).expect("the state directory is made");
    std::fs::create_dir_all(&runtime).expect("the runtime directory is made");
    let tcp = TcpListener::bind("127.0.0.1:0").expect("a loopback listener binds");
    let port = tcp.local_addr().expect("an address").port();
    let socket = runtime.join("slot.sock");
    let _unix = UnixListener::bind(&socket).expect("a unix listener binds");
    let fifo = state.join("jobserver.fifo");
    let made = Command::new("mkfifo")
        .arg(&fifo)
        .status()
        .expect("mkfifo runs");
    assert!(made.success(), "mkfifo: {made}");
    let _held = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&fifo)
        .expect("the FIFO opens");

    let w = World::new();
    let deployer = json!({"user": "u", "home": text_of(&home), "runtime_dir": text_of(&runtime)});
    let workstation = w.node(&w.hosts, &deployer);
    let full = slot_architecture(&w.name_of(&workstation));
    let mut daemon = full["parts"]["slot-daemon"].clone();
    daemon["ports"][0]["port"] = json!(port);
    daemon["egress"] = json!([]);
    let architecture = json!({
        "format": full["format"],
        "architecture": "slot",
        "parts": {"workstation": full["parts"]["workstation"], "slot-daemon": daemon},
        "links": [],
        "border": [],
    });
    let answer = apply(&w, &architecture);
    assert_eq!(answer.status, 202, "{}", answer.body);
    let slot_daemon = workload_of(&answer.body, "slot-daemon");

    let stub: &'static StubWorkloads = Box::leak(Box::new(StubWorkloads::new()));
    stub.serve_as(std::process::id());
    let report = dir.join("report.jsonl");
    // story:slot-node-single-rules: the part's `ready` check (`slot status`) runs through the
    // `exec` port; this one passes it.
    let checks = Checks::passing("slot");
    follow_with(&w, &workstation, stub, checks, &report);
    let observed = |rows: &[Value]| {
        rows.iter()
            .find(|row| row["state"] == "Running" && row["port_observations"].is_array())
            .cloned()
    };
    wait_until(
        "the slot-daemon instance records no port observations",
        || format!("{:?} {:?}", w.instances_of(&slot_daemon), lines(&report)),
        || observed(&w.instances_of(&slot_daemon)).is_some(),
    );
    // The check's result reaches the control host after the observations, in a pass of its own.
    wait_until(
        "the slot-daemon instance does not read Ready",
        || format!("{:?} {:?}", w.instances_of(&slot_daemon), lines(&report)),
        || observed(&w.instances_of(&slot_daemon)).is_some_and(|row| row["health"] == "Ready"),
    );
    let row = observed(&w.instances_of(&slot_daemon)).expect("the instance");
    let _ = OPERATOR;
    assert_eq!(
        row["port_observations"],
        json!([
            {"name": "web", "outcome": "Observed", "address": format!("127.0.0.1:{port}")},
            {"name": "jobs", "outcome": "Observed", "address": text_of(&socket)},
            {"name": "jobserver", "outcome": "Observed", "address": text_of(&fifo)},
        ]),
        "{row}"
    );
    assert_eq!(row["health"], json!("Ready"), "{row}");
    assert!(
        checks.ran(&["slot", "status"]),
        "Ready without its check having run"
    );
    drop(tcp);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A `Starting` instance on `node_id` with health `Starting`, one `Main` process without a
/// `ready` check, that plans one TCP port `web`.
fn planning_one_port(instance_id: &str, node_id: &str) -> Row {
    let Row::Instance(mut instance) = instance_row(
        instance_id,
        node_id,
        InstanceState::Starting,
        RestartMode::Always,
    ) else {
        unreachable!("instance_row writes an instance")
    };
    instance.data.health = InstanceHealth::Starting;
    instance.data.ready = false;
    instance.data.ports = Some(vec![ServedPort {
        name: Some("web".to_owned()),
        tcp: Some(7411),
        port: None,
        unix: None,
        fifo: None,
        bind: None,
        protocol: None,
        activation: None,
        published: None,
        udp: None,
        tcp_udp: None,
        udp_range: None,
    }]);
    Row::Instance(instance)
}

/// The node agent starts the process before it records the instance running, and observes its
/// ports in each pass, so `RecordPortObservations` and `RecordInstanceRunning` reach the control
/// host in either order. Whichever comes second makes an instance that plans ports, declares no
/// `ready` check and had every port observed `Ready` with `InstanceReady`: ports observed while it
/// is `Starting` are recorded and its `RecordInstanceRunning` answers `running-ready`; running
/// first, the observations answer `ports-ready`. A port not observed leaves health `Starting` in
/// either order. Rows written through the storage port, commands called on it.
#[test]
fn ports_observed_and_running_make_the_instance_ready_in_either_order() {
    let dir = weft_testkit::TempDir::new();
    let state = dir.path().join("state.db");
    let node_id = mint();
    let (observed_first, running_first, not_observed) = (mint(), mint(), mint());
    weft_testkit::seed(
        &state,
        vec![
            planning_one_port(&observed_first, &node_id),
            planning_one_port(&running_first, &node_id),
            planning_one_port(&not_observed, &node_id),
        ],
    );
    let mut ports = Ports::open(&state).expect("the state file opens");
    let id = |instance_id: &str| InstanceId(Uuid(instance_id.to_owned()));
    let node = NodeId(Uuid(node_id.clone()));
    let web = |outcome: PortObservationOutcome| {
        vec![PortObservation {
            name: "web".to_owned(),
            outcome,
            address: (outcome == PortObservationOutcome::Observed)
                .then(|| "127.0.0.1:7411".to_owned()),
        }]
    };
    let observe = |ports: &mut Ports, instance_id: &str, outcome| {
        ports
            .record_port_observations(RecordPortObservations {
                instance_id: id(instance_id),
                node_id: node.clone(),
                observations: web(outcome),
            })
            .expect("no unmet obligation")
    };
    let run = |ports: &mut Ports, instance_id: &str| {
        ports
            .record_instance_running(RecordInstanceRunning {
                instance_id: id(instance_id),
                node_id: NodeId(Uuid(node_id.clone())),
            })
            .expect("no unmet obligation")
    };
    let read = |ports: &Ports, instance_id: &str| {
        let row = InstanceStorage::get(ports, &id(instance_id)).expect("the instance");
        (row.state, row.data.health, row.data.ready)
    };

    // Observed while Starting: recorded; then running makes it Ready.
    let outcome = observe(
        &mut ports,
        &observed_first,
        PortObservationOutcome::Observed,
    );
    assert!(
        matches!(outcome, RecordPortObservationsOutcome::Recorded { .. }),
        "{outcome:?}"
    );
    assert_eq!(
        read(&ports, &observed_first),
        (InstanceState::Starting, InstanceHealth::Starting, false)
    );
    let outcome = run(&mut ports, &observed_first);
    let RecordInstanceRunningOutcome::RunningReady { instance_ready, .. } = &outcome else {
        panic!("ports observed before RecordInstanceRunning: {outcome:?}")
    };
    assert_eq!(instance_ready.instance_id, id(&observed_first));
    assert_eq!(
        read(&ports, &observed_first),
        (InstanceState::Running, InstanceHealth::Ready, true)
    );

    // Running first: the observations make it Ready.
    let outcome = run(&mut ports, &running_first);
    assert!(
        matches!(outcome, RecordInstanceRunningOutcome::Running { .. }),
        "{outcome:?}"
    );
    let outcome = observe(&mut ports, &running_first, PortObservationOutcome::Observed);
    assert!(
        matches!(outcome, RecordPortObservationsOutcome::PortsReady { .. }),
        "{outcome:?}"
    );
    assert_eq!(
        read(&ports, &running_first),
        (InstanceState::Running, InstanceHealth::Ready, true)
    );

    // A port not observed while Starting: running leaves health Starting.
    observe(
        &mut ports,
        &not_observed,
        PortObservationOutcome::PortNotObserved,
    );
    let outcome = run(&mut ports, &not_observed);
    assert!(
        matches!(outcome, RecordInstanceRunningOutcome::Running { .. }),
        "{outcome:?}"
    );
    assert_eq!(
        read(&ports, &not_observed),
        (InstanceState::Running, InstanceHealth::Starting, false)
    );
}

/// The fake `/v1/processes` server of weft-platform's tests (`story:ports-node-workloads-local`).
#[allow(dead_code, reason = "this binary uses part of the stand-in's hooks")]
#[path = "../../weft-platform/tests/fake_processes.rs"]
mod fake_processes;

/// `story:ports-node-workloads-local`, acceptance 1, first case, through the node agent: the same
/// `slot-daemon` part, with its own stop (`grace: 2h`, `kill: mixed`, which `HostWorkloads` keeps
/// since `story:host-stop-grace`; nothing stops it here), runs through `HostWorkloads` against the
/// fake `/v1/processes` server, not the stub. Its instance's
/// minimum isolation `None` and its host user (the deployer's, the daemon's user) are served;
/// the record's `cgroup.procs` lists the test's own process, which holds the three ports, so
/// `processes` names it, the node reads the ports from `/proc` and the instance records the three
/// observed while it reads `Running`: what `HostWorkloads` guarantees for `Ready`. Its `health` is
/// not asserted: at this base `RecordPortObservations` may arrive before
/// `RecordInstanceRunning` and leave three observed ports with health `Starting`, which
/// `story:ports-ready-either-order` fixes; the stub test above fails on it as well.
#[test]
fn a_process_part_runs_through_host_workloads_and_its_ports_are_observed() {
    let dir = short_dir();
    let home = dir.join("h");
    let runtime = dir.join("r");
    let state = home.join(".local/state/slot");
    std::fs::create_dir_all(&state).expect("the state directory is made");
    std::fs::create_dir_all(&runtime).expect("the runtime directory is made");
    let tcp = TcpListener::bind("127.0.0.1:0").expect("a loopback listener binds");
    let port = tcp.local_addr().expect("an address").port();
    let socket = runtime.join("slot.sock");
    let _unix = UnixListener::bind(&socket).expect("a unix listener binds");
    let fifo = state.join("jobserver.fifo");
    let made = Command::new("mkfifo")
        .arg(&fifo)
        .status()
        .expect("mkfifo runs");
    assert!(made.success(), "mkfifo: {made}");
    let _held = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&fifo)
        .expect("the FIFO opens");

    let w = World::new();
    let deployer = json!({"user": "u", "home": text_of(&home), "runtime_dir": text_of(&runtime)});
    let workstation = w.node(&w.hosts, &deployer);
    let full = slot_architecture(&w.name_of(&workstation));
    let mut daemon = full["parts"]["slot-daemon"].clone();
    daemon["ports"][0]["port"] = json!(port);
    daemon["egress"] = json!([]);
    let architecture = json!({
        "format": full["format"],
        "architecture": "slot",
        "parts": {"workstation": full["parts"]["workstation"], "slot-daemon": daemon},
        "links": [],
        "border": [],
    });
    let answer = apply(&w, &architecture);
    assert_eq!(answer.status, 202, "{}", answer.body);
    let slot_daemon = workload_of(&answer.body, "slot-daemon");

    let fake = fake_processes::FakeProcesses::start();
    fake.pids(&[std::process::id()]);
    let config = weft_platform::local::workloads::HostWorkloadsConfig::new(
        fake.socket(),
        fake.cgroup_root(),
        "u",
        format!("weft-agent-{workstation}"),
    )
    .poll(std::time::Duration::from_millis(10));
    let host: &'static weft_platform::local::workloads::HostWorkloads = Box::leak(Box::new(
        weft_platform::local::workloads::HostWorkloads::connect(config)
            .expect("the fake daemon serves host processes"),
    ));
    let report = dir.join("report.jsonl");
    follow(&w, &workstation, host, &report);
    let observed = |rows: &[Value]| {
        rows.iter()
            .find(|row| row["state"] == "Running" && row["port_observations"].is_array())
            .cloned()
    };
    wait_until(
        "the slot-daemon instance records no port observations",
        || {
            format!(
                "{:?} {:?} {:?}",
                w.instances_of(&slot_daemon),
                lines(&report),
                fake.requests()
            )
        },
        || observed(&w.instances_of(&slot_daemon)).is_some(),
    );
    let row = observed(&w.instances_of(&slot_daemon)).expect("the instance");
    assert_eq!(
        row["port_observations"],
        json!([
            {"name": "web", "outcome": "Observed", "address": format!("127.0.0.1:{port}")},
            {"name": "jobs", "outcome": "Observed", "address": text_of(&socket)},
            {"name": "jobserver", "outcome": "Observed", "address": text_of(&fifo)},
        ]),
        "{row}"
    );
    let started = fake.started();
    assert_eq!(
        started,
        vec![vec![
            format!("{}/.local/bin/slot", text_of(&home)),
            "serve".to_owned()
        ]],
        "the command ran as one host process: {:?}",
        fake.requests()
    );
    drop(tcp);
    let _ = std::fs::remove_dir_all(&dir);
}
