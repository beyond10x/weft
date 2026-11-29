//! A release goes live on its own (`story:release-controller-loop`): the control host's
//! controller loop completes each running rollout step once its new instances are Ready
//! (`weft.deployments.CompleteRolloutStep` as the ReleaseController) and marks the release live
//! after its last step (`weft.deployments.MarkReleaseLive`), so a second release of the same
//! environment is not refused `ReleaseInProgress`.
//!
//! An apply onto an environment that already runs a release replaces that release's workloads
//! (`story:define-workload-duplicate`): the workloads of the formation's earlier revisions in the
//! environment are retired and their instances stopped, so the node runs only the new release's
//! processes, for a changed submission and for the same one applied again.
//!
//! The node agent's follower runs in this test process with the in-memory `workloads` stub, so
//! nothing runs on the host. The test sends no command beyond the two applies: it reads views.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use weft_client::Expect;
use weft_platform::local::stub::{StubEvent, StubWorkloads};
use weft_testkit::{cloudspec, TempDir};

use crate::host_paths::{deployer, follow, lines, wait_until, workload_of, World};

/// The program of the part `daemon`.
const DAEMON: &str = "/usr/local/bin/daemon";

/// The program of the part `extra`, which only the first submission of
/// [`a_changed_submission_replaces_the_earlier_releases_workloads_on_its_node`] has.
const EXTRA: &str = "/usr/local/bin/extra";

/// A process part of the scope `workstation` placed on the host `node` (a node's name): no port
/// and no `ready` check, so its instance reads Ready once it runs.
fn parts(node: &str) -> Vec<(&'static str, Value)> {
    vec![
        (
            "workstation",
            json!({"kind": "scope", "placement": {"host": node}}),
        ),
        ("daemon", process(&[DAEMON])),
    ]
}

/// A process part of the scope `workstation` that runs `command` as `deployer`.
fn process(command: &[&str]) -> Value {
    json!({
        "kind": "process",
        "in": "workstation",
        "command": command,
        "run_as": {"user": "deployer"},
        "isolation": "none",
    })
}

/// The release an apply answered.
fn release_of(applied: &Value) -> String {
    applied["release_id"]
        .as_str()
        .unwrap_or_else(|| panic!("no release id in {applied}"))
        .to_owned()
}

/// The state of each workload of the world's scope, by workload identity, from
/// `weft.workloads.WorkloadList`.
fn workload_states(w: &World) -> BTreeMap<String, String> {
    let rows = w
        .client
        .view(
            "weft.workloads.WorkloadList",
            &[("scope_id", w.process.scope_id.as_str())],
        )
        .ok_body(200);
    rows["rows"]
        .as_array()
        .expect("rows")
        .iter()
        .map(|row| {
            (
                row["workload_id"]
                    .as_str()
                    .expect("a workload id")
                    .to_owned(),
                row["state"].as_str().expect("a state").to_owned(),
            )
        })
        .collect()
}

/// The command of each process the stub runs on the node: started and not stopped since, sorted.
fn running(stub: &StubWorkloads) -> Vec<Vec<String>> {
    let mut held = Vec::new();
    for event in stub.events() {
        match event {
            StubEvent::Started { key, spec } => {
                held.retain(|(running, _)| *running != key);
                held.push((key, spec.argv));
            }
            StubEvent::Stopped { key, .. } => held.retain(|(running, _)| *running != key),
            _ => {}
        }
    }
    let mut commands: Vec<Vec<String>> = held.into_iter().map(|(_, argv)| argv).collect();
    commands.sort();
    commands
}

/// Waits until the node runs exactly the processes `commands`.
fn wait_running(stub: &StubWorkloads, report: &std::path::Path, commands: &[&[&str]]) {
    let mut wanted: Vec<Vec<String>> = commands
        .iter()
        .map(|words| words.iter().map(|word| (*word).to_owned()).collect())
        .collect();
    wanted.sort();
    wait_until(
        &format!("the node does not run exactly {wanted:?}"),
        || format!("{:?} {:?}", running(stub), lines(report)),
        || running(stub) == wanted,
    );
}

