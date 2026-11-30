//! The node agent prepares each instance's artifact through the `images` port before it records
//! it verified, and records a rejected artifact `RecordArtifactRejected`
//! (`story:ports-node-images-local`).
//!
//! Each case seeds a control host of the test build with a `Ready` node (isolation `None`) whose
//! session is open, one workload of the case's package kind, its artifact of digest [`DIGEST`],
//! and one `Scheduled` instance of it on the node with an `Active` assignment. The node agent's
//! follower runs in this test process with a fake adapter of the `images` port that records every
//! call and serves kind `Snippet` only, and an `exec` port that refuses every run: nothing runs on
//! the host.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use time::OffsetDateTime;
use weft_agent::follow::Follower;
use weft_agent::report::Report;
use weft_client::{Client, Expect};
use weft_impl::context::{mint, timestamp};
use weft_impl::Row;
use weft_platform::node::{
    Exec, ExecError, ExecState, Exited, ImageRefusal, Images, Process, RootRef, SNIPPET,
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

/// The digest D of the instance's artifact.
const DIGEST: &str = "sha256:9c1e4b7a2d5f8e0b3a6c9d2f5e8b1a4c7d0e3f6a9b2c5d8e1f4a7b0c3d6e9f2a";

/// The digest the fake finds for the bytes of D when it answers `DigestMismatch`.
const OTHER: &str = "sha256:0000000000000000000000000000000000000000000000000000000000000000";

/// The verify command the agent must not send for a rejected artifact.
const VERIFIED: &str = "weft.workloads.RecordArtifactVerified";

/// The command that records a rejected artifact.
const REJECTED: &str = "weft.workloads.RecordArtifactRejected";

/// What the seed made: the node and the instance.
struct Placed {
    node_id: String,
    instance_id: String,
}

/// One call the fake `images` port got.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Call {
    /// A `prepare`, with the instance's `state` the fake read inside it.
    Prepare {
        digest: String,
        kind: String,
        state: Value,
    },
    Release(RootRef),
    Observe(String),
}

/// A fake adapter of the `images` port that serves kind `Snippet` only and records every call.
/// Inside each `prepare` it reads the instance's row on the control host. With `mismatch`, a
/// `prepare` of a kind it serves answers `DigestMismatch`.
struct FakeImages {
    client: Client,
    instance_id: String,
    mismatch: bool,
    calls: Mutex<Vec<Call>>,
}

impl FakeImages {
    fn new(host: &ControlHost, instance_id: &str, mismatch: bool) -> Self {
        Self {
            client: host.client(),
            instance_id: instance_id.to_owned(),
            mismatch,
            calls: Mutex::new(Vec::new()),
        }
    }

    fn calls(&self) -> Vec<Call> {
        lock(&self.calls).clone()
    }
}

impl Images for FakeImages {
    fn prepare(&self, digest: &str, kind: &str) -> Result<RootRef, ImageRefusal> {
        let state = state(&self.client, &self.instance_id);
        lock(&self.calls).push(Call::Prepare {
            digest: digest.to_owned(),
            kind: kind.to_owned(),
            state,
        });
        if kind != SNIPPET {
            return Err(ImageRefusal::KindNotServed {
                kind: kind.to_owned(),
            });
        }
        if self.mismatch {
            return Err(ImageRefusal::DigestMismatch {
                digest: digest.to_owned(),
                found: OTHER.to_owned(),
            });
        }
        Ok(RootRef(format!("fake:{digest}")))
    }

    fn release(&self, root: &RootRef) -> Result<(), ImageRefusal> {
        lock(&self.calls).push(Call::Release(root.clone()));
        Ok(())
    }

    fn observe(&self, digest: &str) -> Result<Option<RootRef>, ImageRefusal> {
        lock(&self.calls).push(Call::Observe(digest.to_owned()));
        Ok(None)
    }
}

/// An `exec` port that runs nothing: every run is refused, not retriable.
struct RefusingExec;

