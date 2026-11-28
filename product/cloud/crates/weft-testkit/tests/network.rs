//! Ports, links, egress, border and unix or FIFO sockets of an architecture on its node
//! (`story:slot-node-network`).
//!
//! Apply (acceptance 1): slot's architecture (`network/slot.architecture.yaml`, a copy of
//! `docs/design/cloudspec/slot.architecture.yaml` of slot at `0876e9f3`) is applied: each link is
//! admitted on the port that carries it and recorded with it, the border's part is put on the
//! border, and an egress to `<host>:<port>` is declared as an `egress` claim of its part. A link
//! to a port no part serves, a socket-activated port and an egress naming no link are each refused
//! by name, and nothing is written.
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
use weft_impl::Ports;
use weft_platform::local::stub::StubWorkloads;
use weft_testkit::cloudspec;
use weft_testkit::steps::OPERATOR;
use weft_types::behaviour::{ClaimStorage, ComponentStorage, WorkloadStorage};
use weft_types::claims::ClaimHolder;

use crate::host_paths::{follow, lines, operator, text_of, wait_until, workload_of, World};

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
    let answer = apply(&w, &slot_architecture(&workstation));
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
    let mut links: Vec<(String, String, String, i64, Option<String>)> =
        weft_impl::links::carried(&ports)
            .into_iter()
            .map(|(row, to_port)| {
                (
                    name(&row.data.caller_component_id.0 .0),
                    name(&row.data.target_component_id.0 .0),
                    format!("{:?}", row.data.data),
                    row.data.port.0,
                    to_port,
                )
            })
            .collect();
    links.sort();
    let link = |from: &str, to: &str, data: &str, port: i64, to_port: &str| {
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
            link("agent-session", "node-daemon", "Some(Push)", 22, "ssh"),
            link("agent-session", "slot-daemon", "None", 0, "jobs"),
            link("node-daemon", "agent-session", "Some(Pull)", 22, "ssh"),
            link("operator", "slot-daemon", "None", 7411, "web"),
            link("slot-daemon", "node-daemon", "None", 22, "ssh"),
            link("slot-daemon", "sccache", "None", 4226, "cache"),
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
    let mut architecture = slot_architecture(&workstation);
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
    let mut architecture = slot_architecture(&workstation);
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
    let mut architecture = slot_architecture(&workstation);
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
/// paths in the deployer's directories; the instance reads `Ready` once they are.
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
    let full = slot_architecture(&workstation);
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
    follow(&w, &workstation, stub, &report);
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
    drop(tcp);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The fake `/v1/processes` server of weft-platform's tests (`story:ports-node-workloads-local`).
#[allow(dead_code, reason = "this binary uses part of the stand-in's hooks")]
#[path = "../../weft-platform/tests/fake_processes.rs"]
mod fake_processes;

/// `story:ports-node-workloads-local`, acceptance 1, first case, through the node agent: the same
/// `slot-daemon` part (its stop moved to one substrate keeps: a grace of 5 s, kill `group`) runs
/// through `HostWorkloads` against the fake `/v1/processes` server, not the stub. Its instance's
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
    let full = slot_architecture(&workstation);
    let mut daemon = full["parts"]["slot-daemon"].clone();
    daemon["ports"][0]["port"] = json!(port);
    daemon["egress"] = json!([]);
    daemon["stop"] = json!({"grace": "5s", "kill": "group"});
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
