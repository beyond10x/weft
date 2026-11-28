//! A release goes live on its own (`story:release-controller-loop`): the control host's
//! controller loop completes each running rollout step once its new instances are Ready
//! (`weft.deployments.CompleteRolloutStep` as the ReleaseController) and marks the release live
//! after its last step (`weft.deployments.MarkReleaseLive`), so a second release of the same
//! environment is not refused `ReleaseInProgress`.
//!
//! The node agent's follower runs in this test process with the in-memory `workloads` stub, so
//! nothing runs on the host. The test sends no command beyond the two applies: it reads views.

use serde_json::{json, Value};
use weft_client::Expect;
use weft_platform::local::stub::StubWorkloads;
use weft_testkit::{cloudspec, TempDir};

use crate::host_paths::{deployer, follow, lines, wait_until, workload_of, World};

/// A process part of the scope `workstation` placed on the host `node`: no port and no `ready`
/// check, so its instance reads Ready once it runs.
fn parts(node: &str) -> Vec<(&'static str, Value)> {
    vec![
        (
            "workstation",
            json!({"block": "scope", "placement": {"host": node}}),
        ),
        (
            "daemon",
            json!({
                "block": "workloads",
                "kind": "process",
                "in": "workstation",
                "command": ["/usr/local/bin/daemon"],
                "run_as": {"user": "deployer"},
                "isolation": "none",
            }),
        ),
    ]
}

/// The state of each release of the world's environment, by release identity, from
/// `weft.deployments.Releases`.
fn release_states(w: &World) -> Vec<(String, String)> {
    let rows = w
        .client
        .view(
            "weft.deployments.Releases",
            &[("environment_id", w.process.environment_id.as_str())],
        )
        .ok_body(200);
    rows["rows"]
        .as_array()
        .expect("rows")
        .iter()
        .map(|row| {
            (
                row["release_id"].as_str().expect("a release id").to_owned(),
                row["state"].as_str().expect("a state").to_owned(),
            )
        })
        .collect()
}

/// The state of the release `release_id`.
fn state_of(w: &World, release_id: &str) -> Option<String> {
    release_states(w)
        .into_iter()
        .find(|(id, _)| id == release_id)
        .map(|(_, state)| state)
}

/// Waits until the release `release_id` reads `state`; `report` is the follower's report, shown
/// when it does not.
pub(crate) fn wait_release(w: &World, release_id: &str, state: &str, report: &std::path::Path) {
    wait_until(
        &format!("the release does not read {state}"),
        || format!("{:?} {:?}", release_states(w), lines(report)),
        || state_of(w, release_id).as_deref() == Some(state),
    );
}

/// Acceptance 1. Two releases of one environment, applied one after the other: the first reads
/// `Live` once its instance is Ready, the second is applied (no `ReleaseInProgress`) and reads
/// `Live` once its instance is Ready, and the first then reads `Superseded`. The test sends no
/// command beyond the two applies.
#[test]
fn two_releases_of_one_environment_go_live_one_after_the_other_with_no_command_but_the_applies() {
    let dir = TempDir::new();
    let (deployer, _) = deployer(dir.path());
    let w = World::new();
    let node = w.node(&w.hosts, &deployer);
    let submission = cloudspec::submission_with(&parts(&node), &[]);

    let first = w.process.apply(&w.client, &submission);
    assert_eq!(first.status, 202, "{}", first.body);
    let first_release = first.body["release_id"]
        .as_str()
        .expect("a release id")
        .to_owned();
    assert_eq!(
        state_of(&w, &first_release).as_deref(),
        Some("Applying"),
        "{:?}",
        release_states(&w)
    );

    let stub: &'static StubWorkloads = Box::leak(Box::new(StubWorkloads::new()));
    let report = dir.path().join("report.jsonl");
    follow(&w, &node, stub, &report);
    wait_release(&w, &first_release, "Live", &report);

    let second = w.process.apply(&w.client, &submission);
    assert_eq!(second.status, 202, "{}", second.body);
    let second_release = second.body["release_id"]
        .as_str()
        .expect("a release id")
        .to_owned();
    assert_ne!(first_release, second_release);
    assert_ne!(
        workload_of(&first.body, "daemon"),
        workload_of(&second.body, "daemon")
    );
    wait_release(&w, &second_release, "Live", &report);
    assert_eq!(
        state_of(&w, &first_release).as_deref(),
        Some("Superseded"),
        "{:?}",
        release_states(&w)
    );
}
