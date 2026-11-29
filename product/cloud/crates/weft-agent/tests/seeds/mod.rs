//! The seeded state of `follow` (`story:skeleton-node-run-assignment`), written through the
//! storage port before the control host starts: this node, `Ready` with an open session and its
//! join token used; a second node, `Ready` with an open session; and for each node one instance
//! in `Scheduled` on that node with an `Active` assignment, its workload and the artifact of its
//! snippet. The process of this node's instance is `sh -c "echo weft"`, the other node's
//! `sh -c "echo other"`, so an exec of the other instance shows in the report by its output.
//! Neither process carries a `Ready` check. Both instances restart on exit (restart mode `Always`,
//! as their `Service`-shaped workload), so the agent records no exit of theirs
//! (`story:cloudspec-submission-job-exit`); a case of an instance of restart mode `Never` changes
//! it with [`two_nodes_changed`]. Their restart policy holds the invariant of
//! `weft.workloads.Instance` and `Workload` (`backoff_limit` at least 1), which the generated
//! `RecordInstanceExited` checks before it writes.

use std::collections::BTreeMap;

use time::OffsetDateTime;
use weft_impl::context::{mint, timestamp};
use weft_impl::Row;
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
    ProcessName, ResourceAmount, ResourceClassName, RuntimeId, ScopeId, ServiceId, WorkloadId,
    WorkloadIdentity, ZoneName,
};
use weft_types::workloads::{
    DaemonSettings, DesiredRun, InstanceData, InstanceHealth, InstanceSnapshot, InstanceState,
    PackageKind, PrestartStep, Process, ProcessRestart, ProcessRole, RestartMode, RestartPolicy,
    RunAs, ServiceSettings, ShapeKind, ShapeSettings, Stop, WorkloadData, WorkloadSnapshot,
    WorkloadState,
};

/// The snippet of this node's instance.
pub const THIS_SNIPPET: &str = "echo weft";

/// The snippet of the other node's instance.
pub const OTHER_SNIPPET: &str = "echo other";

/// The digest of `echo weft` (`printf %s 'echo weft' | sha256sum`).
const THIS_DIGEST: &str = "sha256:9ca076ac859babf0584d4e08e6314b91ce8ade279d574b9e6c0e30c09fbac700";

/// The digest of `echo other` (`printf %s 'echo other' | sha256sum`).
const OTHER_DIGEST: &str =
    "sha256:bf0ae755fc13dbecf2476616ab3fae4b7bd7660bf433332c1c15ab99af8d3383";

/// One node of the seed and what is assigned to it.
#[derive(Debug, Clone)]
pub struct Placed {
    pub node_id: String,
    pub instance_id: String,
    /// The `Active` assignment of the instance to the node.
    pub assignment_id: String,
}

/// The seeded state: its rows, this node's join token, and the identities a test reads.
#[derive(Debug, Clone)]
pub struct Seed {
    pub rows: Vec<Row>,
    /// The join token of this node; the state file keeps its digest beside the node.
    pub join_token: String,
    /// This node: the one the agent runs.
    pub this: Placed,
    /// The second node.
    pub other: Placed,
}

/// Two `Ready` nodes, each with an open session and one `Scheduled` instance assigned to it.
pub fn two_nodes() -> Seed {
    let cloud_id = CloudId(Uuid(mint()));
    let scope_id = ScopeId(Uuid(mint()));
    let mut rows = Vec::new();
    let this = placed(&mut rows, &cloud_id, &scope_id, THIS_SNIPPET, THIS_DIGEST);
    let other = placed(&mut rows, &cloud_id, &scope_id, OTHER_SNIPPET, OTHER_DIGEST);
    Seed {
        rows,
        join_token: mint(),
        this,
        other,
    }
}

/// The seed of [`two_nodes`] with this node's instance row changed by `change`.
pub fn two_nodes_changed(change: impl FnOnce(&mut InstanceSnapshot)) -> Seed {
    let mut seed = two_nodes();
    let instance = seed
        .rows
        .iter_mut()
        .find_map(|row| match row {
            Row::Instance(instance) if instance.data.instance_id.0 .0 == seed.this.instance_id => {
                Some(instance)
            }
            _ => None,
        })
        .expect("this node's instance is seeded");
    change(instance);
    seed
}

/// A `Main` process running `sh -c <snippet>`, named `name`.
pub fn process(name: &str, snippet: &str) -> Process {
    Process {
        name: ProcessName(name.to_owned()),
        role: ProcessRole::Main,
        artifact_digest: None,
        command: vec!["sh".to_owned(), "-c".to_owned(), snippet.to_owned()],
        environment: BTreeMap::new(),
        checks: Vec::new(),
    }
}

/// A new service identifier.
pub fn service_id() -> ServiceId {
    ServiceId(Uuid(mint()))
}

