//! The node agent starts each instance through the `workloads` adapter of its isolation level,
//! and a workload spec names its image (`story:node-workloads-by-isolation`).
//!
//! Each case seeds a control host of the test build with a `Ready` node (isolation `None` and
//! `Container`) whose session is open, one workload of package kind `Image` at isolation
//! `Container`, its artifact, and one `Scheduled` instance of it on the node with an `Active`
//! assignment. The node agent's follower runs in this test process with an in-memory adapter of
//! the `workloads` port for `None` (standing for the host-process one), and in the first case a
//! second one for `Container`; its `exec` port counts its calls. Nothing runs on the host.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use time::OffsetDateTime;
use weft_agent::follow::Follower;
use weft_agent::report::Report;
use weft_client::{Client, Expect};
use weft_impl::context::{mint, timestamp};
use weft_impl::Row;
use weft_platform::local::stub::{StubEvent, StubWorkloads};
use weft_platform::node::{
    Exec, ExecError, ExecState, Exited, IsolationLevel as PortIsolation, Process, WorkloadSpec,
    Workloads,
};
use weft_platform::Refusal;
use weft_testkit::ControlHost;
use weft_types::artifacts::{ArtifactData, ArtifactKind, ArtifactSnapshot, ArtifactState};
use weft_types::infrastructure::{NodeData, NodeRole, NodeSnapshot, NodeState};
use weft_types::inventory::{NodeCapacityData, NodeCapacitySnapshot, NodeCapacityState};
use weft_types::nodes::{
    AssignmentData, AssignmentSnapshot, AssignmentState, DesiredState, NodeSessionData,
    NodeSessionSnapshot, NodeSessionState,
};
use weft_types::primitives::Uuid;
use weft_types::shared::{
    ArtifactDigest, AssignmentId, CloudId, ComponentName, InstanceId, IsolationFacts,
    IsolationLevel, NodeCapacityId, NodeId, NodeSessionId, PlacementDecisionId, PriorityClassName,
    ProcessName, ResourceAmount, ResourceClassName, RuntimeId, ScopeId, WorkloadId,
    WorkloadIdentity, ZoneName,
};
use weft_types::workloads::{
    DesiredRun, InstanceData, InstanceHealth, InstanceSnapshot, InstanceState, PackageKind,
    Process as SpecProcess, ProcessRole, RestartMode, RestartPolicy, ServiceSettings, ShapeKind,
    ShapeSettings, WorkloadData, WorkloadSnapshot, WorkloadState,
};

/// How long a case waits for the follower.
const LIMIT: Duration = Duration::from_secs(20);

/// The time between two passes of the follower.
const PASS: Duration = Duration::from_millis(20);

/// The digest of the workload's image.
const DIGEST: &str = "sha256:4f1d6a3b0c2e5f7a9b8c1d0e3f2a4b6c8d7e9f0a1b3c5d4e6f8a7b9c0d2e1f3a";

/// The command of the workload's one process.
const COMMAND: [&str; 2] = ["/srv/app/bin/serve", "--port=8080"];

/// What the seed made: the node, the instance and its assignment.
struct Placed {
    node_id: String,
    instance_id: String,
    assignment_id: String,
}

/// An `exec` port that counts its calls and runs nothing.
#[derive(Default)]
struct CountingExec {
    calls: AtomicUsize,
}

impl CountingExec {
    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

impl Exec for CountingExec {
    fn run(&self, _: &Process, _: &mut dyn FnMut(ExecState)) -> Result<Exited, ExecError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Err(Refusal::NotServed {
            operation: "exec in a workloads-by-isolation test".to_owned(),
        }
        .into())
    }
}

