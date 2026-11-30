//! The node records each image it holds (`weft.node.NodeImage`) around the `images` port call
//! that prepares an instance's artifact, and an instance of package kind `Image` starts with the
//! root reference that call answered (`story:node-image-records`).
//!
//! Each case seeds a control host of the test build with a `Ready` node (isolation `None` and
//! `Container`) whose session is open, one `Image` artifact and one `Service` workload of package
//! kind `Image` at isolation `Container` per digest of the case, and one `Scheduled` instance per
//! entry of the case on the node, each with an `Active` assignment. The node agent's follower runs
//! in this test process with the control host's records ([`ControlRecords`], wrapped so each
//! image record it sends is kept with its answer), a fake adapter of the `images` port that
//! serves kind `Image` only and records every call, a fake adapter of the `workloads` port for
//! `Container` that records every start and holds each workload `starting`, and an `exec` port
//! that refuses every run. Nothing runs on the host.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use time::OffsetDateTime;
use weft_agent::follow::Follower;
use weft_agent::records::{ControlRecords, ImagePrepare, NodeRecords};
use weft_agent::report::Report;
use weft_client::{Client, Expect};
use weft_impl::context::{mint, timestamp};
use weft_impl::Row;
use weft_platform::node::{
    Exec, ExecError, ExecState, Exited, ImageRefusal, Images, IsolationLevel as PortIsolation,
    Observation, Process, RootRef, StopRule, WorkloadError, WorkloadKey, WorkloadSpec,
    WorkloadState, Workloads,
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
    ShapeSettings, WorkloadData, WorkloadSnapshot, WorkloadState as SpecWorkloadState,
};

/// How long a case waits for the follower.
const LIMIT: Duration = Duration::from_secs(20);

/// The time between two passes of the follower.
const PASS: Duration = Duration::from_millis(20);

/// The digest D.
const D: &str = "sha256:7a2c4e6f8b0d1f3a5c7e9b1d3f5a7c9e1b3d5f7a9c1e3b5d7f9a1c3e5b7d9f1a";

/// The digest E.
const E: &str = "sha256:2e4f6a8c0e2a4c6e8a0c2e4a6c8e0a2c4e6a8c0e2a4c6e8a0c2e4a6c8e0a2c4e";

/// The digest the fake finds for the bytes of a digest it answers `DigestMismatch` for.
const OTHER: &str = "sha256:0000000000000000000000000000000000000000000000000000000000000000";

/// The root reference R the fake answers for a digest it prepares.
const R: &str = "fake-root:r";

/// The commands the agent sends for an instance, as the control host's log names them.
const VERIFIED: &str = "weft.workloads.RecordArtifactVerified";
const REJECTED: &str = "weft.workloads.RecordArtifactRejected";
const PREPARE_IMAGE: &str = "weft.node.PrepareImage";
const IMAGE_PRESENT: &str = "weft.node.RecordImagePresent";
const IMAGE_FAILED: &str = "weft.node.RecordImageFailed";

/// What the seed made: the node and one instance per entry of the case, in its order.
struct Placed {
    node_id: String,
    instances: Vec<String>,
}

/// How the fake `images` port answers a digest.
#[derive(Debug, Clone, Copy)]
enum Answer {
    /// `prepare` and `observe` answer the root reference [`R`].
    Root,
    /// `prepare` answers `DigestMismatch`.
    Mismatch,
    /// `prepare` answers `NotFound`.
    NotFound,
}

/// One call the fake `images` port got.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Call {
    /// A `prepare`, with what the fake read on the control host inside it: the rows of
    /// `weft.node.ImagesOfNode` of the node, each `[digest, state]`, and the state of every
    /// instance of the case, in the case's order.
    Prepare {
        digest: String,
        kind: String,
        images: Vec<(String, String)>,
        instances: Vec<Value>,
    },
    Release(RootRef),
    Observe(String),
}

/// A fake adapter of the `images` port that serves kind `Image` only, answers each digest as
/// `answers` says, and records every call.
struct FakeImages {
    client: Client,
    node_id: String,
    instances: Vec<String>,
    answers: HashMap<String, Answer>,
    calls: Mutex<Vec<Call>>,
}

impl FakeImages {
    fn calls(&self) -> Vec<Call> {
        lock(&self.calls).clone()
    }