fn id<T>(wrap: impl FnOnce(Uuid) -> T, text: &str) -> T {
    wrap(Uuid(text.to_owned()))
}

/// A `Ready` node with an open session, and one instance running `sh -c <snippet>` assigned to
/// it: the rows pushed to `rows`.
fn placed(
    rows: &mut Vec<Row>,
    cloud_id: &CloudId,
    scope_id: &ScopeId,
    snippet: &str,
    digest: &str,
) -> Placed {
    let artifact_digest = ArtifactDigest(digest.to_owned());
    rows.push(Row::Artifact(ArtifactSnapshot {
        state: ArtifactState::Registered,
        data: ArtifactData {
            artifact_digest: artifact_digest.clone(),
            scope_id: scope_id.clone(),
            kind: ArtifactKind::Snippet,
            size_bytes: i64::try_from(snippet.len()).expect("a short snippet"),
            signature: "unsigned".to_owned(),
            signer_key_id: "none".to_owned(),
            built_from: None,
        },
    }));
    let processes = vec![Process {
        name: ProcessName("main".to_owned()),
        role: ProcessRole::Main,
        artifact_digest: None,
        command: vec!["sh".to_owned(), "-c".to_owned(), snippet.to_owned()],
        environment: BTreeMap::new(),
        checks: Vec::new(),
    }];
    let restart_policy = RestartPolicy {
        mode: RestartMode::Always,
        backoff_initial_seconds: 1,
        backoff_max_seconds: 60,
        backoff_limit: 1,
        backoff_window_seconds: 600,
    };
    let workload = WorkloadData {
        workload_id: WorkloadId(Uuid(mint())),
        scope_id: scope_id.clone(),
        identity: WorkloadIdentity(format!("{}/web", scope_id.0 .0)),
        component: ComponentName("web".to_owned()),
        package_kind: PackageKind::Snippet,
        artifact_digest,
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
        processes,
        restart_policy,
        priority: PriorityClassName("default".to_owned()),
    };
    rows.push(Row::Workload(WorkloadSnapshot {
        state: WorkloadState::Defined,
        data: workload.clone(),
    }));
    assigned(rows, cloud_id, &workload, IsolationLevel::Container)
}

/// A `Ready` node with an open session, and one `Scheduled` instance of `workload` on it under
/// `isolation`, with an `Active` assignment: the rows pushed to `rows`. The instance copies the
/// workload's processes and restart policy, as `CreateInstance` does; the workload's own row is
/// not pushed.
pub fn assigned(
    rows: &mut Vec<Row>,
    cloud_id: &CloudId,
    workload: &WorkloadData,
    isolation: IsolationLevel,
) -> Placed {
    let now = timestamp(OffsetDateTime::now_utc());
    let placed = Placed {
        node_id: mint(),
        instance_id: mint(),
        assignment_id: mint(),
    };
    let node_id = id(NodeId, &placed.node_id);
    let instance_id = id(InstanceId, &placed.instance_id);
    let session_id = NodeSessionId(Uuid(mint()));

    rows.push(Row::Node(NodeSnapshot {
        state: NodeState::Ready,
        data: NodeData {
            node_id: node_id.clone(),
            cloud_id: cloud_id.clone(),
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
                levels: vec![IsolationLevel::Container],
            }),
            observed_at: Some(now.clone()),
        },
    }));
    rows.push(Row::NodeCapacity(NodeCapacitySnapshot {
        state: NodeCapacityState::Reported,
        data: NodeCapacityData {
            capacity_id: NodeCapacityId(Uuid(mint())),
            node_id: node_id.clone(),
            capacity: vec![ResourceAmount {
                resource_class: ResourceClassName("cpu".to_owned()),
                amount: 1,
            }],
            observed_at: now.clone(),
        },
    }));
    rows.push(Row::NodeSession(NodeSessionSnapshot {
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
    }));
    rows.push(Row::Instance(InstanceSnapshot {
        state: InstanceState::Scheduled,
        data: InstanceData {
            instance_id: instance_id.clone(),
            workload_id: workload.workload_id.clone(),
            scope_id: workload.scope_id.clone(),
            artifact_digest: workload.artifact_digest.clone(),
            minimum_isolation: workload.isolation,
            isolation: Some(isolation),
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
            run_as: workload.run_as.clone(),
            volumes: workload.volumes.clone(),
            ports: workload.ports.clone(),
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
            assignment_id: id(AssignmentId, &placed.assignment_id),
            instance_id,
            node_id,
            session_id,
            placement_decision_id: PlacementDecisionId(Uuid(mint())),
            min_isolation: isolation,
            desired: DesiredState::Run,
            snapshot_id: None,
            assigned_at: now.clone(),
            lease_renewed_at: now,
            ended_at: None,
        },
    }));
    placed
}