/// The seeded state: a `Ready` node of levels `None` and `Container` with an open session and
/// 4 cpu, the `Image` artifact of [`DIGEST`], a `Service` workload of package kind `Image` at
/// isolation `Container` with one `Main` process, and one `Scheduled` instance of it on the node
/// at `Container` with an `Active` assignment.
fn seed() -> (Vec<Row>, Placed) {
    let now = timestamp(OffsetDateTime::now_utc());
    let placed = Placed {
        node_id: mint(),
        instance_id: mint(),
        assignment_id: mint(),
    };
    let node_id = NodeId(Uuid(placed.node_id.clone()));
    let instance_id = InstanceId(Uuid(placed.instance_id.clone()));
    let session_id = NodeSessionId(Uuid(mint()));
    let scope_id = ScopeId(Uuid(mint()));
    let artifact_digest = ArtifactDigest(DIGEST.to_owned());
    let workload = WorkloadData {
        workload_id: WorkloadId(Uuid(mint())),
        scope_id: scope_id.clone(),
        identity: WorkloadIdentity(format!("{}/app", scope_id.0 .0)),
        component: ComponentName("app".to_owned()),
        package_kind: PackageKind::Image,
        artifact_digest: artifact_digest.clone(),
        runtime_id: RuntimeId(Uuid(mint())),
        isolation: IsolationLevel::Container,
        run_as: None,
        upgrade: None,
        volumes: None,
        ports: None,
        limits: None,
        process_priority: None,
        stop: None,
        prestart: None,
        restart: None,
        environment_files: None,
        environment: None,
        args: None,
        secret_files: None,
        scratch: None,
        spread: None,
        node: None,
        tolerations: None,
        network: None,
        shape: ShapeKind::Service,
        settings: ShapeSettings::Service(ServiceSettings { stateful: false }),
        claims: Vec::new(),
        processes: vec![SpecProcess {
            name: ProcessName("main".to_owned()),
            role: ProcessRole::Main,
            artifact_digest: None,
            command: COMMAND.map(str::to_owned).to_vec(),
            environment: BTreeMap::new(),
            checks: Vec::new(),
        }],
        restart_policy: RestartPolicy {
            mode: RestartMode::Always,
            backoff_initial_seconds: 1,
            backoff_max_seconds: 60,
            backoff_limit: 1,
            backoff_window_seconds: 600,
        },
        priority: PriorityClassName("default".to_owned()),
    };
    let rows = vec![
        Row::Artifact(ArtifactSnapshot {
            state: ArtifactState::Registered,
            data: ArtifactData {
                artifact_digest: artifact_digest.clone(),
                scope_id: scope_id.clone(),
                kind: ArtifactKind::Image,
                size_bytes: 1,
                signature: "unsigned".to_owned(),
                signer_key_id: "none".to_owned(),
                built_from: None,
            },
        }),
        Row::Workload(WorkloadSnapshot {
            state: WorkloadState::Defined,
            data: workload.clone(),
        }),
        Row::Node(NodeSnapshot {
            state: NodeState::Ready,
            data: NodeData {
                node_id: node_id.clone(),
                cloud_id: CloudId(Uuid(mint())),
                name: placed.node_id.clone(),
                zone: ZoneName("z1".to_owned()),
                node_pool_id: None,
                role: NodeRole::Worker,
                join_token_expires_at: now.clone(),
                join_token_used: true,
                isolation_facts: Some(IsolationFacts {
                    kvm_present: false,
                    cgroups_delegated: true,
                    egress_denied: true,
                    gpu_passthrough: false,
                    levels: vec![IsolationLevel::None, IsolationLevel::Container],
                }),
                observed_at: Some(now.clone()),
            },
        }),
        Row::NodeCapacity(NodeCapacitySnapshot {
            state: NodeCapacityState::Reported,
            data: NodeCapacityData {
                capacity_id: NodeCapacityId(Uuid(mint())),
                node_id: node_id.clone(),
                capacity: vec![ResourceAmount {
                    resource_class: ResourceClassName("cpu".to_owned()),
                    amount: 4,
                }],
                observed_at: now.clone(),
            },
        }),
        Row::NodeSession(NodeSessionSnapshot {
            state: NodeSessionState::Open,
            data: NodeSessionData {
                session_id: session_id.clone(),
                node_id: node_id.clone(),
                agent_version: "0.1.0".to_owned(),
                opened_at: now.clone(),
                last_seen_at: now.clone(),
                ended_at: None,
                end_reason: None,
                facts: None,
                deployer: None,
            },
        }),
        Row::Instance(InstanceSnapshot {
            state: InstanceState::Scheduled,
            data: InstanceData {
                instance_id: instance_id.clone(),
                workload_id: workload.workload_id.clone(),
                scope_id,
                artifact_digest,
                minimum_isolation: IsolationLevel::Container,
                isolation: Some(IsolationLevel::Container),
                node_id: Some(node_id.clone()),
                job_id: None,
                task_index: None,
                invocation_id: None,
                box_id: None,
                session_id: None,
                replica_index: None,
                service_id: None,
                replica_counted_out: false,
                warm_pool_id: None,
                scope_node_id: None,
                restored_from: None,
                desired: DesiredRun::Run,
                ready: false,
                health: InstanceHealth::Unknown,
                processes: workload.processes.clone(),
                restart_policy: workload.restart_policy.clone(),
                run_as: None,
                volumes: None,
                ports: None,
                environment_files: None,
                port_observations: None,
                restarts: 0,
                restarts_in_window: 0,
                backoff_seconds: None,
                exit_code: None,
                failure_reason: None,
                eviction_reason: None,
            },
        }),
        Row::Assignment(AssignmentSnapshot {
            state: AssignmentState::Active,
            data: AssignmentData {
                assignment_id: AssignmentId(Uuid(placed.assignment_id.clone())),
                instance_id,
                node_id,
                session_id,
                placement_decision_id: PlacementDecisionId(Uuid(mint())),
                min_isolation: IsolationLevel::Container,
                desired: DesiredState::Run,
                snapshot_id: None,
                assigned_at: now.clone(),
                lease_renewed_at: now,
                ended_at: None,
            },
        }),
    ];
    (rows, placed)
}