    /// The `prepare` calls of `digest`.
    fn prepares(&self, digest: &str) -> Vec<Call> {
        self.calls()
            .into_iter()
            .filter(|call| matches!(call, Call::Prepare { digest: of, .. } if of == digest))
            .collect()
    }
}

impl Images for FakeImages {
    fn prepare(&self, digest: &str, kind: &str) -> Result<RootRef, ImageRefusal> {
        let images = images_of_node(&self.client, &self.node_id)
            .into_iter()
            .map(|row| {
                (
                    row["artifact_digest"]
                        .as_str()
                        .unwrap_or_default()
                        .to_owned(),
                    row["state"].as_str().unwrap_or_default().to_owned(),
                )
            })
            .collect();
        let instances = self
            .instances
            .iter()
            .map(|instance_id| state(&self.client, instance_id))
            .collect();
        lock(&self.calls).push(Call::Prepare {
            digest: digest.to_owned(),
            kind: kind.to_owned(),
            images,
            instances,
        });
        if kind != "Image" {
            return Err(ImageRefusal::KindNotServed {
                kind: kind.to_owned(),
            });
        }
        match self.answers.get(digest) {
            Some(Answer::Root) => Ok(RootRef(R.to_owned())),
            Some(Answer::Mismatch) => Err(ImageRefusal::DigestMismatch {
                digest: digest.to_owned(),
                found: OTHER.to_owned(),
            }),
            Some(Answer::NotFound) | None => Err(ImageRefusal::NotFound),
        }
    }

    fn release(&self, root: &RootRef) -> Result<(), ImageRefusal> {
        lock(&self.calls).push(Call::Release(root.clone()));
        Ok(())
    }

    fn observe(&self, digest: &str) -> Result<Option<RootRef>, ImageRefusal> {
        lock(&self.calls).push(Call::Observe(digest.to_owned()));
        Ok(match self.answers.get(digest) {
            Some(Answer::Root) => Some(RootRef(R.to_owned())),
            _ => None,
        })
    }
}

/// One image record the agent sent through its records, with what it answered.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Sent {
    /// The command, as the control host names it.
    command: &'static str,
    /// The digest of `PrepareImage`; the row of `RecordImagePresent` and `RecordImageFailed`.
    subject: String,
    /// The reason of `RecordImageFailed`; empty for the others.
    reason: String,
    /// What the records answered: the row and its outcome, or the refusal.
    answer: String,
}

/// The control host's records ([`ControlRecords`]), keeping each image record the agent sends.
struct Recording {
    records: ControlRecords<'static>,
    sent: Mutex<Vec<Sent>>,
}

impl Recording {
    fn sent(&self) -> Vec<Sent> {
        lock(&self.sent).clone()
    }

    fn keep(&self, command: &'static str, subject: &str, reason: &str, answer: String) {
        lock(&self.sent).push(Sent {
            command,
            subject: subject.to_owned(),
            reason: reason.to_owned(),
            answer,
        });
    }
}

impl NodeRecords for Recording {
    fn start_process(
        &self,
        node_id: &str,
        assignment_id: &str,
        instance_id: &str,
        process: &str,
    ) -> Result<String, String> {
        self.records
            .start_process(node_id, assignment_id, instance_id, process)
    }

    fn restart_process(
        &self,
        local_process_id: &str,
        node_id: &str,
        restarts_in_window: i64,
        backoff_seconds: i64,
    ) -> Result<String, String> {
        self.records.restart_process(
            local_process_id,
            node_id,
            restarts_in_window,
            backoff_seconds,
        )
    }

    fn stop_process(&self, local_process_id: &str, node_id: &str) -> Result<String, String> {
        self.records.stop_process(local_process_id, node_id)
    }

    fn preparing_image(&self, node_id: &str, digest: &str) -> Result<Option<String>, String> {
        self.records.preparing_image(node_id, digest)
    }

    fn prepare_image(&self, node_id: &str, digest: &str) -> Result<ImagePrepare, String> {
        let answer = self.records.prepare_image(node_id, digest);
        let kept = match &answer {
            Ok(ImagePrepare::Preparing(node_image_id)) => format!("prepared {node_image_id}"),
            Ok(ImagePrepare::AlreadyPresent) => "already-present".to_owned(),
            Err(refusal) => format!("refused {refusal}"),
        };
        self.keep(PREPARE_IMAGE, digest, "", kept);
        answer
    }