impl Exec for RefusingExec {
    fn run(&self, _: &Process, _: &mut dyn FnMut(ExecState)) -> Result<Exited, ExecError> {
        Err(Refusal::NotServed {
            operation: "exec in an images test".to_owned(),
        }
        .into())
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The seeded state: a `Ready` node of level `None` with an open session and 4 cpu, the artifact
/// of [`DIGEST`] of kind `artifact_kind`, a workload of package kind `package_kind` at isolation
/// `None` with one `Main` process and restart mode `Never`, and one `Scheduled` instance of it on
/// the node with an `Active` assignment.
fn seed(package_kind: PackageKind, artifact_kind: ArtifactKind) -> (Vec<Row>, Placed) {
    let now = timestamp(OffsetDateTime::now_utc());
    let placed = Placed {
        node_id: mint(),
        instance_id: mint(),
    };
    let node_id = NodeId(Uuid(placed.node_id.clone()));
    let instance_id = InstanceId(Uuid(placed.instance_id.clone()));
    let session_id = NodeSessionId(Uuid(mint()));
    let scope_id = ScopeId(Uuid(mint()));
    let artifact_digest = ArtifactDigest(DIGEST.to_owned());
    let workload = WorkloadData {
        workload_id: WorkloadId(Uuid(mint())),
        scope_id: scope_id.clone(),
        identity: WorkloadIdentity(format!("{}/snippet", scope_id.0 .0)),
        component: ComponentName("snippet".to_owned()),
        package_kind,
        artifact_digest: artifact_digest.clone(),
        runtime_id: RuntimeId(Uuid(mint())),
        isolation: IsolationLevel::None,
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
            command: vec!["/bin/true".to_owned()],
            environment: BTreeMap::new(),
            checks: Vec::new(),
        }],
        restart_policy: RestartPolicy {
            mode: RestartMode::Never,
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
                kind: artifact_kind,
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
                    levels: vec![IsolationLevel::None],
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
                minimum_isolation: IsolationLevel::None,
                isolation: Some(IsolationLevel::None),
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
                assignment_id: AssignmentId(Uuid(mint())),
                instance_id,
                node_id,
                session_id,
                placement_decision_id: PlacementDecisionId(Uuid(mint())),
                min_isolation: IsolationLevel::None,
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
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("images-{name}-{}.jsonl", std::process::id()));
    let _ = std::fs::remove_file(&path);
    path
}

/// The highest pass the report file at `path` names as ended.
fn last_pass(path: &Path) -> u64 {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let complete = text.rfind('\n').map_or("", |end| &text[..end]);
    complete
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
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

/// Waits until the follower ended two more passes than it has now.
fn two_more_passes(report: &Path) {
    let now = last_pass(report);
    wait_until(
        "the follower ran no two more passes",
        || format!("pass {}", last_pass(report)),
        || last_pass(report) >= now + 2,
    );
}

/// The row of `instance_id` in `weft.workloads.InstanceDetail`, `null` when there is none.
fn detail(client: &Client, instance_id: &str) -> Value {
    client
        .view(
            "weft.workloads.InstanceDetail",
            &[("instance_id", instance_id)],
        )
        .ok_body(200)["rows"][0]
        .clone()
}

/// The `state` of `instance_id`.
fn state(client: &Client, instance_id: &str) -> Value {
    detail(client, instance_id)["state"].clone()
}

/// The control host's log lines of the requests of `command`, each `{"actor", "status"}`. A log
/// line names no instance; the control host of a case holds one instance, so every request of
/// an instance command is about it.
fn requests(host: &ControlHost, command: &str) -> Vec<Value> {
    host.log_after(0)
        .into_iter()
        .filter(|line| line["kind"] == json!("request") && line["operation"] == json!(command))
        .map(|line| json!({"actor": line["actor"], "status": line["status"]}))
        .collect()
}

/// Runs the follower of `node_id` on the control host `host` on a thread of its own, with
/// `images` as its adapter of the `images` port, writing its report to `report`.
fn follow(host: &ControlHost, node_id: &str, images: &'static FakeImages, report: &Path) {
    let client: &'static Client = Box::leak(Box::new(Client::new(host.address())));
    let node_id: &'static str = Box::leak(node_id.to_owned().into_boxed_str());
    let open: &'static Mutex<Report> = Box::leak(Box::new(Mutex::new(
        Report::open(report).expect("the report file opens"),
    )));
    std::thread::spawn(move || {
        let images: &'static (dyn Images + Sync) = images;
        Follower::new(client, node_id, &RefusingExec, open)
            .pacing(PASS, 4)
            .images(images)
            .follow()
    });
}

/// Starts a control host seeded with `package_kind`, a fake `images` port (`mismatch` as given)
/// and the follower; answers the host, the instance's placement, the fake and the report path.
fn run(
    package_kind: PackageKind,
    artifact_kind: ArtifactKind,
    mismatch: bool,
    name: &str,
) -> (ControlHost, Placed, &'static FakeImages, PathBuf) {
    let (rows, placed) = seed(package_kind, artifact_kind);
    let host = ControlHost::start_seeded(rows);
    let images: &'static FakeImages = Box::leak(Box::new(FakeImages::new(
        &host,
        &placed.instance_id,
        mismatch,
    )));
    let report = report_path(name);
    follow(&host, &placed.node_id, images, &report);
    (host, placed, images, report)
}