/// Waits until each workload of `retired` reads `Retired` and each of `kept` reads `Defined`.
fn wait_retired(w: &World, retired: &[String], kept: &[String]) {
    let reads = |ids: &[String], state: &str| {
        let states = workload_states(w);
        ids.iter()
            .all(|id| states.get(id).map(String::as_str) == Some(state))
    };
    wait_until(
        &format!("{retired:?} do not read Retired and {kept:?} Defined"),
        || format!("{:?}", workload_states(w)),
        || reads(retired, "Retired") && reads(kept, "Defined"),
    );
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
/// command beyond the two applies. The submission is the same both times, so the second release
/// replaces the first's workload (`story:define-workload-duplicate`): it reads `Retired`, and the
/// node runs one `daemon`, not two.
#[test]
fn two_releases_of_one_environment_go_live_one_after_the_other_with_no_command_but_the_applies() {
    let dir = TempDir::new();
    let (deployer, _) = deployer(dir.path());
    let w = World::new();
    let node = w.node(&w.hosts, &deployer);
    let submission = cloudspec::submission_with(&parts(&w.name_of(&node)), &[]);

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
    wait_retired(
        &w,
        &[workload_of(&first.body, "daemon")],
        &[workload_of(&second.body, "daemon")],
    );
    wait_running(stub, &report, &[&[DAEMON]]);
}

/// Acceptance 2 of `story:define-workload-duplicate`. A changed submission applied onto the
/// environment whose release runs: the apply answers the earlier release's workloads as
/// `retired`, `daemon` and `extra` (a part the changed submission drops), they read `Retired`,
/// the node stops their processes, and it runs only the second release's changed `daemon`.
#[test]
fn a_changed_submission_replaces_the_earlier_releases_workloads_on_its_node() {
    let dir = TempDir::new();
    let (deployer, _) = deployer(dir.path());
    let w = World::new();
    let node = w.node(&w.hosts, &deployer);
    let name = w.name_of(&node);
    let mut first_parts = parts(&name);
    first_parts.push(("extra", process(&[EXTRA])));
    let first = w
        .process
        .apply(&w.client, &cloudspec::submission_with(&first_parts, &[]));
    assert_eq!(first.status, 202, "{}", first.body);
    let first_release = release_of(&first.body);
    let stub: &'static StubWorkloads = Box::leak(Box::new(StubWorkloads::new()));
    let report = dir.path().join("report.jsonl");
    follow(&w, &node, stub, &report);
    wait_release(&w, &first_release, "Live", &report);
    wait_running(stub, &report, &[&[DAEMON], &[EXTRA]]);

    let mut second_parts = parts(&name);
    second_parts[1].1 = process(&[DAEMON, "--changed"]);
    let second = w
        .process
        .apply(&w.client, &cloudspec::submission_with(&second_parts, &[]));
    assert_eq!(second.status, 202, "{}", second.body);
    let mut earlier = vec![
        workload_of(&first.body, "daemon"),
        workload_of(&first.body, "extra"),
    ];
    earlier.sort();
    let mut retired: Vec<String> = second.body["retired"]
        .as_array()
        .unwrap_or_else(|| panic!("no retired workloads in {}", second.body))
        .iter()
        .map(|row| {
            row["workload_id"]
                .as_str()
                .expect("a workload id")
                .to_owned()
        })
        .collect();
    retired.sort();
    assert_eq!(retired, earlier, "{}", second.body);
    wait_release(&w, &release_of(&second.body), "Live", &report);
    wait_retired(&w, &earlier, &[workload_of(&second.body, "daemon")]);
    wait_running(stub, &report, &[&[DAEMON, "--changed"]]);
}