    fn record_image_present(&self, node_image_id: &str, node_id: &str) -> Result<String, String> {
        let answer = self.records.record_image_present(node_image_id, node_id);
        self.keep(IMAGE_PRESENT, node_image_id, "", kept(&answer));
        answer
    }

    fn record_image_failed(
        &self,
        node_image_id: &str,
        node_id: &str,
        reason: &str,
    ) -> Result<String, String> {
        let answer = self
            .records
            .record_image_failed(node_image_id, node_id, reason);
        self.keep(IMAGE_FAILED, node_image_id, reason, kept(&answer));
        answer
    }
}

fn kept(answer: &Result<String, String>) -> String {
    match answer {
        Ok(outcome) => outcome.clone(),
        Err(refusal) => format!("refused {refusal}"),
    }
}

/// A fake adapter of the `workloads` port that records every start and holds each workload
/// `starting`: the instance stays `Starting`.
#[derive(Default)]
struct FakeWorkloads {
    starts: Mutex<Vec<WorkloadSpec>>,
}

impl FakeWorkloads {
    fn starts(&self) -> Vec<WorkloadSpec> {
        lock(&self.starts).clone()
    }
}

fn starting() -> Observation {
    Observation {
        state: WorkloadState::Starting,
        last_exit: None,
        restarts: 0,
        stopped: None,
        failure: None,
    }
}

impl Workloads for FakeWorkloads {
    fn start(&self, _: &WorkloadKey, spec: &WorkloadSpec) -> Result<Observation, WorkloadError> {
        lock(&self.starts).push(spec.clone());
        Ok(starting())
    }

    fn stop(&self, _: &WorkloadKey, _: &StopRule) -> Result<Observation, WorkloadError> {
        Ok(starting())
    }

    fn restart(&self, _: &WorkloadKey) -> Result<Observation, WorkloadError> {
        Ok(starting())
    }

    fn observe(&self, _: &WorkloadKey) -> Result<Observation, WorkloadError> {
        Ok(starting())
    }
}

/// An `exec` port that runs nothing: every run is refused, not retriable.
struct RefusingExec;

