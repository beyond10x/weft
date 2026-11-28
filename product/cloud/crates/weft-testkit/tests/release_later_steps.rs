//! A release of several steps starts each step after the one before completes, and goes live
//! (`story:release-later-steps`). The apply route records each rollout step's workload on its row
//! (`weft.deployments.AddReleaseStep`) and starts position 1; the control host's controller loop
//! starts the next `Pending` step of an `Applying` release once every step before it succeeded
//! (`weft.deployments.StartReleaseStep` as the ReleaseController), completes each once its
//! instances are Ready, and marks the release live after the last.
//!
//! cloudspec's `process` golden (`tests/fixtures/cloudspec/process.submission.json`) makes a
//! release of two rollout steps, `poold` on the nodes of pool `build` and `sweeper` on the host
//! `workstation` once per node of that pool. The node agent's follower runs in this test process
//! with the in-memory `workloads` stub, so nothing runs on the host. No network beyond loopback.

use serde_json::{json, Value};
use weft_client::Expect;
use weft_impl::context::instant;
use weft_platform::local::stub::StubWorkloads;
use weft_testkit::{cloudspec, TempDir};
use weft_types::primitives::Timestamp;

use crate::host_paths::{follow, lines, operator, wait_until, workload_of, World};

/// The pool the `process` golden places its scope `node` on.
const POOL: &str = "build";

/// The `process` golden with its scope `workstation` placed on the host `node`: a host placement
/// names a node by its identity (`weft_impl::placement::node_name`), which `ProvisionPoolNode`
/// mints and every request carries as a UUID, so the golden's `workstation` is written as the
/// node's. The architecture digest is the copy's, so the submission route takes it; nothing else
/// changes.
fn process_golden_on(node: &str) -> Vec<u8> {
    let mut doc: Value =
        serde_json::from_slice(&cloudspec::golden("process")).expect("the golden is JSON");
    let host = &mut doc["architecture"]["parts"]["workstation"]["placement"]["host"];
    assert_eq!(host, &json!("workstation"), "the golden's host placement");
    *host = json!(node);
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
/// it, the golden's host `workstation`, which the follower runs: both rollout steps succeed,
/// `sweeper`'s started after `poold`'s, each naming its part's workload, and the release reads
/// `Live`. After the world is set up the test sends no command beyond the apply: it reads views.
/// (A step's `ended_at` stays empty: the generated `CompleteRolloutStep` takes its time from
/// `generate_optional_timestamp`, which answers none, so the order is read from the starts; that
/// the next step waits for the one before is held by the controller's own cases.)
#[test]
fn the_process_golden_starts_both_steps_in_order_and_goes_live_with_no_command_but_the_apply() {
    let dir = TempDir::new();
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
    let node = w.node(&pool_id, &Value::Null);

    let answer = w.process.apply(&w.client, &process_golden_on(&node));
    assert_eq!(answer.status, 202, "{}", answer.body);
    let release_id = answer.body["release_id"]
        .as_str()
        .expect("a release id")
        .to_owned();
    let stub: &'static StubWorkloads = Box::leak(Box::new(StubWorkloads::new()));
    let report = dir.path().join("report.jsonl");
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
                Some("poold"),
                Some(workload_of(&answer.body, "poold")),
                "Succeeded"
            ),
            (
                2,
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
    let (first_start, second_start) = (at(&steps[0].4), at(&steps[1].4));
    assert!(
        second_start > first_start,
        "step 2 did not start after step 1: {steps:?}"
    );
}
