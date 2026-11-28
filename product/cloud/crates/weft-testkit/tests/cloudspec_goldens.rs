//! cloudspec's `process` and `workload-config` goldens (cloudspec 4510b4a,
//! `story:cloudspec-goldens-env-process`) through the control host: each committed golden is
//! submitted, planned, made `Ready` and applied with the apply route. No network, no cloudspec
//! binary: the goldens are the committed copies of `tests/fixtures/cloudspec/`.

use std::collections::BTreeMap;

use serde_json::json;
use weft_impl::context::{mint, timestamp};
use weft_impl::{Ports, Row};
use weft_testkit::cloudspec::{self, ProcessWorld};
use weft_testkit::steps::OPERATOR;
use weft_testkit::ControlHost;
use weft_types::behaviour::{
    ComponentStorage, ComponentWorkloadStorage, DeploymentSourceStorage, PlanStorage,
    ReleaseStepStorage, ReleaseStorage, WorkloadStorage,
};
use weft_types::deployments::ReleaseState;
use weft_types::infrastructure::{NodeData, NodeRole, NodeSnapshot, NodeState};
use weft_types::primitives::Uuid;
use weft_types::shared::{CloudId, IsolationLevel, NodeId, NodePoolId, PlanId, ZoneName};
use weft_types::workloads::{
    KillScope, PackageKind, PrestartStep, ProcessRestart, ProcessRole, RestartMode, RunAs,
    ShapeKind, ShapeSettings, Stop, WorkloadData,
};

/// The pool the `process` golden places its scope `node` on.
const POOL: &str = "build";

/// The host the `process` golden places its scope `workstation` on: a node's name is its
/// identity (`weft_impl::placement::node_name`).
const HOST: &str = "workstation";

/// What the apply resolves the golden's placements against: pool `build`, created with
/// `CreateNodePool` in zone `z1` of the path's cloud, and one node of that pool whose identity is
/// `workstation`, seeded `Ready` into the state file (`ProvisionPoolNode` mints the identity, and
/// the host placement names the node by it). The pool's identity.
fn seed_placement(host: ControlHost) -> (ControlHost, String) {
    let client = host.client();
    let created = client
        .command(
            "weft.infrastructure.CreateNodePool",
            OPERATOR,
            json!({}),
            json!({"name": POOL, "zone": "z1", "machine_type": "m1", "image": "weft-node", "min_size": 0, "max_size": 8}),
        )
        .expect("the control host answers");
    assert_eq!(
        created.body["outcome"],
        json!("created"),
        "{}",
        created.body
    );
    let pool_id = created.body["published"][0]["payload"]["node_pool_id"]
        .as_str()
        .expect("a node_pool_id")
        .to_owned();
    let mut host = host;
    host.stop();
    weft_testkit::seed(
        &host.state_path(),
        vec![Row::Node(NodeSnapshot {
            state: NodeState::Ready,
            data: NodeData {
                node_id: NodeId(Uuid(HOST.to_owned())),
                cloud_id: CloudId(Uuid(mint())),
                zone: ZoneName("z1".to_owned()),
                node_pool_id: Some(NodePoolId(Uuid(pool_id.clone()))),
                role: NodeRole::Worker,
                join_token_expires_at: timestamp(time::OffsetDateTime::now_utc()),
                join_token_used: true,
                isolation_facts: None,
                observed_at: None,
            },
        })],
    );
    (host.restart(), pool_id)
}

/// The node selector of a `Daemon` workload.
fn selector(workload: &WorkloadData) -> BTreeMap<String, String> {
    match &workload.settings {
        ShapeSettings::Daemon(daemon) => daemon.node_selector.clone(),
        other => panic!("not Daemon settings: {other:?}"),
    }
}