impl Exec for RefusingExec {
    fn run(&self, _: &Process, _: &mut dyn FnMut(ExecState)) -> Result<Exited, ExecError> {
        Err(Refusal::NotServed {
            operation: "exec in a node-images test".to_owned(),
        }
        .into())
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The seeded state: a `Ready` node of levels `None` and `Container` with an open session and 4
/// cpu; per distinct digest of `instances` its `Image` artifact and a `Service` workload of
/// package kind `Image` at isolation `Container` with one `Main` process; and per entry of
/// `instances` a `Scheduled` instance of the workload of that digest on the node at `Container`,
/// with an `Active` assignment.
fn seed(instances: &[&str]) -> (Vec<Row>, Placed) {
    let now = timestamp(OffsetDateTime::now_utc());
    let node = mint();
    let node_id = NodeId(Uuid(node.clone()));
    let session_id = NodeSessionId(Uuid(mint()));
    let scope_id = ScopeId(Uuid(mint()));
    let mut rows = vec![
        Row::Node(NodeSnapshot {
            state: NodeState::Ready,
            data: NodeData {
                node_id: node_id.clone(),
                cloud_id: CloudId(Uuid(mint())),
                name: node.clone(),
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
    ];
    let mut workloads: HashMap<&str, WorkloadData> = HashMap::new();
    let mut placed = Placed {
        node_id: node,
        instances: Vec::new(),
    };
    for digest in instances {
        let artifact_digest = ArtifactDigest((*digest).to_owned());
        let workload = workloads
            .entry(digest)
            .or_insert_with(|| {
                let workload = image_workload(&scope_id, &artifact_digest);
                rows.push(Row::Artifact(ArtifactSnapshot {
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
                }));
                rows.push(Row::Workload(WorkloadSnapshot {
                    state: SpecWorkloadState::Defined,
                    data: workload.clone(),
                }));
                workload
            })
            .clone();
        let instance = mint();
        let instance_id = InstanceId(Uuid(instance.clone()));
        rows.push(Row::Instance(InstanceSnapshot {
            state: InstanceState::Scheduled,
            data: InstanceData {
                instance_id: instance_id.clone(),
                workload_id: workload.workload_id.clone(),
                scope_id: scope_id.clone(),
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
        }));
        rows.push(Row::Assignment(AssignmentSnapshot {
            state: AssignmentState::Active,
            data: AssignmentData {
                assignment_id: AssignmentId(Uuid(mint())),
                instance_id,
                node_id: node_id.clone(),
                session_id: session_id.clone(),
                placement_decision_id: PlacementDecisionId(Uuid(mint())),
                min_isolation: IsolationLevel::Container,
                desired: DesiredState::Run,
                snapshot_id: None,
                assigned_at: now.clone(),
                lease_renewed_at: now.clone(),
                ended_at: None,
            },
        }));
        placed.instances.push(instance);
    }
    (rows, placed)
}

/// A `Service` workload of package kind `Image` of `digest` at isolation `Container`, with one
/// `Main` process.
fn image_workload(scope_id: &ScopeId, digest: &ArtifactDigest) -> WorkloadData {
    let name = format!("app-{}", &digest.0[7..15]);
    WorkloadData {
        workload_id: WorkloadId(Uuid(mint())),
        scope_id: scope_id.clone(),
        identity: WorkloadIdentity(format!("{}/{name}", scope_id.0 .0)),
        component: ComponentName(name),
        package_kind: PackageKind::Image,
        artifact_digest: digest.clone(),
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
            command: vec!["/srv/app/bin/serve".to_owned()],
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
    }
}

/// A report file of this test process named `name`, absent.
fn report_path(name: &str) -> PathBuf {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("node-images-{name}-{}.jsonl", std::process::id()));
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

/// The `state` of `instance_id` in `weft.workloads.InstanceDetail`.
fn state(client: &Client, instance_id: &str) -> Value {
    client
        .view(
            "weft.workloads.InstanceDetail",
            &[("instance_id", instance_id)],
        )
        .ok_body(200)["rows"][0]["state"]
        .clone()
}

/// The rows of `weft.node.ImagesOfNode` of `node_id`, read as the operator (its grant names the
/// view).
fn images_of_node(client: &Client, node_id: &str) -> Vec<Value> {
    client
        .view_as(
            "weft.node.ImagesOfNode",
            &[("node_id", node_id)],
            "weft.actors.ClusterOperator",
            json!({}),
        )
        .ok_body(200)["rows"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// The rows of `weft.node.ImagesOfNode` of `node_id` of `digest`, each `[state, reason]`.
fn images_of(client: &Client, node_id: &str, digest: &str) -> Vec<(Value, Value)> {
    images_of_node(client, node_id)
        .into_iter()
        .filter(|row| row["artifact_digest"] == json!(digest))
        .map(|row| (row["state"].clone(), row["reason"].clone()))
        .collect()
}

/// The `node_image_id` of the one row of `weft.node.ImagesOfNode` of `node_id` of `digest`.
fn row_of(client: &Client, node_id: &str, digest: &str) -> String {
    let rows: Vec<Value> = images_of_node(client, node_id)
        .into_iter()
        .filter(|row| row["artifact_digest"] == json!(digest))
        .collect();
    assert_eq!(rows.len(), 1, "{rows:?}");
    rows[0]["node_image_id"]
        .as_str()
        .expect("a node_image_id")
        .to_owned()
}

/// The operations of the control host's requests, in the order it answered them, of those in
/// `of`.
fn requests(host: &ControlHost, of: &[&str]) -> Vec<String> {
    host.log_after(0)
        .into_iter()
        .filter(|line| line["kind"] == json!("request"))
        .filter_map(|line| line["operation"].as_str().map(str::to_owned))
        .filter(|operation| of.contains(&operation.as_str()))
        .collect()
}

/// A case running: the control host, the seed, the fakes, the records and the report.
struct Case {
    host: ControlHost,
    client: Client,
    placed: Placed,
    images: &'static FakeImages,
    workloads: &'static FakeWorkloads,
    records: &'static Recording,
    report: PathBuf,
}

impl Case {
    /// Seeds a control host with one instance per entry of `instances` (its digest) and runs the
    /// follower of its node on a thread of its own with the fakes, the fake `images` port
    /// answering each digest as `answers` says.
    fn start(name: &str, instances: &[&str], answers: &[(&str, Answer)]) -> Self {
        let (rows, placed) = seed(instances);
        let host = ControlHost::start_seeded(rows);
        let images: &'static FakeImages = Box::leak(Box::new(FakeImages {
            client: host.client(),
            node_id: placed.node_id.clone(),
            instances: placed.instances.clone(),
            answers: answers
                .iter()
                .map(|(digest, answer)| ((*digest).to_owned(), *answer))
                .collect(),
            calls: Mutex::new(Vec::new()),
        }));
        let workloads: &'static FakeWorkloads = Box::leak(Box::default());
        let client: &'static Client = Box::leak(Box::new(Client::new(host.address())));
        let records: &'static Recording = Box::leak(Box::new(Recording {
            records: ControlRecords::new(client),
            sent: Mutex::new(Vec::new()),
        }));
        let report = report_path(name);
        let node_id: &'static str = Box::leak(placed.node_id.clone().into_boxed_str());
        let open: &'static Mutex<Report> = Box::leak(Box::new(Mutex::new(
            Report::open(&report).expect("the report file opens"),
        )));
        std::thread::spawn(move || {
            let images: &'static (dyn Images + Sync) = images;
            let container: &'static (dyn Workloads + Sync) = workloads;
            let records: &'static (dyn NodeRecords + Sync) = records;
            Follower::new(client, node_id, &RefusingExec, open)
                .pacing(PASS, 4)
                .images(images)
                .records(records)
                .workloads_at(PortIsolation::Container, container)
                .follow()
        });
        let client = host.client();
        Self {
            host,
            client,
            placed,
            images,
            workloads,
            records,
            report,
        }
    }

    fn state(&self, index: usize) -> Value {
        state(&self.client, &self.placed.instances[index])
    }

    fn what(&self) -> String {
        format!(
            "instances {:?}; images {:?}; calls {:?}; sent {:?}; starts {}",
            (0..self.placed.instances.len())
                .map(|index| self.state(index))
                .collect::<Vec<_>>(),
            images_of_node(&self.client, &self.placed.node_id),
            self.images.calls(),
            self.records.sent(),
            self.workloads.starts().len()
        )
    }

    /// Waits until every instance of `indexes` reads `state`.
    fn wait_for(&self, indexes: &[usize], state: &str) {
        wait_until(
            &format!("not every instance of {indexes:?} reads {state}"),
            || self.what(),
            || {
                indexes
                    .iter()
                    .all(|index| self.state(*index) == json!(state))
            },
        );
    }

    /// The image records the agent sent of `command`.
    fn sent(&self, command: &str) -> Vec<Sent> {
        self.records
            .sent()
            .into_iter()
            .filter(|sent| sent.command == command)
            .collect()
    }
}