/// What a process workload of [`process_workload`] states beside its command.
#[derive(Debug, Clone, Default)]
pub struct HostProcess {
    pub prestart: Option<Vec<PrestartStep>>,
    pub stop: Option<Stop>,
    pub restart: Option<ProcessRestart>,
}

/// A `Defined` workload of package kind `Process`, shape `Daemon`, isolation `None`, run as
/// `deployer`, whose one `Main` process `main` runs `poold serve`, with `host`'s prestart, stop
/// and restart, and the restart policy `mode` with an initial backoff of 1 s, as the apply of a
/// process part defines it; and its artifact. Both rows are pushed to `rows`.
pub fn process_workload(
    rows: &mut Vec<Row>,
    scope_id: &ScopeId,
    host: HostProcess,
    mode: RestartMode,
) -> WorkloadData {
    let artifact_digest = ArtifactDigest("sha256:weft-skeleton-process".to_owned());
    rows.push(Row::Artifact(ArtifactSnapshot {
        state: ArtifactState::Registered,
        data: ArtifactData {
            artifact_digest: artifact_digest.clone(),
            scope_id: scope_id.clone(),
            kind: ArtifactKind::Process,
            size_bytes: 1,
            signature: "unsigned".to_owned(),
            signer_key_id: "none".to_owned(),
            built_from: None,
        },
    }));
    let workload = WorkloadData {
        workload_id: WorkloadId(Uuid(mint())),
        scope_id: scope_id.clone(),
        identity: WorkloadIdentity(format!("{}/daemon", scope_id.0 .0)),
        component: ComponentName("daemon".to_owned()),
        package_kind: PackageKind::Process,
        artifact_digest,
        runtime_id: RuntimeId(Uuid(mint())),
        isolation: IsolationLevel::None,
        run_as: Some(RunAs {
            user: "deployer".to_owned(),
        }),
        upgrade: None,
        volumes: None,
        ports: None,
        limits: None,
        process_priority: None,
        stop: host.stop,
        prestart: host.prestart,
        restart: host.restart,
        environment_files: None,
        environment: None,
        args: None,
        secret_files: None,
        scratch: None,
        spread: None,
        node: None,
        tolerations: None,
        network: None,
        shape: ShapeKind::Daemon,
        settings: ShapeSettings::Daemon(DaemonSettings {
            node_selector: BTreeMap::new(),
        }),
        claims: Vec::new(),
        processes: vec![Process {
            name: ProcessName("main".to_owned()),
            role: ProcessRole::Main,
            artifact_digest: None,
            command: vec!["poold".to_owned(), "serve".to_owned()],
            environment: BTreeMap::from([("POOLD_LOG".to_owned(), "info".to_owned())]),
            checks: Vec::new(),
        }],
        restart_policy: RestartPolicy {
            mode,
            backoff_initial_seconds: 1,
            backoff_max_seconds: 60,
            backoff_limit: 5,
            backoff_window_seconds: 600,
        },
        priority: PriorityClassName("standard".to_owned()),
    };
    rows.push(Row::Workload(WorkloadSnapshot {
        state: WorkloadState::Defined,
        data: workload.clone(),
    }));
    workload
}

/// One node with one `Scheduled` instance of a process workload of [`process_workload`] on it.
pub fn process_on_one_node(host: HostProcess, mode: RestartMode) -> (Vec<Row>, Placed) {
    let mut rows = Vec::new();
    let scope_id = ScopeId(Uuid(mint()));
    let workload = process_workload(&mut rows, &scope_id, host, mode);
    let placed = assigned(
        &mut rows,
        &CloudId(Uuid(mint())),
        &workload,
        IsolationLevel::None,
    );
    (rows, placed)
}

/// One node with two `Scheduled` instances of one process workload of [`process_workload`] on
/// it, each with an `Active` assignment of its own under the node's one session.
pub fn two_processes_on_one_node(
    host: HostProcess,
    mode: RestartMode,
) -> (Vec<Row>, Placed, Placed) {
    let (mut rows, first) = process_on_one_node(host, mode);
    let second = Placed {
        node_id: first.node_id.clone(),
        instance_id: mint(),
        assignment_id: mint(),
    };
    let mut added = Vec::new();
    for row in &rows {
        match row {
            Row::Instance(instance) => {
                let mut instance = instance.clone();
                instance.data.instance_id = id(InstanceId, &second.instance_id);
                added.push(Row::Instance(instance));
            }
            Row::Assignment(assignment) => {
                let mut assignment = assignment.clone();
                assignment.data.assignment_id = id(AssignmentId, &second.assignment_id);
                assignment.data.instance_id = id(InstanceId, &second.instance_id);
                assignment.data.placement_decision_id = PlacementDecisionId(Uuid(mint()));
                added.push(Row::Assignment(assignment));
            }
            _ => {}
        }
    }
    rows.extend(added);
    (rows, first, second)
}