/// The applied plan of the `process` golden defines two `Daemon` workloads of package kind
/// `Process`, isolation `None`, run as `builder`, in key order:
/// - `poold`, placed on pool `build` (node selector `weft.placement/pool`), with one `Main`
///   process of the part's command and environment (the number and the Boolean as their text),
///   the two prestart steps, the stop and the restart;
/// - `sweeper`, on host `workstation` once per node of pool `build` (`weft.placement/host` and
///   `weft.placement/per-pool`), its command and environment keeping `${instance}` for the
///   instance to write, with no restart.
#[test]
fn the_process_golden_applies_two_placed_daemons_with_command_environment_and_run_as() {
    let host = ControlHost::start();
    let world = ProcessWorld::new(&host.client());
    let (mut host, pool_id) = seed_placement(host);
    let answer = world.apply(&host.client(), &cloudspec::golden("process"));
    assert_eq!(answer.status, 202, "{}", answer.body);
    let parts: Vec<&str> = answer.body["parts"]
        .as_array()
        .expect("parts")
        .iter()
        .filter_map(|part| part["part"].as_str())
        .collect();
    assert_eq!(parts, ["poold", "sweeper"], "{}", answer.body);

    host.stop();
    let ports = Ports::open(&host.state_path()).expect("the state file opens");
    let workloads: BTreeMap<String, WorkloadData> = WorkloadStorage::list(&ports)
        .into_iter()
        .map(|row| (row.data.component.0.clone(), row.data))
        .collect();
    assert_eq!(
        workloads.keys().collect::<Vec<_>>(),
        ["poold", "sweeper"],
        "{workloads:?}"
    );
    for workload in workloads.values() {
        assert_eq!(workload.package_kind, PackageKind::Process);
        assert_eq!(workload.shape, ShapeKind::Daemon);
        assert_eq!(workload.isolation, IsolationLevel::None);
        assert_eq!(workload.runtime_id.0 .0, world.runtime_id);
        assert_eq!(
            workload.artifact_digest.0,
            cloudspec::PROCESS_ARTIFACT_DIGEST
        );
        assert_eq!(
            workload.run_as,
            Some(RunAs {
                user: "builder".to_owned()
            })
        );
        assert_eq!(workload.processes.len(), 1, "{:?}", workload.processes);
        assert_eq!(workload.processes[0].role, ProcessRole::Main);
    }

    let poold = &workloads["poold"];
    assert_eq!(
        selector(poold),
        BTreeMap::from([("weft.placement/pool".to_owned(), pool_id.clone())])
    );
    let process = &poold.processes[0];
    assert_eq!(process.command, vec!["poold", "serve", "--slots", "8"]);
    assert_eq!(
        process.environment,
        BTreeMap::from([
            ("POOLD_LOG".to_owned(), "info".to_owned()),
            ("POOLD_SLOTS".to_owned(), "8".to_owned()),
            ("POOLD_VERBOSE".to_owned(), "true".to_owned()),
        ])
    );
    let words = |words: &[&str]| words.iter().map(|w| (*w).to_owned()).collect::<Vec<_>>();
    assert_eq!(
        poold.prestart,
        Some(vec![
            PrestartStep {
                command: words(&["mkdir", "-p", "/srv/pool/work"]),
                privileged: None,
            },
            PrestartStep {
                command: words(&["chown", "builder", "/srv/pool/work"]),
                privileged: Some(true),
            },
        ])
    );
    assert_eq!(
        poold.stop,
        Some(Stop {
            grace: Some("30s".to_owned()),
            kill: Some(KillScope::Mixed),
        })
    );
    assert_eq!(
        poold.restart,
        Some(ProcessRestart {
            policy: RestartMode::OnFailure,
            delay: Some("5s".to_owned()),
            keep_down_on_exit: Some(vec![2, 78]),
        })
    );
    assert_eq!(poold.restart_policy.mode, RestartMode::OnFailure);
    assert_eq!(poold.restart_policy.backoff_initial_seconds, 5);

    let sweeper = &workloads["sweeper"];
    assert_eq!(
        selector(sweeper),
        BTreeMap::from([
            ("weft.placement/host".to_owned(), HOST.to_owned()),
            ("weft.placement/per-pool".to_owned(), pool_id),
        ])
    );
    let process = &sweeper.processes[0];
    assert_eq!(
        process.command,
        vec!["poold", "sweep", "--node", "${instance}"]
    );
    assert_eq!(
        process.environment,
        BTreeMap::from([("POOLD_NODE".to_owned(), "node-${instance}".to_owned())])
    );
    assert_eq!(
        (&sweeper.prestart, &sweeper.stop, &sweeper.restart),
        (&None, &None, &None)
    );
    assert_eq!(sweeper.restart_policy.mode, RestartMode::Never);

    assert_eq!(ComponentWorkloadStorage::list(&ports).len(), 2);
    // One rollout step per part in key order; the first is started with its workload, the
    // second stays `Pending` without one (the apply route starts position 1 only).
    let mut steps: Vec<(i64, Option<String>, Option<String>)> = ReleaseStepStorage::list(&ports)
        .into_iter()
        .map(|row| {
            (
                row.data.position,
                row.data.component.map(|name| name.0),
                row.data.workload_id.map(|id| id.0 .0),
            )
        })
        .collect();
    steps.sort();
    assert_eq!(
        steps,
        vec![
            (
                1,
                Some("poold".to_owned()),
                Some(poold.workload_id.0 .0.clone())
            ),
            (2, Some("sweeper".to_owned()), None),
        ]
    );
}

/// The `workload-config` golden is submitted and planned, and its `Ready` plan applies. What
/// cloudspec maps of it (the text environment and the arguments of `api` and `assistant`)
/// belongs to two parts its coverage refuses as a whole (a service and an agent, kinds weft does
/// not run), so the apply defines no workload, adds no component or step, and the release stays
/// `Planned`.
#[test]
fn the_workload_config_golden_is_planned_and_its_refused_parts_reach_no_workload() {
    let mut host = ControlHost::start();
    let client = host.client();
    let world = ProcessWorld::new(&client);
    let source_id = cloudspec::submit(
        &client,
        &world.caller,
        &world.formation_id,
        &cloudspec::golden("workload-config"),
    );
    let plan_id = cloudspec::plan(
        &client,
        &world.caller,
        &source_id,
        &world.scope_id,
        &world.environment_id,
    );
    cloudspec::ready(&client, &world.caller, &plan_id);
    let answer = cloudspec::apply(&client, &world.caller, &plan_id);
    assert_eq!(answer.status, 202, "{}", answer.body);
    assert_eq!(
        (&answer.body["parts"], &answer.body["links"]),
        (&json!([]), &json!([])),
        "{}",
        answer.body
    );

    host.stop();
    let ports = Ports::open(&host.state_path()).expect("the state file opens");
    let plan = PlanStorage::get(&ports, &PlanId(Uuid(plan_id))).expect("the plan");
    let source = plan
        .data
        .source_id
        .as_ref()
        .expect("the plan names its source");
    assert_eq!(source.0 .0, source_id);
    let kept = DeploymentSourceStorage::get(&ports, source).expect("the source");
    assert_eq!(
        kept.data.source_digest.0,
        "sha256:bb92833358e73bec3e12aea389c0e395f328c37d7f6e42bc42ec811397916a78"
    );
    assert_eq!(WorkloadStorage::list(&ports), Vec::new());
    assert_eq!(ComponentStorage::list(&ports), Vec::new());
    assert_eq!(ReleaseStepStorage::list(&ports), Vec::new());
    let releases = ReleaseStorage::list(&ports);
    assert_eq!(releases.len(), 1, "{releases:?}");
    assert_eq!(releases[0].state, ReleaseState::Planned, "{releases:?}");
}
