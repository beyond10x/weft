//! A release of several steps starts each step after the one before completes, and goes live
//! (`story:release-later-steps`). The apply route records each rollout step's workload on its row
//! (`weft.deployments.AddReleaseStep`) and starts position 1; the control host's controller loop
//! starts the next `Pending` step of an `Applying` release once every step before it succeeded
//! (`weft.deployments.StartReleaseStep` as the ReleaseController), completes each once its
//! instances are Ready, and marks the release live after the last.
//!
//! cloudspec's `process` golden (`tests/fixtures/cloudspec/process.submission.json`, cloudspec
//! a76f807) makes a release of three rollout steps in key order: `agentd` and `sweeper` on the host
//! `workstation` (`sweeper` once per node of pool `build`) and `poold` on the nodes of that pool,
//! each run as the deploying user. The node agent's follower runs in this test process with the
//! in-memory `workloads` stub, so nothing runs on the host. No network beyond loopback.

use std::fs::File;
use std::net::TcpListener;
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{json, Value};
use weft_client::Expect;
use weft_impl::context::instant;
use weft_platform::local::stub::StubWorkloads;
use weft_testkit::cloudspec;
use weft_types::primitives::Timestamp;

use crate::host_paths::{follow, lines, operator, text_of, wait_until, workload_of, World};

/// The pool the `process` golden places its scope `node` on.
const POOL: &str = "build";

/// A new, empty directory of this test process under `CARGO_TARGET_TMPDIR`, named by the process
/// identity in base 36 so the unix socket below it stays short enough (`sun_path` holds 108
/// bytes): the deploying user's runtime directory, which the golden puts agentd's socket under.
fn short_dir() -> PathBuf {
    let mut pid = std::process::id();
    let mut name = String::new();
    loop {
        name.insert(0, char::from_digit(pid % 36, 36).expect("a base-36 digit"));
        pid /= 36;
        if pid == 0 {
            break;
        }
    }
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).expect("the directory is made");
    path
}

/// The ports of the golden's parts, served by this test process under a directory of the test:
/// agentd's unix socket `control` and FIFO `jobs` in the deploying user's runtime directory and
/// home, and poold's TCP port on loopback at a free port. Held until drop.
struct Served {
    home: PathBuf,
    runtime: PathBuf,
    tcp_port: u16,
    _tcp: TcpListener,
    _unix: UnixListener,
    _fifo: File,
}

impl Served {
    fn open(dir: &Path) -> Self {
        let home = dir.join("h");
        let runtime = dir.to_path_buf();
        let state = home.join(".local/state/agentd");
        std::fs::create_dir_all(&state).expect("the state directory is made");
        std::fs::create_dir_all(runtime.join("agentd")).expect("the runtime directory is made");
        let tcp = TcpListener::bind("127.0.0.1:0").expect("a loopback listener binds");
        let tcp_port = tcp.local_addr().expect("an address").port();
        let unix =
            UnixListener::bind(runtime.join("agentd/control.sock")).expect("a unix listener binds");
        let fifo = state.join("jobs.fifo");
        let made = Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .expect("mkfifo runs");
        assert!(made.success(), "mkfifo: {made}");
        let held = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&fifo)
            .expect("the FIFO opens");
        Self {
            home,
            runtime,
            tcp_port,
            _tcp: tcp,
            _unix: unix,
            _fifo: held,
        }
    }

    /// The deployer the node reports: user `u` with this home and runtime directory.
    fn deployer(&self) -> Value {
        json!({"user": "u", "home": text_of(&self.home), "runtime_dir": text_of(&self.runtime)})
    }
}

/// The `process` golden with its scope `workstation` placed on the host `node`, `poold`'s host
/// directory under `root` and its TCP port at `port`:
/// - a host placement names a node by its identity (`weft_impl::placement::node_name`), which
///   `ProvisionPoolNode` mints and every request carries as a UUID, so the golden's `workstation`
///   is written as the node's;
/// - the follower checks a host directory on this machine before the start and makes a missing
///   `rw` one, so poold's `/srv/pool/work` is written under the test's directory;
/// - an instance that plans ports reads Ready once the node observes them served, so poold's
///   `ssh` port (TCP 2222) is written as the free port the test serves on loopback (planned on
///   every address, so a loopback listener is observed).
///
/// The architecture digest is the copy's, so the submission route takes it; nothing else changes.
fn process_golden_on(node: &str, root: &Path, port: u16) -> Vec<u8> {
    let mut doc: Value =
        serde_json::from_slice(&cloudspec::golden("process")).expect("the golden is JSON");
    let parts = &mut doc["architecture"]["parts"];
    let host = &mut parts["workstation"]["placement"]["host"];
    assert_eq!(host, &json!("workstation"), "the golden's host placement");
    *host = json!(node);
    let path = &mut parts["poold"]["volumes"][0]["host_path"];
    assert_eq!(path, &json!("/srv/pool/work"), "poold's host directory");
    *path = json!(text_of(&root.join("srv/pool/work")));
    let ssh = &mut parts["poold"]["ports"][0];
    assert_eq!(
        (&ssh["name"], &ssh["tcp"], &ssh["bind"]),
        (&json!("ssh"), &json!(2222), &json!("all")),
        "poold's port"
    );
    ssh["tcp"] = json!(port);
    doc["digests"]["architecture"] = json!(weft_cloudspec::digest(
        weft_cloudspec::canonical(&doc["architecture"]).as_bytes()
    ));
    serde_json::to_vec_pretty(&doc).expect("a JSON value writes")
}

