//! cloudspec's `process`, `workload-config` and `workstation` goldens (cloudspec 7cc0c24, the pin,
//! `story:cloudspec-goldens-env-process`, moved by `story:cloudspec-goldens-host-paths`,
//! `story:cloudspec-goldens-single-rules`, `story:cloudspec-goldens-stop-rule`,
//! `story:cloudspec-goldens-ports` and `story:cloudspec-goldens-kind-only`, which makes every
//! part one `kind` and no `block`), and the `model-gateway-host` golden (cloudspec 74a1185,
//! `story:cloudspec-pin-2dd4ca8`, `story:local-model-runtime`, `story:binding-environment`), and
//! the `model-gateway-host-secrets` golden (cloudspec 7cc0c24, grants on a part) through the
//! control host: each committed golden is submitted, planned, made `Ready` and applied with
//! the apply route. No network, no cloudspec binary: the goldens are the committed copies of
//! `tests/fixtures/cloudspec/`.

use std::collections::BTreeMap;

use serde_json::json;
use weft_impl::behaviour::{
    ClaimStorage, ComponentStorage, ComponentWorkloadStorage, DeploymentSourceStorage, PlanStorage,
    ReleaseStepStorage, ReleaseStorage, WorkloadStorage,
};
use weft_impl::context::{mint, timestamp};
use weft_impl::{Ports, Row};
use weft_testkit::cloudspec::{self, ProcessWorld};
use weft_testkit::steps::OPERATOR;
use weft_testkit::ControlHost;
use weft_types::claims::ClaimHolder;
use weft_types::deployments::{ReleaseState, ReleaseStepState};
use weft_types::infrastructure::{NodeData, NodeRole, NodeSnapshot, NodeState};
use weft_types::primitives::Uuid;
use weft_types::shared::{CloudId, IsolationLevel, NodeId, NodePoolId, PlanId, ZoneName};
use weft_types::workloads::{
    Check, CheckKind, CheckRole, CpuPriority, EnvironmentFile, KillScope, Limits, PackageKind,
    PrestartStep, ProcessPriority, ProcessRestart, ProcessRole, RestartMode, RunAs, ShapeKind,
    ShapeSettings, Stop, Upgrade, UpgradeKind, WorkloadData,
};

use weft_platform::local::stub::{StubEvent, StubWorkloads};

use crate::cloudspec_apply_args::volumes;
use crate::host_paths::{self, operator};

/// The pool the `process` golden places its scope `node` on.
const POOL: &str = "build";

/// The host the `process` golden places its scope `workstation` on: the name of the seeded node
/// (`story:placement-host-by-name`), which is also its identity here, so the selector names it.
const HOST: &str = "workstation";