/// A report file of this test process named `name`, absent.
fn report_path(name: &str) -> PathBuf {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "workloads-by-isolation-{name}-{}.jsonl",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&path);
    path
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

/// The report lines of `instance_id` that hold `member`.
fn with(path: &Path, instance_id: &str, member: &str) -> Vec<Value> {
    lines(path)
        .into_iter()
        .filter(|line| line["instance_id"] == json!(instance_id) && !line[member].is_null())
        .collect()
}

/// The highest pass the report file at `path` names as ended.
fn last_pass(path: &Path) -> u64 {
    lines(path)
        .iter()
        .filter(|line| line.as_object().is_some_and(|line| line.len() == 1))
        .filter_map(|line| line["pass"].as_u64())
        .max()
        .unwrap_or(0)
}

/// Waits until `done` holds, at most [`LIMIT`]; `state` says what there was.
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
    client.view("weft.workloads.Instances", &[]).ok_body(200)["rows"]
        .as_array()
        .expect("rows")
        .iter()
        .find(|row| row["instance_id"] == json!(instance_id))
        .map_or(Value::Null, |row| row["state"].clone())
}

/// The specs `stub` was started with.
fn starts(stub: &StubWorkloads) -> Vec<WorkloadSpec> {
    stub.events()
        .into_iter()
        .filter_map(|event| match event {
            StubEvent::Started { spec, .. } => Some(*spec),
            _ => None,
        })
        .collect()
}

/// Runs the follower of `node_id` on the control host `host` on a thread of its own, with `host`
/// as its adapter of `None`, `container` (when given) as its adapter of `Container`, and `exec`
/// as its `exec` port, writing its report to `report`.
fn follow(
    host: &ControlHost,
    node_id: &str,
    none: &'static StubWorkloads,
    container: Option<&'static StubWorkloads>,
    exec: &'static CountingExec,
    report: &Path,
) {
    let client: &'static Client = Box::leak(Box::new(Client::new(host.address())));
    let node_id: &'static str = Box::leak(node_id.to_owned().into_boxed_str());
    let open: &'static Mutex<Report> = Box::leak(Box::new(Mutex::new(
        Report::open(report).expect("the report file opens"),
    )));
    std::thread::spawn(move || {
        let none: &'static (dyn Workloads + Sync) = none;
        let mut follower = Follower::new(client, node_id, exec, open)
            .pacing(PASS, 4)
            .workloads_at(PortIsolation::None, none);
        if let Some(container) = container {
            let container: &'static (dyn Workloads + Sync) = container;
            follower = follower.workloads_at(PortIsolation::Container, container);
        }
        follower.follow()
    });
}