/// Acceptance 1: the fake answers R for D. The instance of D reads `Starting`, `ImagesOfNode`
/// lists D `Present`, the one start of the fake `workloads` adapter has `root == R` and
/// `image == D`, and the order is PrepareImage, `prepare` (inside it D reads `Preparing` and the
/// instance `Scheduled`), RecordImagePresent, RecordArtifactVerified.
#[test]
fn prepares_and_records_present() {
    let case = Case::start("present", &[D], &[(D, Answer::Root)]);
    case.wait_for(&[0], "Starting");
    wait_until(
        "the fake workloads adapter got no start",
        || case.what(),
        || !case.workloads.starts().is_empty(),
    );
    two_more_passes(&case.report);

    assert_eq!(
        images_of(&case.client, &case.placed.node_id, D),
        vec![(json!("Present"), Value::Null)],
        "{}",
        case.what()
    );
    let starts = case.workloads.starts();
    assert_eq!(starts.len(), 1, "{starts:?}");
    assert_eq!(
        starts[0].root,
        Some(RootRef(R.to_owned())),
        "{:?}",
        starts[0]
    );
    assert_eq!(starts[0].image.as_deref(), Some(D), "{:?}", starts[0]);
    assert_eq!(
        case.images.calls(),
        vec![Call::Prepare {
            digest: D.to_owned(),
            kind: "Image".to_owned(),
            images: vec![(D.to_owned(), "Preparing".to_owned())],
            instances: vec![json!("Scheduled")],
        }]
    );
    let row = row_of(&case.client, &case.placed.node_id, D);
    assert_eq!(
        case.records.sent(),
        vec![
            Sent {
                command: PREPARE_IMAGE,
                subject: D.to_owned(),
                reason: String::new(),
                answer: format!("prepared {row}"),
            },
            Sent {
                command: IMAGE_PRESENT,
                subject: row,
                reason: String::new(),
                answer: "present".to_owned(),
            },
        ]
    );
    assert_eq!(
        requests(&case.host, &[PREPARE_IMAGE, IMAGE_PRESENT, VERIFIED]),
        vec![PREPARE_IMAGE, IMAGE_PRESENT, VERIFIED],
        "{:?}",
        case.host.log_after(0)
    );
    assert_eq!(case.state(0), json!("Starting"));
}