/// The state of the release `release_id` of the world's environment, from
/// `weft.deployments.Releases`.
fn release_state(w: &World, release_id: &str) -> Option<String> {
    let body = w
        .client
        .view(
            "weft.deployments.Releases",
            &[("environment_id", w.process.environment_id.as_str())],
        )
        .ok_body(200);
    body["rows"]
        .as_array()
        .expect("rows")
        .iter()
        .find(|row| row["release_id"] == json!(release_id))
        .and_then(|row| row["state"].as_str())
        .map(str::to_owned)
}

/// One row of `weft.deployments.ReleaseSteps`: position, component, workload, state, start and
/// end.
type StepRow = (
    i64,
    Option<String>,
    Option<String>,
    String,
    Option<String>,
    Option<String>,
);

/// The steps of `release_id` from `weft.deployments.ReleaseSteps`, in position order.
fn release_steps(w: &World, release_id: &str) -> Vec<StepRow> {
    let body = w
        .client
        .view(
            "weft.deployments.ReleaseSteps",
            &[("release_id", release_id)],
        )
        .ok_body(200);
    let text = |row: &Value, field: &str| row[field].as_str().map(str::to_owned);
    let mut rows: Vec<StepRow> = body["rows"]
        .as_array()
        .expect("rows")
        .iter()
        .map(|row| {
            (
                row["position"].as_i64().expect("a position"),
                text(row, "component"),
                text(row, "workload_id"),
                text(row, "state").expect("a state"),
                text(row, "started_at"),
                text(row, "ended_at"),
            )
        })
        .collect();
    rows.sort();
    rows
}

/// Acceptance 1. The `process` golden applied on a control host with pool `build` and one node of
/// it, the golden's host `workstation`, reporting the deploying user, which the follower runs: the
/// three rollout steps succeed, each started after the one before (`agentd`, `poold`, `sweeper`),
/// each naming its part's workload, and the release reads `Live`. After the world is set up the
/// test sends no command beyond the apply: it reads views. (A step's `ended_at` stays empty: the
/// generated `CompleteRolloutStep` takes its time from `generate_optional_timestamp`, which
/// answers none, so the order is read from the starts; that the next step waits for the one
/// before is held by the controller's own cases.)
#[test]
fn the_process_golden_starts_every_step_in_order_and_goes_live_with_no_command_but_the_apply() {
    let dir = short_dir();
    let served = Served::open(&dir);
    let w = World::new();
    let created = operator(
        &w.client,
        "weft.infrastructure.CreateNodePool",
        json!({"name": POOL, "zone": "z1", "machine_type": "m1", "image": "weft-node", "min_size": 0, "max_size": 8}),
        "created",
    );
    let pool_id = created["published"][0]["payload"]["node_pool_id"]
        .as_str()
        .expect("a node_pool_id")
        .to_owned();
    // The resource class poold's egress claim is of, as an operator defines it.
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
    // Every part runs as the deploying user, whose home and runtime directory the node reports.
    let node = w.node(&pool_id, &served.deployer());

    let answer = w
        .process
        .apply(&w.client, &process_golden_on(&node, &dir, served.tcp_port));
    assert_eq!(answer.status, 202, "{}", answer.body);
    let release_id = answer.body["release_id"]
        .as_str()
        .expect("a release id")
        .to_owned();
    // Each process the stub starts is this test process, which serves the planned ports.
    let stub: &'static StubWorkloads = Box::leak(Box::new(StubWorkloads::new()));
    stub.serve_as(std::process::id());
    let report = dir.join("report.jsonl");
    follow(&w, &node, stub, &report);
    wait_until(
        "the release does not read Live",
        || {
            format!(
                "release {:?}, steps {:?}, report {:?}",
                release_state(&w, &release_id),
                release_steps(&w, &release_id),
                lines(&report)
            )
        },
        || release_state(&w, &release_id).as_deref() == Some("Live"),
    );

    let steps = release_steps(&w, &release_id);
    let summary: Vec<(i64, Option<&str>, Option<String>, &str)> = steps
        .iter()
        .map(|(position, component, workload, state, _, _)| {
            (
                *position,
                component.as_deref(),
                workload.clone(),
                state.as_str(),
            )
        })
        .collect();
    assert_eq!(
        summary,
        vec![
            (
                1,
                Some("agentd"),
                Some(workload_of(&answer.body, "agentd")),
                "Succeeded"
            ),
            (
                2,
                Some("poold"),
                Some(workload_of(&answer.body, "poold")),
                "Succeeded"
            ),
            (
                3,
                Some("sweeper"),
                Some(workload_of(&answer.body, "sweeper")),
                "Succeeded"
            ),
        ],
        "{steps:?}"
    );
    let at = |value: &Option<String>| {
        instant(&Timestamp(value.clone().expect("a time"))).expect("an RFC 3339 time")
    };
    for pair in steps.windows(2) {
        assert!(
            at(&pair[1].4) > at(&pair[0].4),
            "step {} did not start after step {}: {steps:?}",
            pair[1].0,
            pair[0].0
        );
    }
}