/// Acceptance 1: with an adapter of `Container` beside the one of `None`, the instance of the
/// `Container` workload of package kind `Image` starts through the `Container` adapter: it got
/// one start, whose spec names the instance's digest as its image, at isolation `Container`, and
/// the instance reads `Running`. The adapter of `None` got nothing, nor did the `exec` port.
#[test]
fn an_image_instance_at_container_starts_through_the_container_adapter_naming_its_digest() {
    let (rows, placed) = seed();
    let host = ControlHost::start_seeded(rows);
    let client = host.client();
    let none: &'static StubWorkloads = Box::leak(Box::new(StubWorkloads::new()));
    let container: &'static StubWorkloads = Box::leak(Box::new(StubWorkloads::new()));
    let exec: &'static CountingExec = Box::leak(Box::default());
    let report = report_path("container");
    follow(&host, &placed.node_id, none, Some(container), exec, &report);

    wait_until(
        "the instance does not read Running",
        || {
            format!(
                "{} {:?} {:?}",
                state(&client, &placed.instance_id),
                container.events(),
                lines(&report)
            )
        },
        || state(&client, &placed.instance_id) == json!("Running"),
    );
    let started = starts(container);
    assert_eq!(started.len(), 1, "{:?}", container.events());
    assert_eq!(
        started[0].image.as_deref(),
        Some(DIGEST),
        "{:?}",
        started[0]
    );
    assert_eq!(started[0].isolation, Some(PortIsolation::Container));
    assert_eq!(started[0].argv, COMMAND.map(str::to_owned).to_vec());
    let keys: Vec<_> = container
        .events()
        .into_iter()
        .filter_map(|event| match event {
            StubEvent::Started { key, .. } => Some(key),
            _ => None,
        })
        .collect();
    assert_eq!(keys[0].assignment, placed.assignment_id);
    assert_eq!(none.events(), Vec::new(), "the adapter of None was reached");
    assert_eq!(exec.calls(), 0, "an image instance reached the exec port");
}

/// Acceptance 2: with only the adapter of `None`, the same instance is refused: one report line
/// `not-served` with the field `isolation`, no exec through the `exec` port and no start in the
/// adapter of `None`, also two passes later.
#[test]
fn an_image_instance_at_a_level_without_an_adapter_is_refused_not_served_by_isolation() {
    let (rows, placed) = seed();
    let host = ControlHost::start_seeded(rows);
    let none: &'static StubWorkloads = Box::leak(Box::new(StubWorkloads::new()));
    let exec: &'static CountingExec = Box::leak(Box::default());
    let report = report_path("no-container");
    follow(&host, &placed.node_id, none, None, exec, &report);

    wait_until(
        "no refusal line",
        || format!("{:?}", lines(&report)),
        || !with(&report, &placed.instance_id, "refusal").is_empty(),
    );
    let refused_in = last_pass(&report);
    wait_until(
        "the follower ran no two more passes",
        || format!("{:?}", lines(&report)),
        || last_pass(&report) >= refused_in + 2,
    );
    assert_eq!(
        with(&report, &placed.instance_id, "refusal"),
        vec![json!({
            "instance_id": placed.instance_id,
            "refusal": "not-served",
            "field": "isolation",
        })]
    );
    assert_eq!(exec.calls(), 0, "an image instance reached the exec port");
    assert_eq!(none.events(), Vec::new(), "the adapter of None was reached");
}