/// What the apply resolves the golden's placements against: pool `build`, created with
/// `CreateNodePool` in zone `z1` of the path's cloud, and one node of that pool whose name and
/// identity are `workstation`, seeded `Ready` into the state file (`ProvisionPoolNode` mints the
/// identity; the host placement names the node by its name, the selector records its identity).
/// The pool's identity.
pub(crate) fn seed_placement(host: ControlHost) -> (ControlHost, String) {
    let client = host.client();
    let created = client
        .command(
            "weft.infrastructure.CreateNodePool",
            OPERATOR,
            json!({}),
            weft_testkit::steps::input::node_pool(
                &weft_testkit::steps::cloud_of_zone(&client, "z1"),
                POOL,
            ),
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
                name: HOST.to_owned(),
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

/// The node selector of a `Daemon` workload with each entry's value read as JSON where it is
/// JSON (a parity entry, `weft.parity/<n>`) and as a JSON string otherwise.
pub(crate) fn selector_values(workload: &WorkloadData) -> BTreeMap<String, serde_json::Value> {
    selector(workload)
        .into_iter()
        .map(|(key, text)| {
            let value = if key.starts_with(weft_impl::placement::PARITY) {
                serde_json::from_str(&text).expect("a parity entry is JSON")
            } else {
                serde_json::Value::String(text)
            };
            (key, value)
        })
        .collect()
}

/// A `Ready` check of kind `Command` running `command`, with the defaults of a check that names
/// no timing (first run at once, every 10 s, 1 s each, 3 failures, 1 success).
pub(crate) fn ready_command(command: &[&str]) -> Check {
    Check {
        role: CheckRole::Ready,
        kind: CheckKind::Command,
        port: None,
        path: None,
        command: Some(command.iter().map(|word| (*word).to_owned()).collect()),
        service: None,
        initial_delay_seconds: 0,
        period_seconds: 10,
        timeout_seconds: 1,
        failure_threshold: 3,
        success_threshold: 1,
    }
}

/// One port a workload serves: `(name, tcp, unix, fifo)`.
pub(crate) type Served = (String, Option<i64>, Option<String>, Option<String>);

/// One release step as the `process` golden test reads it: position, component, workload, state
/// and whether it has a start time.
type Step = (i64, Option<String>, Option<String>, ReleaseStepState, bool);

/// The ports `workload` serves, in list order: none for none.
pub(crate) fn served(workload: &WorkloadData) -> Vec<Served> {
    workload
        .ports
        .iter()
        .flatten()
        .map(|port| {
            (
                port.name.clone().unwrap_or_default(),
                port.tcp,
                port.unix.clone(),
                port.fifo.clone(),
            )
        })
        .collect()
}

/// The applied plan of the `process` golden (cloudspec 5aa070f) defines three `Daemon` workloads
/// of package kind `Process`, isolation `None`, run as the deploying user, in key order:
/// - `agentd`, on host `workstation`, its command, environment and host directory naming
///   `${home}` and `${runtime_dir}` (written at instance creation), serving the unix socket
///   `control` and the FIFO `jobs`, with no prestart or restart; since cloudspec 5aa070f
///   (`story:cloudspec-goldens-stop-rule`) with the golden's stop (a grace of `2h`, kill
///   scope `Mixed`); since cloudspec 0319367
///   (`story:cloudspec-goldens-single-rules`) with limits of 2000 millis and 4096 MiB, the CPU
///   priority `Background`, the environment files `/etc/agentd/env` (required) and
///   `${home}/.config/agentd/env` (optional), the reload by `HUP`, the `Ready` check of kind
///   `Command` `agentd status`, and the parity of `rustc_commit` with the nodes of pool `build`
///   (`weft.parity/0`);
/// - `poold`, placed on pool `build` (node selector `weft.placement/pool`), with one `Main`
///   process of the part's command and environment (the number and the Boolean as their text),
///   its prestart step, the stop (10 s, the group killed), the restart, the host directory
///   `/srv/pool/work` and TCP port `ssh` 2222, and the parity of `rustc_commit` with the node
///   `workstation`;
/// - `sweeper`, on host `workstation` once per node of pool `build` (`weft.placement/host` and
///   `weft.placement/per-pool`), its command and environment keeping `${instance}` for the
///   instance to write, with no restart and no parity (a part `per` another scope gets none).
///
/// poold and sweeper name no limits, priority, environment file, upgrade or check, and get none.
///
/// Its two links are recorded on their carriers: the data link `agentd -> poold` (`Push`) on
/// poold's ssh port 2222, `sweeper -> agentd` on agentd's socket `control` (a path: port 0).
/// `poold` is on the border and declares its egress `crates.io:443` as a claim; agentd's egress
/// names the data link and declares nothing.
#[test]
fn the_process_golden_applies_three_placed_daemons_with_their_ports_links_border_and_egress() {
    assert_the_process_golden_applies(&cloudspec::golden("process"));
}

/// The applied plan of `bytes`, the `process` golden, is the one
/// [`the_process_golden_applies_three_placed_daemons_with_their_ports_links_border_and_egress`]
/// names.
fn assert_the_process_golden_applies(bytes: &[u8]) {
    let host = ControlHost::start();
    let world = ProcessWorld::new(&host.client());
    let (mut host, pool_id) = seed_placement(host);
    // The resource class an egress claim is of, as an operator defines it.
    operator(
        &host.client(),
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
    let answer = world.apply(&host.client(), bytes);
    assert_eq!(answer.status, 202, "{}", answer.body);
    let parts: Vec<&str> = answer.body["parts"]
        .as_array()
        .expect("parts")
        .iter()
        .filter_map(|part| part["part"].as_str())
        .collect();
    assert_eq!(parts, ["agentd", "poold", "sweeper"], "{}", answer.body);
    assert_eq!(answer.body["border"], json!(["poold"]), "{}", answer.body);

    host.stop();
    let ports = Ports::open(&host.state_path()).expect("the state file opens");
    let workloads: BTreeMap<String, WorkloadData> = WorkloadStorage::list(&ports)
        .into_iter()
        .map(|row| (row.data.component.0.clone(), row.data))
        .collect();
    assert_eq!(
        workloads.keys().collect::<Vec<_>>(),
        ["agentd", "poold", "sweeper"],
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
                user: "deployer".to_owned()
            })
        );
        assert_eq!(workload.processes.len(), 1, "{:?}", workload.processes);
        assert_eq!(workload.processes[0].role, ProcessRole::Main);
    }

    let agentd = &workloads["agentd"];
    assert_eq!(
        selector_values(agentd),
        BTreeMap::from([
            ("weft.placement/host".to_owned(), json!(HOST)),
            (
                "weft.parity/0".to_owned(),
                json!({"facts": ["rustc_commit"], "peers": [{"pool": pool_id}]})
            ),
        ])
    );
    assert_eq!(
        agentd.limits,
        Some(Limits {
            cpu_millis: Some(2000),
            memory_mib: Some(4096),
            open_files: None,
        })
    );
    assert_eq!(
        agentd.process_priority,
        Some(ProcessPriority {
            cpu: Some(CpuPriority::Background),
        })
    );
    assert_eq!(
        agentd.environment_files,
        Some(vec![
            EnvironmentFile {
                path: "/etc/agentd/env".to_owned(),
                optional: None,
            },
            EnvironmentFile {
                path: "${home}/.config/agentd/env".to_owned(),
                optional: Some(true),
            },
        ])
    );
    assert_eq!(
        agentd.upgrade,
        Some(Upgrade {
            kind: UpgradeKind::Reload,
            signal: Some("HUP".to_owned()),
            new_pid: None,
        })
    );
    assert_eq!(
        agentd.processes[0].checks,
        vec![ready_command(&["agentd", "status"])]
    );
    for name in ["poold", "sweeper"] {
        let workload = &workloads[name];
        assert_eq!(
            (
                &workload.limits,
                &workload.process_priority,
                &workload.environment_files,
                &workload.upgrade,
            ),
            (&None, &None, &None, &None),
            "{name}"
        );
        assert_eq!(workload.processes[0].checks, Vec::new(), "{name}");
    }
    let process = &agentd.processes[0];
    assert_eq!(process.command, vec!["${home}/.local/bin/agentd", "serve"]);
    assert_eq!(
        process.environment,
        BTreeMap::from([(
            "AGENTD_SOCKET".to_owned(),
            "${runtime_dir}/agentd.sock".to_owned()
        )])
    );
    assert_eq!(
        volumes(agentd),
        vec![(
            "${home}/work".to_owned(),
            "same".to_owned(),
            "Rw".to_owned()
        )]
    );
    assert_eq!(
        served(agentd),
        vec![
            (
                "control".to_owned(),
                None,
                Some("${runtime_dir}/agentd/control.sock".to_owned()),
                None
            ),
            (
                "jobs".to_owned(),
                None,
                None,
                Some("${home}/.local/state/agentd/jobs.fifo".to_owned())
            ),
        ]
    );
    assert_eq!((&agentd.prestart, &agentd.restart), (&None, &None));
    assert_eq!(
        agentd.stop,
        Some(Stop {
            grace: Some("2h".to_owned()),
            kill: Some(KillScope::Mixed),
        })
    );

    let poold = &workloads["poold"];
    assert_eq!(
        selector_values(poold),
        BTreeMap::from([
            ("weft.placement/pool".to_owned(), json!(pool_id)),
            (
                "weft.parity/0".to_owned(),
                json!({"facts": ["rustc_commit"], "peers": [{"host": HOST}]})
            ),
        ])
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
        Some(vec![PrestartStep {
            command: words(&["mkdir", "-p", "/srv/pool/work"]),
            privileged: None,
        }])
    );
    assert_eq!(
        poold.stop,
        Some(Stop {
            grace: Some("10s".to_owned()),
            kill: Some(KillScope::Group),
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
    assert_eq!(
        volumes(poold),
        vec![(
            "/srv/pool/work".to_owned(),
            "same".to_owned(),
            "Rw".to_owned()
        )]
    );
    assert_eq!(
        served(poold),
        vec![("ssh".to_owned(), Some(2222), None, None)]
    );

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
    assert_eq!(served(sweeper), Vec::new());

    let components: BTreeMap<String, (String, bool)> = ComponentStorage::list(&ports)
        .into_iter()
        .map(|row| {
            (
                row.data.component_id.0 .0,
                (row.data.name.0, row.data.on_border),
            )
        })
        .collect();
    let mut named: Vec<(String, bool)> = components.values().cloned().collect();
    named.sort();
    assert_eq!(
        named,
        vec![
            ("agentd".to_owned(), false),
            ("poold".to_owned(), true),
            ("sweeper".to_owned(), false),
        ]
    );
    /// caller, target, protocol, port, data, named port.
    type Recorded = (String, String, String, Option<i64>, String, Option<String>);
    let mut links: Vec<Recorded> = weft_impl::links::carried(&ports)
        .into_iter()
        .map(|(row, to_port)| {
            (
                components[&row.data.caller_component_id.0 .0].0.clone(),
                components[&row.data.target_component_id.0 .0].0.clone(),
                format!("{:?}", row.data.protocol),
                row.data.port.map(|port| port.0),
                format!("{:?}", row.data.data),
                to_port,
            )
        })
        .collect();
    links.sort();
    assert_eq!(
        links,
        vec![
            (
                "agentd".to_owned(),
                "poold".to_owned(),
                "Some(Ssh)".to_owned(),
                Some(2222),
                "Some(Push)".to_owned(),
                Some("ssh".to_owned())
            ),
            (
                "sweeper".to_owned(),
                "agentd".to_owned(),
                "None".to_owned(),
                None,
                "None".to_owned(),
                Some("control".to_owned())
            ),
        ]
    );
    let claims = ClaimStorage::list(&ports);
    assert_eq!(claims.len(), 1, "{claims:?}");
    let claim = &claims[0].data;
    assert_eq!(claim.class_name.0, "egress");
    match &claim.holder {
        ClaimHolder::Component(holder) => assert_eq!(holder.identity, poold.identity),
        ClaimHolder::Instance(holder) => panic!("an instance holds the claim: {holder:?}"),
    }
    let allowed: Vec<(String, i64)> = claim
        .egress_allow
        .iter()
        .map(|rule| (rule.host.clone(), rule.port))
        .collect();
    assert_eq!(allowed, vec![("crates.io".to_owned(), 443)]);

    assert_eq!(ComponentWorkloadStorage::list(&ports).len(), 3);
    // One rollout step per part in key order, each naming its workload (`story:release-later-steps`:
    // the row records it, so the ReleaseController starts a later step from it); the first is
    // started, the others stay `Pending` and unstarted (the apply route starts position 1 only,
    // and no node runs agentd's instance, so the first step never completes here).
    let mut steps: Vec<Step> = ReleaseStepStorage::list(&ports)
        .into_iter()
        .map(|row| {
            (
                row.data.position,
                row.data.component.map(|name| name.0),
                row.data.workload_id.map(|id| id.0 .0),
                row.state,
                row.data.started_at.is_some(),
            )
        })
        .collect();
    steps.sort_by_key(|step| step.0);
    assert_eq!(
        steps,
        vec![
            (
                1,
                Some("agentd".to_owned()),
                Some(agentd.workload_id.0 .0.clone()),
                ReleaseStepState::Running,
                true
            ),
            (
                2,
                Some("poold".to_owned()),
                Some(poold.workload_id.0 .0.clone()),
                ReleaseStepState::Pending,
                false
            ),
            (
                3,
                Some("sweeper".to_owned()),
                Some(sweeper.workload_id.0 .0.clone()),
                ReleaseStepState::Pending,
                false
            ),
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
        "sha256:3861ac6ec960e2cafa58f73ee6e2d6e64819a599b63c32d8e9a961d30b1ee0d0"
    );
    assert_eq!(WorkloadStorage::list(&ports), Vec::new());
    assert_eq!(ComponentStorage::list(&ports), Vec::new());
    assert_eq!(ReleaseStepStorage::list(&ports), Vec::new());
    let releases = ReleaseStorage::list(&ports);
    assert_eq!(releases.len(), 1, "{releases:?}");
    assert_eq!(releases[0].state, ReleaseState::Planned, "{releases:?}");
}

/// The `workstation` golden (cloudspec 08fb5d0, `story:cloudspec-goldens-ports`) is submitted,
/// planned, made `Ready` and applied. Its coverage refuses every workload part as a whole
/// (services and agents) and the volume `tree`, and names the fields that need a runtime port
/// weft's target does not serve (`port_not_served`: `images`, `volumes`; `secret-store` too before
/// cloudspec 7cc0c24), each
/// inside one of those parts, and since cloudspec a910c53 the gateway's need on `model_endpoint`
/// whose player the binding does not name (`contract_unbound`). The apply defines no workload and adds no
/// release step, so none of these fields reaches a workload, and the release stays `Planned`. The
/// coverage maps the border entry `border.operator`, so `operator` is the one component, on the
/// border, with no workload.
#[test]
fn the_workstation_golden_applies_and_its_fields_on_ports_weft_does_not_serve_reach_no_workload() {
    let mut host = ControlHost::start();
    let client = host.client();
    let world = ProcessWorld::new(&client);
    let answer = world.apply(&client, &cloudspec::golden("workstation"));
    assert_eq!(answer.status, 202, "{}", answer.body);
    assert_eq!(
        (
            &answer.body["parts"],
            &answer.body["links"],
            &answer.body["claims"],
            &answer.body["border"]
        ),
        (&json!([]), &json!([]), &json!([]), &json!(["operator"])),
        "{}",
        answer.body
    );

    host.stop();
    let ports = Ports::open(&host.state_path()).expect("the state file opens");
    let sources = DeploymentSourceStorage::list(&ports);
    assert_eq!(sources.len(), 1, "{sources:?}");
    assert_eq!(
        sources[0].data.source_digest.0,
        "sha256:f93c1d8441646d6b1a3a9d3910d43e7915d9c0005bc9a776637f61082d3afcfb"
    );
    assert_eq!(WorkloadStorage::list(&ports), Vec::new());
    assert_eq!(ComponentWorkloadStorage::list(&ports), Vec::new());
    assert_eq!(ReleaseStepStorage::list(&ports), Vec::new());
    let components: Vec<(String, bool)> = ComponentStorage::list(&ports)
        .into_iter()
        .map(|row| (row.data.name.0, row.data.on_border))
        .collect();
    assert_eq!(components, vec![("operator".to_owned(), true)]);
    let releases = ReleaseStorage::list(&ports);
    assert_eq!(releases.len(), 1, "{releases:?}");
    assert_eq!(releases[0].state, ReleaseState::Planned, "{releases:?}");
}

/// The `model-gateway-host` golden (cloudspec 74a1185, binding `model-gateway-host-a`) is
/// submitted, planned, made `Ready` and applied. Its three process parts become three `Daemon`
/// workloads of package kind `Process`, isolation `None`, run as the deploying user on host
/// `workstation`, each with one `Main` process running the command the binding names, the
/// environment and the environment files of its part: `gateway` runs `/usr/bin/true --listen
/// 127.0.0.1:8400` and reads `${home}/.config/model-gateway/credentials.env` (named by the
/// architecture), `local-models` runs `/usr/bin/true --listen 127.0.0.1:8402` with `MODELS_DIR`
/// (named by the binding) and reads no file, `pool` runs `/usr/bin/true --listen 127.0.0.1:8401`
/// and reads `/etc/example/pool.env` (named by the binding). Each serves its TCP port on loopback; the gateway's egress
/// `models.provider.example:443` is its egress claim, and the only one: the optional GPU of
/// `local-models` is no claim (cloudspec maps it to the node's own device inventory).
#[test]
fn the_model_gateway_host_golden_applies_gateway_local_models_and_pool_with_the_commands_of_its_binding(
) {
    let host = ControlHost::start();
    let world = ProcessWorld::new(&host.client());
    let (mut host, _pool_id) = seed_placement(host);
    operator(
        &host.client(),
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
    let answer = world.apply(&host.client(), &cloudspec::golden("model-gateway-host"));
    assert_eq!(answer.status, 202, "{}", answer.body);
    let parts: Vec<&str> = answer.body["parts"]
        .as_array()
        .expect("parts")
        .iter()
        .filter_map(|part| part["part"].as_str())
        .collect();
    assert_eq!(
        parts,
        ["gateway", "local-models", "pool"],
        "{}",
        answer.body
    );

    host.stop();
    let ports = Ports::open(&host.state_path()).expect("the state file opens");
    let workloads: BTreeMap<String, WorkloadData> = WorkloadStorage::list(&ports)
        .into_iter()
        .map(|row| (row.data.component.0.clone(), row.data))
        .collect();
    assert_eq!(
        workloads.keys().collect::<Vec<_>>(),
        ["gateway", "local-models", "pool"],
        "{workloads:?}"
    );
    let words = |words: &[&str]| words.iter().map(|w| (*w).to_owned()).collect::<Vec<_>>();
    let file = |path: &str| EnvironmentFile {
        path: path.to_owned(),
        optional: None,
    };
    let none = BTreeMap::new;
    for (name, command, environment, environment_files, port, tcp) in [
        (
            "gateway",
            words(&["/usr/bin/true", "--listen", "127.0.0.1:8400"]),
            none(),
            Some(vec![file("${home}/.config/model-gateway/credentials.env")]),
            "models",
            8400,
        ),
        (
            "local-models",
            words(&["/usr/bin/true", "--listen", "127.0.0.1:8402"]),
            BTreeMap::from([("MODELS_DIR".to_owned(), "/srv/example/models".to_owned())]),
            None,
            "models",
            8402,
        ),
        (
            "pool",
            words(&["/usr/bin/true", "--listen", "127.0.0.1:8401"]),
            none(),
            Some(vec![file("/etc/example/pool.env")]),
            "sessions",
            8401,
        ),
    ] {
        let workload = &workloads[name];
        assert_eq!(workload.package_kind, PackageKind::Process, "{name}");
        assert_eq!(workload.shape, ShapeKind::Daemon, "{name}");
        assert_eq!(workload.isolation, IsolationLevel::None, "{name}");
        assert_eq!(
            workload.run_as,
            Some(RunAs {
                user: "deployer".to_owned()
            }),
            "{name}"
        );
        assert_eq!(
            selector(workload),
            BTreeMap::from([("weft.placement/host".to_owned(), HOST.to_owned())]),
            "{name}"
        );
        assert_eq!(
            workload.processes.len(),
            1,
            "{name}: {:?}",
            workload.processes
        );
        assert_eq!(workload.processes[0].role, ProcessRole::Main, "{name}");
        assert_eq!(workload.processes[0].command, command, "{name}");
        assert_eq!(workload.processes[0].environment, environment, "{name}");
        assert_eq!(workload.environment_files, environment_files, "{name}");
        assert_eq!(
            served(workload),
            vec![(port.to_owned(), Some(tcp), None, None)],
            "{name}"
        );
    }
    let claims = ClaimStorage::list(&ports);
    assert_eq!(claims.len(), 1, "{claims:?}");
    let claim = &claims[0].data;
    assert_eq!(claim.class_name.0, "egress");
    match &claim.holder {
        ClaimHolder::Component(holder) => {
            assert_eq!(holder.identity, workloads["gateway"].identity);
        }
        ClaimHolder::Instance(holder) => panic!("an instance holds the claim: {holder:?}"),
    }
    let allowed: Vec<(String, i64)> = claim
        .egress_allow
        .iter()
        .map(|rule| (rule.host.clone(), rule.port))
        .collect();
    assert_eq!(allowed, vec![("models.provider.example".to_owned(), 443)]);
}

/// `story:cloudspec-pin-7cc0c24`, Acceptance 3: the `model-gateway-host-secrets` golden (cloudspec
/// 7cc0c24: `generate weft` writes each variable of a host process from a secret as a grant on its
/// part) is applied in the platform's own scope. Before its secrets exist the apply is refused
/// `GrantSecretMissing` and runs no command; with both made as `Platform` secrets (no value), the
/// apply grants each secret the golden's part `gateway` names to the gateway's workload identity,
/// as the golden writes it (secret, mode, target, pin), and nothing to another part: the grants
/// are read from the submission, not sent by a script.
#[test]
fn the_secrets_golden_grants_the_secrets_of_its_gateway_part_from_the_submission() {
    let host = ControlHost::start_with(&["--secret-store", "{dir}/secrets"]);
    let world = ProcessWorld::new_platform(&host.client());
    let (host, _pool_id) = seed_placement(host);
    let client = host.client();
    operator(
        &client,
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
    let bytes = cloudspec::golden("model-gateway-host-secrets");
    let golden: serde_json::Value = serde_json::from_slice(&bytes).expect("JSON");
    let wanted: Vec<serde_json::Value> = golden["architecture"]["parts"]["gateway"]["grants"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(wanted.len(), 2, "the golden's gateway names two grants");
    for (key, part) in golden["architecture"]["parts"].as_object().expect("parts") {
        assert!(
            key == "gateway" || part.get("grants").is_none(),
            "parts.{key} names grants"
        );
    }

    let refused = world.apply(&client, &bytes);
    assert_eq!(refused.status, 422, "{}", refused.body);
    assert_eq!(
        refused.body,
        json!({"refusal": "GrantSecretMissing", "part": "gateway", "secret": "model-credential-a"})
    );

    let backends = client
        .view("weft.secrets.SecretBackends", &[])
        .expect("the control host answers");
    let backend_id = backends.body["rows"][0]["backend_id"].clone();
    for grant in &wanted {
        let created = client
            .command(
                "weft.secrets.CreateSecret",
                "weft.actors.AccountAdmin",
                world.caller.clone(),
                json!({"scope_id": world.scope_id, "scope": "Platform", "path": null, "name": grant["secret"], "backend_id": backend_id}),
            )
            .expect("the control host answers");
        assert_eq!(created.body["outcome"], "created", "{}", created.body);
    }

    let applied = world.apply(&client, &bytes);
    assert_eq!(applied.status, 202, "{}", applied.body);
    let identity = format!(
        "{}/{}/{}/gateway",
        world.scope_id, world.formation_id, world.environment_id
    );
    let answered: Vec<(String, String, String)> = applied.body["grants"]
        .as_array()
        .expect("grants")
        .iter()
        .map(|g| {
            (
                g["part"].as_str().unwrap_or_default().to_owned(),
                g["secret"].as_str().unwrap_or_default().to_owned(),
                g["target"].as_str().unwrap_or_default().to_owned(),
            )
        })
        .collect();
    let from_golden: Vec<(String, String, String)> = wanted
        .iter()
        .map(|g| {
            (
                "gateway".to_owned(),
                g["secret"].as_str().unwrap_or_default().to_owned(),
                g["target"].as_str().unwrap_or_default().to_owned(),
            )
        })
        .collect();
    assert_eq!(answered, from_golden, "{}", applied.body);

    let secrets = client
        .view("weft.secrets.Secrets", &[("scope_id", &world.scope_id)])
        .expect("the control host answers");
    for grant in &wanted {
        let secret_id = secrets.body["rows"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|row| row["name"] == grant["secret"] && row["scope"] == "Platform")
            .and_then(|row| row["secret_id"].as_str())
            .unwrap_or_else(|| panic!("no secret {} in {}", grant["secret"], secrets.body))
            .to_owned();
        let rows = client
            .view("weft.secrets.SecretGrants", &[("secret_id", &secret_id)])
            .expect("the control host answers")
            .body["rows"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert_eq!(rows.len(), 1, "{rows:?}");
        let row = &rows[0];
        assert_eq!(
            (&row["identity"], &row["mode"], &row["target"], &row["pin"]),
            (
                &json!(identity),
                &grant["mode"],
                &grant["target"],
                &grant["pin"]
            ),
            "{row}"
        );
        let answered_id = applied.body["grants"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|g| g["secret"] == grant["secret"])
            .map(|g| g["grant_id"].clone());
        assert_eq!(
            answered_id,
            Some(row["grant_id"].clone()),
            "{}",
            applied.body
        );
    }
}

/// `story:cloudspec-pin-48a2311`, Acceptance 4: each grant of the `model-gateway-host-secrets`
/// golden names a key (cloudspec 48a2311: the variable's name). With `model-credential-b` holding
/// only the key `value`, the apply answers `422` `{"refusal": "KeyNotInVersion", "part",
/// "secret", "key"}` naming the part `gateway` and that secret, and writes no grant; once each
/// secret's latest version holds the key its grant names, the apply grants every grant of the
/// golden, each stored grant naming the golden's key.
#[test]
fn the_secrets_golden_grants_each_key_its_grants_name_and_refuses_a_secret_lacking_one() {
    use crate::secret_grant_keys::{add_version, create_secret};
    use weft_impl::behaviour::SecretGrantStorage;

    let host = ControlHost::start_with(&["--secret-store", "{dir}/secrets"]);
    let world = ProcessWorld::new_platform(&host.client());
    let (mut host, _pool_id) = seed_placement(host);
    let client = host.client();
    operator(
        &client,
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
    let bytes = cloudspec::golden("model-gateway-host-secrets");
    let golden: serde_json::Value = serde_json::from_slice(&bytes).expect("JSON");
    let wanted: Vec<(String, String, String)> = golden["architecture"]["parts"]["gateway"]
        ["grants"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|g| {
            let text = |field: &str| g[field].as_str().unwrap_or_default().to_owned();
            (text("secret"), text("key"), text("target"))
        })
        .collect();
    assert_eq!(
        wanted,
        [
            (
                "model-credential-a".to_owned(),
                "MODEL_CREDENTIAL_A".to_owned(),
                "MODEL_CREDENTIAL_A".to_owned()
            ),
            (
                "model-credential-b".to_owned(),
                "MODEL_CREDENTIAL_B".to_owned(),
                "MODEL_CREDENTIAL_B".to_owned()
            ),
        ]
    );
    let ids: Vec<String> = wanted
        .iter()
        .map(|(secret, _, _)| create_secret(&client, &world, "Platform", secret))
        .collect();
    add_version(&client, &world, &ids[0], &wanted[0].1);
    add_version(&client, &world, &ids[1], "value");

    let refused = world.apply(&client, &bytes);
    assert_eq!(refused.status, 422, "{}", refused.body);
    assert_eq!(
        refused.body,
        json!({"refusal": "KeyNotInVersion", "part": "gateway", "secret": "model-credential-b", "key": "MODEL_CREDENTIAL_B"})
    );
    let grants = client
        .view("weft.secrets.SecretGrants", &[("secret_id", &ids[0])])
        .expect("the control host answers");
    assert_eq!(grants.body["rows"], json!([]), "{}", grants.body);

    add_version(&client, &world, &ids[1], &wanted[1].1);
    let applied = world.apply(&client, &bytes);
    assert_eq!(applied.status, 202, "{}", applied.body);
    let answered: Vec<(String, String, String)> = applied.body["grants"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|g| {
            let text = |field: &str| g[field].as_str().unwrap_or_default().to_owned();
            (text("secret"), text("key"), text("target"))
        })
        .collect();
    assert_eq!(answered, wanted, "{}", applied.body);
    host.stop();
    let ports = Ports::open(&host.state_path()).expect("the state file opens");
    let mut stored: Vec<(String, String, String)> = SecretGrantStorage::list(&ports)
        .into_iter()
        .map(|row| {
            let secret = if row.data.secret_id.0 .0 == ids[0] {
                &wanted[0].0
            } else {
                &wanted[1].0
            };
            (secret.clone(), row.data.key.0, row.data.target.0)
        })
        .collect();
    stored.sort();
    assert_eq!(stored, wanted);
}

/// `story:binding-environment`: the `model-gateway-host` golden's binding gives `local-models` the
/// variable `MODELS_DIR` (`programs.local-models.environment`, coverage `source: binding`).
/// Applied on a node of the hosts pool whose session reports a deployer, the instance of
/// `local-models` carries it in its process's environment as the control host records it, and the
/// node agent hands it to the `workloads` port (the in-memory stub here, substrate on a host) in
/// the start's environment. The golden's scope `workstation` is placed on that node by its
/// identity; nothing else of the golden changes.
#[test]
fn a_variable_the_binding_gives_local_models_reaches_its_started_process() {
    let golden: serde_json::Value =
        serde_json::from_slice(&cloudspec::golden("model-gateway-host")).expect("JSON");
    let from_binding = golden["coverage"]["steps"]
        .as_array()
        .and_then(|steps| steps.last())
        .and_then(|step| step["entries"].as_array())
        .into_iter()
        .flatten()
        .any(|entry| {
            entry["object"] == "parts.local-models.environment.MODELS_DIR"
                && entry["source"] == "binding"
        });
    assert!(
        from_binding,
        "the golden's coverage marks no MODELS_DIR from the binding"
    );

    let dir = weft_testkit::TempDir::new();
    let (deployer, _home) = host_paths::deployer(dir.path());
    let w = host_paths::World::new();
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
    let node = w.node(&w.hosts, &deployer);
    let mut doc = golden;
    doc["architecture"]["parts"]["workstation"]["placement"]["host"] = json!(w.name_of(&node));
    doc["digests"]["architecture"] = json!(weft_cloudspec::digest(
        weft_cloudspec::canonical(&doc["architecture"]).as_bytes()
    ));
    let bytes = serde_json::to_vec_pretty(&doc).expect("a JSON value writes");
    let answer = w.process.apply(&w.client, &bytes);
    assert_eq!(answer.status, 202, "{}", answer.body);
    let local_models = host_paths::workload_of(&answer.body, "local-models");

    let stub: &'static StubWorkloads = Box::leak(Box::new(StubWorkloads::new()));
    let report = dir.path().join("report.jsonl");
    host_paths::follow(&w, &node, stub, &report);
    let started = || {
        stub.events()
            .into_iter()
            .filter_map(|event| match event {
                StubEvent::Started { spec, .. } => Some(*spec),
                _ => None,
            })
            .find(|spec| spec.argv.last().map(String::as_str) == Some("127.0.0.1:8402"))
    };
    host_paths::wait_until(
        "the local-models process was not started",
        || {
            format!(
                "{:?} {:?} {:?}",
                w.instances_of(&local_models),
                stub.events(),
                host_paths::lines(&report)
            )
        },
        || started().is_some(),
    );
    let instances = w.instances_of(&local_models);
    assert_eq!(instances.len(), 1, "{instances:?}");
    assert_eq!(
        instances[0]["processes"][0]["environment"]["MODELS_DIR"],
        json!("/srv/example/models"),
        "{instances:?}"
    );
    let spec = started().expect("the local-models start");
    assert_eq!(
        spec.argv,
        ["/usr/bin/true", "--listen", "127.0.0.1:8402"],
        "{spec:?}"
    );
    assert_eq!(
        spec.env.get("MODELS_DIR").map(String::as_str),
        Some("/srv/example/models"),
        "{spec:?}"
    );
}