/// Acceptance 2: the fake answers `DigestMismatch` for D: `ImagesOfNode` lists D `Failed` with
/// reason `DigestMismatch`, the agent sent `RecordImageFailed` for D and `RecordArtifactRejected`
/// for its instance, and the fake `workloads` adapter got no start. The instance of E, whose
/// `prepare` the fake answers `NotFound`, after two passes more: one row of E, `Preparing`, the
/// instance `Scheduled`, and no `RecordImageFailed` for E.
#[test]
fn records_failed_on_digest_mismatch() {
    let case = Case::start(
        "mismatch",
        &[D, E],
        &[(D, Answer::Mismatch), (E, Answer::NotFound)],
    );
    case.wait_for(&[0], "Failed");
    wait_until(
        "the fake got no two prepares of E",
        || case.what(),
        || case.images.prepares(E).len() >= 2,
    );
    two_more_passes(&case.report);

    assert_eq!(
        images_of(&case.client, &case.placed.node_id, D),
        vec![(json!("Failed"), json!("DigestMismatch"))],
        "{}",
        case.what()
    );
    let row_d = row_of(&case.client, &case.placed.node_id, D);
    assert_eq!(
        case.sent(IMAGE_FAILED),
        vec![Sent {
            command: IMAGE_FAILED,
            subject: row_d,
            reason: "DigestMismatch".to_owned(),
            answer: "digest-mismatch".to_owned(),
        }],
        "{}",
        case.what()
    );
    assert_eq!(
        requests(&case.host, &[REJECTED, VERIFIED]),
        vec![REJECTED],
        "{:?}",
        case.host.log_after(0)
    );
    assert_eq!(case.state(0), json!("Failed"));
    assert_eq!(
        case.workloads.starts(),
        Vec::new(),
        "the fake workloads adapter got a start"
    );

    assert!(case.images.prepares(E).len() >= 2, "{}", case.what());
    assert_eq!(
        images_of(&case.client, &case.placed.node_id, E),
        vec![(json!("Preparing"), Value::Null)],
        "{}",
        case.what()
    );
    assert_eq!(case.state(1), json!("Scheduled"));
    assert_eq!(
        case.sent(PREPARE_IMAGE)
            .into_iter()
            .filter(|sent| sent.subject == E)
            .count(),
        1,
        "a retry of E sent a second PrepareImage: {}",
        case.what()
    );
}

/// Acceptance 3: two instances of D on one node, the fake answering `prepare(D)` and
/// `observe(D)` with R. Both read `Starting`, both starts carry `root == R`, the fake got exactly
/// one `prepare` of D, and the second instance's `PrepareImage` answered `ImageAlreadyPresent`.
#[test]
fn prepares_a_shared_digest_once() {
    let case = Case::start("shared", &[D, D], &[(D, Answer::Root)]);
    case.wait_for(&[0, 1], "Starting");
    wait_until(
        "the fake workloads adapter got no two starts",
        || case.what(),
        || case.workloads.starts().len() >= 2,
    );
    two_more_passes(&case.report);

    let starts = case.workloads.starts();
    assert_eq!(starts.len(), 2, "{starts:?}");
    for start in &starts {
        assert_eq!(start.root, Some(RootRef(R.to_owned())), "{start:?}");
        assert_eq!(start.image.as_deref(), Some(D), "{start:?}");
    }
    assert_eq!(case.images.prepares(D).len(), 1, "{}", case.what());
    assert_eq!(
        images_of(&case.client, &case.placed.node_id, D),
        vec![(json!("Present"), Value::Null)],
        "{}",
        case.what()
    );
    let row = row_of(&case.client, &case.placed.node_id, D);
    assert_eq!(
        case.sent(PREPARE_IMAGE)
            .into_iter()
            .map(|sent| sent.answer)
            .collect::<Vec<_>>(),
        vec![format!("prepared {row}"), "already-present".to_owned()],
        "{}",
        case.what()
    );
    assert_eq!(
        requests(&case.host, &[VERIFIED]).len(),
        2,
        "{:?}",
        case.host.log_after(0)
    );
}