/// Acceptance 1: the fake got exactly one `prepare` of D with kind `Snippet`, inside which the
/// instance read `Scheduled`; afterwards the instance reads `Starting` (the refusing `exec` port
/// keeps it there).
#[test]
fn follower_prepares_before_artifact_verified() {
    let (host, placed, images, report) = run(
        PackageKind::Snippet,
        ArtifactKind::Snippet,
        false,
        "prepares",
    );
    let client = host.client();
    wait_until(
        "the instance does not read Starting",
        || {
            format!(
                "{} {:?}",
                state(&client, &placed.instance_id),
                images.calls()
            )
        },
        || state(&client, &placed.instance_id) == json!("Starting"),
    );
    two_more_passes(&report);
    assert_eq!(
        images.calls(),
        vec![Call::Prepare {
            digest: DIGEST.to_owned(),
            kind: SNIPPET.to_owned(),
            state: json!("Scheduled"),
        }]
    );
    assert_eq!(state(&client, &placed.instance_id), json!("Starting"));
    assert_eq!(
        requests(&host, VERIFIED).len(),
        1,
        "{:?}",
        host.log_after(0)
    );
    assert_eq!(requests(&host, REJECTED), Vec::<Value>::new());
}

/// Waits until the instance reads `Failed` and asserts its `failure_reason` names `refusal`, one
/// `prepare` of D with `kind`, and no `RecordArtifactVerified` for it.
fn assert_rejected(
    host: &ControlHost,
    placed: &Placed,
    images: &FakeImages,
    report: &Path,
    kind: &str,
    refusal: &str,
) {
    let client = host.client();
    wait_until(
        "the instance does not read Failed",
        || {
            format!(
                "{} {:?}",
                detail(&client, &placed.instance_id),
                images.calls()
            )
        },
        || state(&client, &placed.instance_id) == json!("Failed"),
    );
    two_more_passes(report);
    let row = detail(&client, &placed.instance_id);
    assert_eq!(row["state"], json!("Failed"), "{row}");
    assert!(
        row["failure_reason"]
            .as_str()
            .is_some_and(|reason| reason.contains(refusal)),
        "{row}"
    );
    assert_eq!(
        images.calls(),
        vec![Call::Prepare {
            digest: DIGEST.to_owned(),
            kind: kind.to_owned(),
            state: json!("Scheduled"),
        }]
    );
    assert_eq!(
        requests(host, VERIFIED),
        Vec::<Value>::new(),
        "the agent sent RecordArtifactVerified for a rejected artifact"
    );
    let rejected = requests(host, REJECTED);
    assert_eq!(rejected.len(), 1, "{:?}", host.log_after(0));
    assert_eq!(rejected[0]["actor"], json!(weft_agent::agent::NODE_AGENT));
    // `501` is the answer `committed: true` the node agent takes as an answer: the command took
    // effect (the instance reads `Failed` above) and a generated binding of its `InstanceFailed`
    // reached a command no behaviour implements, as for `RecordInstanceFailed`
    // (`failed_instance_release.rs`).
    assert!(
        rejected[0]["status"]
            .as_u64()
            .is_some_and(|status| status < 300 || status == 501),
        "{rejected:?}"
    );
}

/// Acceptance 2: the fake answers `DigestMismatch` for D; the instance reads `Failed` with a
/// `failure_reason` that names it, and the agent sent no `RecordArtifactVerified`.
#[test]
fn follower_rejects_a_digest_mismatch() {
    let (host, placed, images, report) = run(
        PackageKind::Snippet,
        ArtifactKind::Snippet,
        true,
        "mismatch",
    );
    assert_rejected(&host, &placed, images, &report, SNIPPET, "DigestMismatch");
}

/// Acceptance 3: the run row names package kind `Image`, which the fake does not serve: it
/// answers `KindNotServed`; the instance reads `Failed` with a `failure_reason` that names it,
/// and the agent sent no `RecordArtifactVerified`.
#[test]
fn follower_rejects_a_kind_not_served() {
    let (host, placed, images, report) =
        run(PackageKind::Image, ArtifactKind::Image, false, "kind");
    assert_rejected(&host, &placed, images, &report, "Image", "KindNotServed");
}
