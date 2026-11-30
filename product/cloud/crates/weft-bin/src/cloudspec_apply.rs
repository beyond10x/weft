//! Applying the plan of a cloudspec source (`story:cloudspec-submission-apply-workloads`, owner
//! decision D-C1 = A): `POST /cloudspec/plans/<plan_id>/apply` with the body
//! `{"strategy": "<RolloutStrategy>"}`, sent by the caller as every request is
//! ([`weft_bin::authenticate`]).
//!
//! The control host defines one workload per part with a fixed profile per part kind: the
//! snippet's ([`SNIPPET`]) and the host process's ([`PROCESS`], `story:slot-node-process`: shape
//! `Daemon`, isolation `None`, and the part's `run_as`, `prestart`, `stop`, `restart` and
//! `volumes`) and the service's ([`SERVICE`], `story:cloudspec-service-parts`: package kind
//! `Image` of the part's image digest, isolation `Container`, shape `Daemon`, the part's `ports`
//! and its cpu claim, never a host process); the `Main` process runs the part's `command` words
//! followed by its `args`
//! (`story:cloudspec-apply-args`). Every part, link and border entry is read as the submission's
//! coverage maps it: what the coverage marks `refused` (`parts.<key>`, `parts.<key>.volumes[0]`,
//! `parts.<key>.ports[0]`, `links[4]`, `border.<part>`, ...) or `not_expressed` (cloudspec c1b38be:
//! not expressed yet, no refusal) is neither checked nor applied ([`LeftOut`]). In one unit
//! ([`Host::unit`]):
//!
//! - the plan must name a source, else `422` `{"refusal": "PlanNotFromCloudspec"}` and no
//!   command runs (a plan the caller's scope does not hold is left to `ApplyPlan`'s refusal);
//! - the file kept under the source's digest ([`weft_impl::documents`]) is read with
//!   [`Submission::read`];
//! - a service part with an isolation other than `container`, `replicas` other than 1 or an
//!   image that names no digest is answered `422` `{"refusal": "ServiceFieldUnsupported", "part",
//!   "field"}` and no command runs ([`services`]);
//! - the placement of each process and service part's scope and of its `per` scope is resolved
//!   (`story:slot-node-pool-placement`, [`selectors`]): a pool by name (not `Deleted`), a host by
//!   the node's name (`Node.name`, not `Gone`; `story:placement-host-by-name`, as
//!   `PlanFromSource` checks it). A name that matches none is
//!   answered `422` `{"refusal": "UnknownPlacementPool" | "UnknownPlacementHost", "part",
//!   "scope", "name"}`, a `per` scope without a placement `422` `{"refusal": "UnplacedPerScope",
//!   ...}`, and no command runs;
//! - a process part's `volumes` entry with a `mount` other than `same` is answered `422`
//!   `{"refusal": "MountNotSame", "part", "host_path", "mount"}` and no command runs
//!   (`story:slot-node-host-paths`: isolation `None` sees the host without a mount, [`mounts`]);
//! - the network is checked (`story:slot-node-network`): a process part's port with `activation:
//!   socket` is answered `422` `{"refusal": "SocketActivationUnsupported", "part", "port"}`
//!   ([`activations`]); each link must be carried by a served port ([`carriers`]: its `to_port` on
//!   the target, else the serving end's TCP port of the link's protocol), else `422` `{"refusal":
//!   "LinkPortNotServed", "link", "to_port" | "protocol"}`; an egress whose `link` names no link is
//!   answered `422` `{"refusal": "EgressLinkMissing", "part", "egress"}` ([`egress`]); in each
//!   case no command runs;
//! - a process part whose `upgrade` names `reload` with `new_pid: true` is answered `422`
//!   `{"refusal": "ReloadNewPidUnsupported", "part"}` and no command runs
//!   (`story:slot-node-single-rules`: the node signals the process and keeps its pid, [`upgrades`]);
//! - each secret a process part's `grants` names (cloudspec 7cc0c24: a variable of a host process
//!   from a secret is a grant on its part) must be an `Active` secret of the plan's scope, of kind
//!   `Platform` in the scope marked as the platform's, else `Scope`; else `422` `{"refusal":
//!   "GrantSecretMissing", "part", "secret"}` and no command runs ([`grants`]); each grant names the
//!   key the submission's grant names (cloudspec 48a2311), the key `value` when it names none (a
//!   submission of an older pin), and a secret whose latest version lacks that key is `422`
//!   `{"refusal": "KeyNotInVersion", "part", "secret", "key"}` and no command runs, as
//!   `GrantSecret`'s `key-not-in-latest` would refuse it inside the unit;
//! - a process part's profile adds (`story:slot-node-single-rules`) its `limits`, its `priority`
//!   as the workload's `process_priority`, its `environment_files`, its `upgrade` and its `checks`
//!   ([`checks`]); a process part in a scope an architecture's `parity` names, with no `per`,
//!   carries the parity in its `node_selector` ([`parity_entries`]), and the Scheduler's step
//!   places its instances only on nodes whose named facts equal the other scopes' nodes';
//! - `weft.deployments.ApplyPlan`, as the caller;
//! - the release the environment runs is replaced ([`replace`], `story:define-workload-duplicate`):
//!   each `Defined` workload of the formation's other revisions in the environment is retired
//!   with `weft.workloads.RetireWorkload` and each of its live instances stopped with
//!   `weft.workloads.StopInstance`, as the caller, and an `Active` assignment holding one is
//!   ordered stopped with `weft.nodes.Stop` as the Scheduler, before any workload is defined;
//! - for each workload part ([`weft_cloudspec::is_workload`]) of `kind: snippet`,
//!   `kind: process` or `kind: service` whose `parts.<key>` the coverage does not mark `refused`,
//!   in key order, as
//!   the caller:
//!   `weft.architecture.AddComponent` named
//!   after the key (a component of the formation with that name is reused),
//!   `weft.workloads.DefineWorkload` with the profile, `weft.architecture.AssignWorkload` to the
//!   plan's revision and environment, `weft.secrets.GrantSecret` of each of its grants to the
//!   part's workload identity (one already `Active` for that secret, key, identity and target is kept,
//!   [`grant_secret`]); then, as `weft.actors.ReleaseController` of the plan's
//!   scope, `weft.deployments.AddReleaseStep` (`Rollout`, position n, the key, 1 replica, the
//!   workload: `story:release-later-steps`);
//! - each link the coverage does not refuse, with `weft.architecture.AddLink` as the caller on
//!   the port that carries it, its ends added as components where the formation has none of
//!   that name ([`record_links`],
//!   `story:slot-node-host-paths` for the data links, `story:slot-node-network`; a link carried by
//!   a unix or FIFO port is kept by hand, which `AddLink` cannot take): recorded only, weft moves
//!   no data (the parts move it over the carrier);
//! - each part of the `border` with `weft.architecture.AddToBorder` ([`record_border`]), and each
//!   egress destination `<host>:<port>` as an `egress` claim of its part's component with
//!   `weft.claims.DeclareClaim` ([`declare_egress`]), as the caller;
//! - as the controller, `weft.deployments.StartRelease` and `weft.deployments.StartReleaseStep`
//!   of position 1 with its workload. With no such part the release stays `Planned`.
//!
//! A command that refuses makes the unit commit nothing, and the route answers its refusal.
//! Otherwise the route answers `202` `{"outcome": "applied", "release_id", "parts": [...],
//! "links": [...], "border": [...], "claims": [...],
//! "grants": [{"part", "secret", "key", "target", "grant_id"}], "retired": [{"workload_id", "component"}],
//! "stopped": [<instance_id>], "not_expressed": [{"step", "object", "reason", "gap"?}]}`: each
//! coverage entry the apply left out as `not_expressed` ([`not_expressed`]). A release of the
//! environment that still applies makes `StartRelease` refuse (`release-in-progress`), so nothing
//! is retired then.
//! Steps after position 1 stay `Pending` here; the ReleaseController starts each once the steps
//! before it succeeded, with the workload its row records (`weft_controllers::release`).

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};
use weft_bin::{Host, Unit};
use weft_cloudspec::{Placement, Submission};
use weft_impl::behaviour::{
    AssignmentStorage, ComponentStorage, ComponentWorkloadStorage, DeploymentSourceStorage,
    InstanceStorage, NodePoolStorage, NodeStorage, PlanStorage, RuntimeStorage, ScopeStorage,
    SecretGrantStorage, SecretStorage, SecretVersionStorage, WorkloadStorage,
};
use weft_impl::context::{instant, mint, CallerAttributes};
use weft_impl::placement::{self, Nodes};
use weft_impl::quota::live;
use weft_impl::Ports;
use weft_server::http::{self, Request, Response};
use weft_server::{weft_api, weft_control};
use weft_types::actor::{Actor, Caller};
use weft_types::deployments::{PlanData, PlanSnapshot};
use weft_types::infrastructure::{NodePoolState, NodeState};
use weft_types::nodes::AssignmentState;
use weft_types::primitives::Uuid;
use weft_types::secrets::{SecretGrantState, SecretScope, SecretState};
use weft_types::shared::{LinkId, PlanId, ScopeId, SecretId};
use weft_types::workloads::{RuntimeState, WorkloadState};

/// The path of an apply is `<PLANS><plan_id><APPLY>`.
const PLANS: &str = "/cloudspec/plans/";
const APPLY: &str = "/apply";

/// The `mount` of a host directory seen at its own path, the one a process part may name.
const SAME: &str = "same";

/// The profile weft gives every workload of one part kind.
pub struct Profile {
    /// The part kind (`kind` of a workload part, [`weft_cloudspec::is_workload`]).
    pub part_kind: &'static str,
    /// The name of the runtime: the registered one of this name runs the workload.
    pub runtime: &'static str,
    /// The artifact (the skeleton's `ARTIFACT_DIGEST`).
    pub artifact_digest: &'static str,
    /// `weft.workloads.PackageKind`.
    pub package_kind: &'static str,
    /// `weft.shared.IsolationLevel`.
    pub isolation: &'static str,
    /// The cpu claimed.
    pub cpu: i64,
    /// `weft.workloads.ShapeKind` with its settings.
    pub shape: Shape,
    /// `weft.workloads.RestartMode` of the restart policy, when the part names no `restart`.
    pub restart_mode: &'static str,
    /// `weft.shared.PriorityClassName`.
    pub priority: &'static str,
    /// The name of the one `Main` process, which runs the part's `command` and `environment`.
    pub process: &'static str,
    /// A host process: the part's `run_as`, `prestart`, `stop` and `restart` are the workload's,
    /// and its `restart` sets the restart policy ([`restart_policy`]).
    pub host_process: bool,
    /// An image (`story:cloudspec-service-parts`): the digest the part's `image` names is the
    /// workload's artifact in place of [`Profile::artifact_digest`] ([`image_digest`]), its
    /// `ports` are the workload's, and its `claims.cpu_millis` sets the cpu claimed ([`cpu`]).
    pub image: bool,
}

/// The shape of a profile's workloads (`weft.workloads.ShapeKind`) and its settings
/// (`weft.workloads.ShapeSettings`).
pub enum Shape {
    /// `Job`, with `JobSettings`: `parallelism`, `gang`, `max_retries`, `backoff`.
    Job {
        parallelism: i64,
        gang: bool,
        max_retries: i64,
        backoff: &'static str,
    },
    /// `Daemon`, with `DaemonSettings` whose `node_selector` records the placement of the part's
    /// scope and `per` scope ([`weft_impl::placement`], empty for a scope without one): the level
    /// step of one instance per node makes its instances (`story:slot-node-pool-placement`).
    Daemon,
}

/// The snippet profile (D-C1 = A).
pub const SNIPPET: Profile = Profile {
    part_kind: "snippet",
    runtime: "snippet",
    artifact_digest: "sha256:weft-skeleton-snippet",
    package_kind: "Snippet",
    isolation: "Container",
    cpu: 1,
    shape: Shape::Job {
        parallelism: 1,
        gang: false,
        max_retries: 0,
        backoff: "PT1S",
    },
    restart_mode: "Never",
    priority: "standard",
    process: "main",
    host_process: false,
    image: false,
};

/// The process profile (`story:slot-node-process`): a program run on its node's host as a
/// supervised `Daemon`, with no sandbox (isolation `None`, which `DefineWorkload` takes only with
/// a named host user, `run_as`), on the runtime `process`.
pub const PROCESS: Profile = Profile {
    part_kind: "process",
    runtime: "process",
    artifact_digest: "sha256:weft-skeleton-process",
    package_kind: "Process",
    isolation: "None",
    cpu: 1,
    shape: Shape::Daemon,
    restart_mode: "Never",
    priority: "standard",
    process: "main",
    host_process: true,
    image: false,
};

/// The service profile (`story:cloudspec-service-parts`, the operator's D4 = B): a long-running
/// image under isolation `Container`, never a host process, on the runtime `container`. A
/// `Daemon` like a process, so the level step of one instance per node makes its instance on its
/// scope's placement; restarted `Always`. Its artifact is its image's digest; a part weft cannot
/// run so is refused before any command runs ([`services`]).
pub const SERVICE: Profile = Profile {
    part_kind: "service",
    runtime: "container",
    artifact_digest: "",
    package_kind: "Image",
    isolation: "Container",
    cpu: 1,
    shape: Shape::Daemon,
    restart_mode: "Always",
    priority: "standard",
    process: "main",
    host_process: false,
    image: true,
};

/// The profiles of the part kinds an apply defines workloads of.
const PROFILES: [&Profile; 3] = [&SNIPPET, &PROCESS, &SERVICE];

/// The plan an apply path names: `Some` for `/cloudspec/plans/<plan_id>/apply`.
pub fn plan_of(path: &str) -> Option<&str> {
    path.strip_prefix(PLANS)?
        .strip_suffix(APPLY)
        .filter(|id| !id.is_empty() && !id.contains('/'))
}

/// The answer to an apply of `plan_id`, or the endpoint's own refusal (logged by the caller).
pub fn apply(
    host: &Host,
    request: &Request,
    plan_id: &str,
    caller: Option<&Caller>,
    attributes: CallerAttributes,
) -> Result<Response, Response> {
    let strategy = serde_json::from_slice::<Value>(&request.body)
        .ok()
        .and_then(|body| {
            body.get("strategy")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .ok_or_else(|| {
            Response::refusal(
                400,
                "an apply names its strategy: {\"strategy\": \"Replace\"}",
            )
        })?;
    let scope_id = attributes
        .scope_id
        .clone()
        .ok_or_else(|| Response::refusal(403, "the caller acts in no scope"))?;
    let ports = host.ports();
    host.unit(|unit| {
        let plan = PlanStorage::get(ports, &PlanId(Uuid(plan_id.to_owned())))
            .filter(|plan| plan.data.scope_id.0 .0 == scope_id);
        let submission = match &plan {
            Some(plan) if plan.data.source_id.is_none() => {
                return Err(Response::new(
                    422,
                    http::JSON,
                    json!({"refusal": "PlanNotFromCloudspec"}).to_string(),
                ));
            }
            Some(plan) => Some(source_file(ports, plan)?),
            None => None,
        };
        let (selectors, network, grants) = match &submission {
            Some(submission) => {
                services(submission)?;
                mounts(submission)?;
                activations(submission)?;
                upgrades(submission)?;
                let network = Network {
                    carriers: carriers(submission)?,
                    egress: egress(submission)?,
                };
                let grants = grants(ports, submission, &scope_id)?;
                (selectors(ports, submission)?, network, grants)
            }
            None => (BTreeMap::new(), Network::default(), BTreeMap::new()),
        };
        let mut sender = Sender {
            unit,
            ports,
            caller,
            attributes,
        };
        let applied = sender.send(
            "weft.deployments.ApplyPlan",
            json!({"plan_id": plan_id, "scope_id": scope_id, "strategy": strategy}),
        )?;
        let (Some(plan), Some(submission)) = (plan, submission) else {
            sender.unit.abort();
            return Err(Response::unfinished(
                "ApplyPlan accepted a plan the caller's scope does not hold",
                false,
            ));
        };
        let release_id = published(&applied, "release_id");
        roll_out(
            &mut sender,
            &plan,
            &submission,
            &selectors,
            &network,
            &grants,
            &release_id,
        )
    })
}

/// Defines, assigns and steps every snippet, process and service part of `submission` (a daemon's
/// `node_selector` from `selectors`), records its links on their carriers, its border and its
/// egress claims (`network`), then starts the release and its first step: the route's answer, or
/// the refusal of the command that refused.
fn roll_out(
    sender: &mut Sender<'_, '_, '_>,
    plan: &PlanSnapshot,
    submission: &Submission,
    selectors: &BTreeMap<String, BTreeMap<String, String>>,
    network: &Network,
    grants: &BTreeMap<String, Vec<Grant>>,
    release_id: &str,
) -> Result<Response, Response> {
    let plan = &plan.data;
    let scope_id = &plan.scope_id.0 .0;
    let formation_id = &plan.formation_id.0 .0;
    let environment_id = &plan.environment_id.0 .0;
    let controller = CallerAttributes {
        scope_id: Some(scope_id.clone()),
        ..CallerAttributes::default()
    };
    let mut rolled = Vec::new();
    let mut granted = Vec::new();
    let mut profiled: Vec<(String, Value, &Profile, String)> = Vec::new();
    for profile in PROFILES {
        let runtime_id = runtime(sender.ports, profile.runtime);
        for (key, part) in parts(submission, profile) {
            profiled.push((key, part, profile, runtime_id.clone()));
        }
    }
    profiled.sort_by(|a, b| a.0.cmp(&b.0));
    let reloaded: BTreeSet<String> = profiled
        .iter()
        .filter(|(_, part, profile, _)| {
            profile.host_process && upgrade(part.get("upgrade"))["kind"] == "Reload"
        })
        .map(|(key, ..)| format!("{scope_id}/{formation_id}/{environment_id}/{key}"))
        .collect();
    let (retired, stopped) = replace(sender, plan, &reloaded)?;
    for (position, (key, part, profile, runtime_id)) in (1_i64..).zip(profiled) {
        let component_id = match component(sender.ports, formation_id, &key) {
            Some(id) => id,
            None => published(
                &sender.send(
                    "weft.architecture.AddComponent",
                    json!({"formation_id": formation_id, "scope_id": scope_id, "name": key}),
                )?,
                "component_id",
            ),
        };
        let identity = format!("{scope_id}/{formation_id}/{environment_id}/{key}");
        let workload_id = published(
            &sender.send(
                "weft.workloads.DefineWorkload",
                define_workload(
                    profile,
                    scope_id,
                    &identity,
                    &key,
                    &runtime_id,
                    &part,
                    selectors.get(&key),
                ),
            )?,
            "workload_id",
        );
        sender.send(
            "weft.architecture.AssignWorkload",
            json!({
                "formation_id": formation_id,
                "scope_id": scope_id,
                "formation_revision_id": plan.formation_revision_id.0 .0,
                "environment_id": environment_id,
                "component_id": component_id,
                "workload_id": workload_id,
            }),
        )?;
        for grant in grants.get(&key).into_iter().flatten() {
            granted.push(grant_secret(sender, scope_id, &identity, &key, grant)?);
        }
        let step_id = published(
            &sender.as_controller(
                &controller,
                "weft.deployments.AddReleaseStep",
                json!({
                    "release_id": release_id,
                    "position": position,
                    "kind": "Rollout",
                    "component": key,
                    "replicas": 1,
                    "workload_id": workload_id,
                }),
            )?,
            "step_id",
        );
        rolled.push(json!({
            "part": key,
            "component_id": component_id,
            "workload_id": workload_id,
            "step_id": step_id,
        }));
    }
    let links = record_links(
        sender,
        submission,
        &network.carriers,
        formation_id,
        scope_id,
    )?;
    let border = record_border(sender, submission, formation_id, scope_id)?;
    let identity = |key: &str| format!("{scope_id}/{formation_id}/{environment_id}/{key}");
    let claims = declare_egress(sender, &network.egress, scope_id, identity)?;
    if let Some(first) = rolled.first() {
        sender.as_controller(
            &controller,
            "weft.deployments.StartRelease",
            json!({"release_id": release_id}),
        )?;
        sender.as_controller(
            &controller,
            "weft.deployments.StartReleaseStep",
            json!({"step_id": first["step_id"], "job_id": null, "workload_id": first["workload_id"]}),
        )?;
    }
    Ok(Response::new(
        202,
        http::JSON,
        json!({
            "outcome": "applied",
            "release_id": release_id,
            "parts": rolled,
            "links": links,
            "border": border,
            "claims": claims,
            "grants": granted,
            "retired": retired,
            "stopped": stopped,
            "not_expressed": not_expressed(submission),
        })
        .to_string(),
    ))
}

/// Replaces the release the plan's environment runs (`story:define-workload-duplicate`), as the
/// strategy `Replace` does; `Rolling` and `BlueGreen` are applied the same way here, without
/// waiting for the new instances (OPEN): each `Defined` workload assigned to a component of the plan's formation in its
/// environment for another revision (`weft.architecture.ComponentWorkload`), in identity order,
/// is retired with `weft.workloads.RetireWorkload` as the caller, so the level step of one
/// instance per node makes it no instance again; each of its live instances is stopped with
/// `weft.workloads.StopInstance` as the caller, and the `Active` assignment that holds one on a
/// node is ordered stopped with `weft.nodes.Stop` as `weft.actors.Scheduler`, which the node
/// agent follows (no binding carries an instance's `desired: Stop` to its assignment). A workload
/// whose identity is in `reloaded` (a process part of the new submission whose `upgrade` names
/// `reload`, `story:slot-node-single-rules`) keeps its assignment: the node hands its running
/// process to the new instance of that identity and signals it, which a stop would end. Sent
/// before the new workloads are defined, so no two `Defined` workloads of one identity are left.
/// What was retired (`{"workload_id", "component"}`) and the instances stopped.
fn replace(
    sender: &mut Sender<'_, '_, '_>,
    plan: &PlanData,
    reloaded: &BTreeSet<String>,
) -> Result<(Vec<Value>, Vec<String>), Response> {
    let earlier: BTreeSet<String> = ComponentWorkloadStorage::list(sender.ports)
        .into_iter()
        .filter(|row| {
            row.data.formation_id == plan.formation_id
                && row.data.environment_id == plan.environment_id
                && row.data.formation_revision_id != plan.formation_revision_id
        })
        .map(|row| row.data.workload_id.0 .0)
        .collect();
    let mut workloads: Vec<_> = WorkloadStorage::list(sender.ports)
        .into_iter()
        .filter(|row| {
            row.state == WorkloadState::Defined && earlier.contains(&row.data.workload_id.0 .0)
        })
        .collect();
    workloads.sort_by(|a, b| a.data.workload_id.0 .0.cmp(&b.data.workload_id.0 .0));
    let mut instances = InstanceStorage::list(sender.ports);
    instances.retain(|row| live(row.state));
    instances.sort_by(|a, b| a.data.instance_id.0 .0.cmp(&b.data.instance_id.0 .0));
    let assignments: Vec<_> = AssignmentStorage::list(sender.ports)
        .into_iter()
        .filter(|row| row.state == AssignmentState::Active)
        .collect();
    let scheduler = CallerAttributes::default();
    let (mut retired, mut stopped) = (Vec::new(), Vec::new());
    for workload in workloads {
        let workload_id = &workload.data.workload_id;
        sender.send(
            "weft.workloads.RetireWorkload",
            json!({"workload_id": workload_id.0 .0}),
        )?;
        retired.push(json!({
            "workload_id": workload_id.0 .0,
            "component": workload.data.component.0,
        }));
        let handed = reloaded.contains(&workload.data.identity.0);
        for instance in instances
            .iter()
            .filter(|row| &row.data.workload_id == workload_id)
        {
            let instance_id = &instance.data.instance_id;
            sender.send(
                "weft.workloads.StopInstance",
                json!({"instance_id": instance_id.0 .0}),
            )?;
            for assignment in assignments
                .iter()
                .filter(|row| !handed && &row.data.instance_id == instance_id)
            {
                sender.as_actor(
                    Actor::Scheduler,
                    &scheduler,
                    "weft.nodes.Stop",
                    json!({"assignment_id": assignment.data.assignment_id.0 .0}),
                )?;
            }
            stopped.push(instance_id.0 .0.clone());
        }
    }
    Ok((retired, stopped))
}

/// What an apply checked of the network of a submission before any command runs
/// (`story:slot-node-network`): the port that carries each link, in the architecture's order, and
/// the egress destinations `<host>:<port>` of each part.
#[derive(Default)]
struct Network {
    carriers: Vec<Carrier>,
    egress: Vec<Egress>,
}

/// One grant of a secret to a part, as the submission writes it on the part (`grants`, cloudspec
/// 7cc0c24, `story:weft-secret-store`: a variable of a host process from a secret), with the
/// secret it names resolved in the plan's scope.
struct Grant {
    /// The secret's name, as the part names it.
    secret: String,
    /// The `Active` secret of that name in the plan's scope.
    secret_id: String,
    /// `weft.secrets.SecretKey`: the key the grant names (cloudspec 48a2311), `value` when it
    /// names none.
    key: String,
    /// `weft.secrets.DeliveryMode`.
    mode: String,
    /// The variable (`EnvVar`) or the path (`File`).
    target: String,
    /// `weft.secrets.VersionPin`.
    pin: String,
}

/// The grants of each process part of `submission` (by key, refused parts left out), each secret
/// resolved by its name in `scope_id`: an `Active` secret of that name, of kind `Platform` in the
/// scope marked as the platform's, else of kind `Scope`. The first grant whose secret the scope
/// does not hold is the route's `422` `{"refusal": "GrantSecretMissing", "part", "secret"}`, and
/// no command runs: a grant is never left out silently, and weft makes no secret of its own.
/// Each grant names the key its entry names (cloudspec 48a2311), else the key `value` (a
/// submission of an older pin, whose secrets hold one value under that key). The first grant
/// whose secret's latest version holds no value under its key is the route's `422`
/// `{"refusal": "KeyNotInVersion", "part", "secret", "key"}`, and no command runs: the check of
/// `GrantSecret`'s `key-not-in-latest` ([`latest_lacks`]), made before the unit so the refusal
/// names the part and the secret.
fn grants(
    ports: &Ports,
    submission: &Submission,
    scope_id: &str,
) -> Result<BTreeMap<String, Vec<Grant>>, Response> {
    let platform = ScopeStorage::get(ports, &ScopeId(Uuid(scope_id.to_owned())))
        .is_some_and(|scope| scope.data.platform == Some(true));
    let kind = if platform {
        SecretScope::Platform
    } else {
        SecretScope::Scope
    };
    let secrets = SecretStorage::list(ports);
    let mut out = BTreeMap::new();
    for profile in PROFILES.iter().filter(|profile| profile.host_process) {
        for (key, part) in parts(submission, profile) {
            let mut list = Vec::new();
            for entry in part
                .get("grants")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                let text = |field: &str| {
                    entry
                        .get(field)
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned()
                };
                let secret = text("secret");
                let found = secrets.iter().find(|row| {
                    row.state == SecretState::Active
                        && row.data.scope == kind
                        && row.data.scope_id.0 .0 == scope_id
                        && row.data.name.0 == secret
                });
                let Some(found) = found else {
                    return Err(Response::new(
                        422,
                        http::JSON,
                        json!({"refusal": "GrantSecretMissing", "part": key, "secret": secret})
                            .to_string(),
                    ));
                };
                let secret_key = Some(text("key"))
                    .filter(|named| !named.is_empty())
                    .unwrap_or_else(|| "value".to_owned());
                if latest_lacks(ports, &found.data.secret_id, &secret_key) {
                    return Err(Response::new(
                        422,
                        http::JSON,
                        json!({"refusal": "KeyNotInVersion", "part": key, "secret": secret, "key": secret_key})
                            .to_string(),
                    ));
                }
                list.push(Grant {
                    secret_id: found.data.secret_id.0 .0.clone(),
                    secret,
                    key: secret_key,
                    mode: text("mode"),
                    target: text("target"),
                    pin: text("pin"),
                });
            }
            if !list.is_empty() {
                out.insert(key, list);
            }
        }
    }
    Ok(out)
}

/// Whether a newest version of `secret_id` (one no version of the secret was created after) holds
/// no value under `key`; `false` for a secret with no version. The rule of `GrantSecret`'s
/// `key-not-in-latest` for a grant following `Latest`, which every grant of a submission does.
fn latest_lacks(ports: &Ports, secret_id: &SecretId, key: &str) -> bool {
    let versions: Vec<_> = SecretVersionStorage::list(ports)
        .into_iter()
        .filter(|version| version.data.secret_id == *secret_id)
        .collect();
    versions.iter().any(|version| {
        let created = instant(&version.data.created_at);
        let newer = versions.iter().any(|other| {
            instant(&other.data.created_at)
                .zip(created)
                .is_some_and(|(other, this)| other > this)
        });
        !newer && !version.data.keys.iter().any(|held| held.0 == key)
    })
}

/// `weft.secrets.GrantSecret` of `grant` to the workload identity `identity` of part `key`, as
/// the caller, after its workload is defined (a `Platform` secret reaches only a `Defined`
/// workload of the platform's scope); an `Active` grant of the same secret and key to the same
/// identity and target, from an earlier apply, is kept and not sent again (one of another key
/// holds the target, which `GrantSecret` refuses as `target-taken`). The grant names the key
/// [`Grant::key`]. The entry of the route's `grants`: `{"part", "secret", "key", "target",
/// "grant_id"}`, its `key` the one the `SecretGranted` event names (the kept grant's, when one is
/// kept).
fn grant_secret(
    sender: &mut Sender<'_, '_, '_>,
    scope_id: &str,
    identity: &str,
    key: &str,
    grant: &Grant,
) -> Result<Value, Response> {
    let kept = SecretGrantStorage::list(sender.ports)
        .into_iter()
        .find(|row| {
            row.state == SecretGrantState::Active
                && row.data.secret_id.0 .0 == grant.secret_id
                && row.data.key.0 == grant.key
                && row.data.identity.0 == identity
                && row.data.target.0 == grant.target
        });
    let (grant_id, granted_key) = match kept {
        Some(row) => (row.data.grant_id.0 .0, row.data.key.0),
        None => {
            let answer = sender.send(
                "weft.secrets.GrantSecret",
                json!({
                    "secret_id": grant.secret_id,
                    "scope_id": scope_id,
                    "key": grant.key,
                    "identity": identity,
                    "mode": grant.mode,
                    "target": grant.target,
                    "pin": grant.pin,
                    "pinned_version_id": null,
                }),
            )?;
            (published(&answer, "grant_id"), published(&answer, "key"))
        }
    };
    Ok(json!({
        "part": key,
        "secret": grant.secret,
        "key": granted_key,
        "target": grant.target,
        "grant_id": grant_id,
    }))
}

/// The served port that carries one link: its name on the serving end, its TCP port (0 for a
/// unix or FIFO port) and the protocol word it names, if any.
struct Carrier {
    name: String,
    port: i64,
    protocol: Option<String>,
    path: bool,
}

/// One egress destination `<host>:<port>` of the part `part`.
struct Egress {
    part: String,
    host: String,
    port: i64,
}

/// The name of `link` in refusals and in an egress's `link`: `<from> -> <to> carries <carries>`,
/// as cloudspec writes it.
fn link_name(link: &Value) -> String {
    let word = |field: &str| link.get(field).and_then(Value::as_str).unwrap_or_default();
    format!(
        "{} -> {} carries {}",
        word("from"),
        word("to"),
        word("carries")
    )
}

/// The links of `submission`'s architecture, in its order, as its coverage maps them
/// ([`LeftOut::applied`]): a link it marks `refused` (`links[<n>]`) is left out, so it is
/// neither checked for a carrier nor recorded.
fn links(submission: &Submission) -> Vec<Value> {
    let refused = LeftOut::of(submission);
    submission
        .architecture()
        .get("links")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .enumerate()
        .filter_map(|(n, link)| refused.applied(&format!("links[{n}]"), link))
        .collect()
}

/// The ports the part `key` serves: the `ports` of a workload part
/// ([`weft_cloudspec::is_workload`]), as its coverage maps them (a refused part serves none, a
/// refused `parts.<key>.ports[<n>]` is not served); none for any other part (an actor serves
/// nothing).
fn served(submission: &Submission, key: &str) -> Vec<Value> {
    LeftOut::of(submission)
        .part(submission, key)
        .filter(weft_cloudspec::is_workload)
        .and_then(|part| part.get("ports").and_then(Value::as_array).cloned())
        .unwrap_or_default()
}

/// The TCP port of a `ports` entry (`port`, or `tcp`), absent for a unix or FIFO port.
fn tcp_port(port: &Value) -> Option<i64> {
    port.get("port")
        .or_else(|| port.get("tcp"))
        .and_then(Value::as_i64)
}

/// The protocol word of a `ports` entry.
fn protocol_of(port: &Value) -> Option<&str> {
    port.get("protocol").and_then(Value::as_str)
}

/// The carrier of `port`, a `ports` entry.
fn carrier_of(port: &Value) -> Carrier {
    let text = |field: &str| port.get(field).and_then(Value::as_str).map(str::to_owned);
    Carrier {
        name: text("name").unwrap_or_default(),
        port: tcp_port(port).unwrap_or(0),
        protocol: text("protocol"),
        path: tcp_port(port).is_none(),
    }
}

/// The port that carries each link of `submission` the coverage does not refuse ([`links`]), in
/// its order (`story:slot-node-network`):
///
/// - `to_port: <name>` names a port of the target part;
/// - otherwise the serving end (the target; the caller of a link with `data: pull`, which the
///   receiver pulls from) carries it on its served TCP port whose `protocol` equals the link's,
///   or on its only TCP port when that one names no protocol.
///
/// The first link no served port carries is the route's `422` `{"refusal": "LinkPortNotServed",
/// "link", "to_port"}` (or `"protocol"`), before any command runs.
fn carriers(submission: &Submission) -> Result<Vec<Carrier>, Response> {
    links(submission)
        .iter()
        .map(|link| {
            let word = |field: &str| link.get(field).and_then(Value::as_str);
            if let Some(to_port) = word("to_port") {
                return served(submission, word("to").unwrap_or_default())
                    .iter()
                    .find(|port| port.get("name").and_then(Value::as_str) == Some(to_port))
                    .map(carrier_of)
                    .ok_or_else(|| {
                        not_served(json!({"link": link_name(link), "to_port": to_port}))
                    });
            }
            let protocol = word("protocol");
            let serving = if word("data") == Some("pull") {
                word("from")
            } else {
                word("to")
            };
            let tcp: Vec<Value> = served(submission, serving.unwrap_or_default())
                .into_iter()
                .filter(|port| tcp_port(port).is_some())
                .collect();
            tcp.iter()
                .find(|port| protocol.is_some() && protocol_of(port) == protocol)
                .or_else(|| match tcp.as_slice() {
                    [only] if protocol_of(only).is_none() => Some(only),
                    _ => None,
                })
                .map(carrier_of)
                .ok_or_else(|| not_served(json!({"link": link_name(link), "protocol": protocol})))
        })
        .collect()
}

/// The `422` `LinkPortNotServed` with the members of `refusal`.
fn not_served(mut refusal: Value) -> Response {
    refusal["refusal"] = json!("LinkPortNotServed");
    Response::new(422, http::JSON, refusal.to_string())
}

/// Refuses a socket-activated port (`story:slot-node-network`): a process part's port with
/// `activation: socket` is the route's `422` `{"refusal": "SocketActivationUnsupported", "part",
/// "port"}` (the first, in key order), before any command runs. weft makes no socket for a
/// process: the process makes its own.
fn activations(submission: &Submission) -> Result<(), Response> {
    for (key, part) in parts(submission, &PROCESS) {
        for port in part
            .get("ports")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let activation = port.get("activation").and_then(Value::as_str);
            if activation.map(variant).as_deref() == Some("Socket") {
                return Err(Response::new(
                    422,
                    http::JSON,
                    json!({
                        "refusal": "SocketActivationUnsupported",
                        "part": key,
                        "port": port.get("name"),
                    })
                    .to_string(),
                ));
            }
        }
    }
    Ok(())
}

/// The egress destinations of each process part (`story:slot-node-network`), in key order:
///
/// - an entry with `link:` names a link of the architecture (its `<from> -> <to> carries
///   <carries>`), which is admitted with the links (one the coverage refuses is named, so the
///   entry is not refused, and is not recorded); an entry whose `link` names none, or that
///   names a part (`to:`) without a link, is the route's `422` `{"refusal": "EgressLinkMissing",
///   "part", "egress"}`;
/// - an entry named `<host>:<port>` is a destination, declared as an `egress` claim of the part;
///   any other entry is the route's `422` `{"refusal": "EgressUnreadable", "part", "egress"}`.
///
/// Both before any command runs.
fn egress(submission: &Submission) -> Result<Vec<Egress>, Response> {
    let names: BTreeSet<String> = submission
        .architecture()
        .get("links")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(link_name)
        .collect();
    let mut destinations = Vec::new();
    for (key, part) in parts(submission, &PROCESS) {
        for entry in part
            .get("egress")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let name = entry
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let refused = |refusal: &str| {
                Response::new(
                    422,
                    http::JSON,
                    json!({"refusal": refusal, "part": key, "egress": name}).to_string(),
                )
            };
            match entry.get("link").and_then(Value::as_str) {
                Some(link) if names.contains(link) => continue,
                Some(_) => return Err(refused("EgressLinkMissing")),
                None if entry.get("to").is_some() => return Err(refused("EgressLinkMissing")),
                None => {}
            }
            let (host, port) = name
                .rsplit_once(':')
                .and_then(|(host, port)| Some((host, port.parse::<i64>().ok()?)))
                .filter(|(host, _)| !host.is_empty())
                .ok_or_else(|| refused("EgressUnreadable"))?;
            destinations.push(Egress {
                part: key.clone(),
                host: host.to_owned(),
                port,
            });
        }
    }
    Ok(destinations)
}

/// Records each link of `submission` with `weft.architecture.AddLink`, as the caller, on the port
/// that carries it (`carriers`, in the same order; `story:slot-node-network`, data links since
/// `story:slot-node-host-paths`): its two ends (`from`, `to`) as components of the formation (a
/// component of that name is reused, else `weft.architecture.AddComponent` adds it: an actor part
/// such as `agent-session` has no workload), its protocol (the link's, else the carrier's, else
/// `tcp`; `ssh` is `Ssh`), the carrier's TCP port and the direction of a data link; the carrier's
/// name is kept beside the link ([`weft_impl::links::set_to_port`]). A link carried by a unix or
/// FIFO port names that port by name (`to_port`) and no protocol or number (cloudspec 00cddb2).
/// The link's `from_port`, the out port of its caller, is kept as the link names it (cloudspec
/// af65fd2).
/// A link of the formation with the same ends, protocol, port and direction is kept, not added
/// again.
/// weft moves no data: the parts move it over the carrier. The links recorded, in the
/// architecture's order: `{"from", "to", "data", "link_id", "port", "to_port"}`.
fn record_links(
    sender: &mut Sender<'_, '_, '_>,
    submission: &Submission,
    carriers: &[Carrier],
    formation_id: &str,
    scope_id: &str,
) -> Result<Vec<Value>, Response> {
    let mut recorded = Vec::new();
    for (link, carrier) in links(submission).iter().zip(carriers) {
        let word = |field: &str| link.get(field).and_then(Value::as_str);
        let (from, to) = (
            word("from").unwrap_or_default(),
            word("to").unwrap_or_default(),
        );
        let caller = component_or_added(sender, formation_id, scope_id, from)?;
        let target = component_or_added(sender, formation_id, scope_id, to)?;
        // A unix or FIFO port has a name and no number, so its link names it by name and names no
        // protocol (cloudspec 00cddb2, story:link-to-port-in-blocks).
        let (protocol, port, to_port) = if carrier.path {
            (None, None, Some(carrier.name.clone()))
        } else {
            let protocol = word("protocol")
                .or(carrier.protocol.as_deref())
                .unwrap_or("tcp");
            (Some(variant(protocol)), Some(carrier.port), None)
        };
        let data = word("data").map(variant);
        let held = weft_impl::links::list(sender.ports)
            .into_iter()
            .find(|row| {
                let row = &row.data;
                row.formation_id.0 .0 == formation_id
                    && row.caller_component_id.0 .0 == caller
                    && row.target_component_id.0 .0 == target
                    && row.protocol.map(|protocol| format!("{protocol:?}")) == protocol
                    && row.port.as_ref().map(|port| port.0) == port
                    && row.to_port == to_port
                    && row.data.as_ref().map(|data| format!("{data:?}")) == data
            });
        let link_id = match held {
            Some(row) => row.data.link_id.0 .0,
            None => published(
                &sender.send(
                    "weft.architecture.AddLink",
                    json!({
                        "formation_id": formation_id,
                        "scope_id": scope_id,
                        "caller_component_id": caller,
                        "target_component_id": target,
                        "protocol": protocol,
                        "port": port,
                        "to_port": to_port,
                        "from_port": word("from_port"),
                        "data": data,
                    }),
                )?,
                "link_id",
            ),
        };
        weft_impl::links::set_to_port(sender.ports, &LinkId(Uuid(link_id.clone())), &carrier.name);
        recorded.push(json!({
            "from": from,
            "to": to,
            "data": data,
            "link_id": link_id,
            "port": carrier.port,
            "to_port": carrier.name,
        }));
    }
    Ok(recorded)
}

/// Puts each part of the architecture's `border` on the formation's border with
/// `weft.architecture.AddToBorder`, as the caller (`story:slot-node-network`), its component
/// added where the formation has none of that name. No route is added: an edge endpoint would
/// name one. An entry the coverage refuses (`border.<part>`, as cloudspec names a border entry;
/// `border` refuses them all) is left out. The parts put on the border, in the architecture's
/// order.
fn record_border(
    sender: &mut Sender<'_, '_, '_>,
    submission: &Submission,
    formation_id: &str,
    scope_id: &str,
) -> Result<Vec<String>, Response> {
    let refused = LeftOut::of(submission);
    let names: Vec<String> = submission
        .architecture()
        .get("border")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter(|name| !refused.contains("border") && !refused.contains(&format!("border.{name}")))
        .map(str::to_owned)
        .collect();
    for name in &names {
        let component_id = component_or_added(sender, formation_id, scope_id, name)?;
        sender.send(
            "weft.architecture.AddToBorder",
            json!({"formation_id": formation_id, "scope_id": scope_id, "component_id": component_id}),
        )?;
    }
    Ok(names)
}

/// The resource class of an egress claim.
const EGRESS_CLASS: &str = "egress";

/// Declares each egress destination with `weft.claims.DeclareClaim`, as the caller
/// (`story:slot-node-network`): class [`EGRESS_CLASS`], amount 1, sharing `Exclusive`, held by
/// the component of its part (`ComponentHolder`, the workload identity `identity` gives the part),
/// allowing that one host and port. Under isolation `None` nothing enforces it: the claim is what
/// a confined level enforces later. The claims declared: `{"part", "host", "port", "claim_id"}`.
fn declare_egress(
    sender: &mut Sender<'_, '_, '_>,
    egress: &[Egress],
    scope_id: &str,
    identity: impl Fn(&str) -> String,
) -> Result<Vec<Value>, Response> {
    let mut declared = Vec::new();
    for destination in egress {
        let claim_id = published(
            &sender.send(
                "weft.claims.DeclareClaim",
                json!({
                    "scope_id": scope_id,
                    "holder": {"kind": "component", "value": {"identity": identity(&destination.part)}},
                    "class_name": EGRESS_CLASS,
                    "amount": 1,
                    "sharing": "Exclusive",
                    "device_model": null,
                    "volume_id": null,
                    "filesystem_id": null,
                    "bucket_id": null,
                    "domain_name": null,
                    "egress_allow": [{"host": destination.host, "port": destination.port}],
                }),
            )?,
            "claim_id",
        );
        declared.push(json!({
            "part": destination.part,
            "host": destination.host,
            "port": destination.port,
            "claim_id": claim_id,
        }));
    }
    Ok(declared)
}

/// The component of `formation_id` named `name`, added with `weft.architecture.AddComponent` as
/// the caller when there is none.
fn component_or_added(
    sender: &mut Sender<'_, '_, '_>,
    formation_id: &str,
    scope_id: &str,
    name: &str,
) -> Result<String, Response> {
    if let Some(id) = component(sender.ports, formation_id, name) {
        return Ok(id);
    }
    Ok(published(
        &sender.send(
            "weft.architecture.AddComponent",
            json!({"formation_id": formation_id, "scope_id": scope_id, "name": name}),
        )?,
        "component_id",
    ))
}

/// Refuses a process part whose host directory is seen elsewhere than at its own path
/// (`story:slot-node-host-paths`): a process runs with isolation `None`, which sees the host
/// without a mount, so every `volumes` entry names `mount: same`. The first such entry, in key
/// order, is the route's `422` `{"refusal": "MountNotSame", "part", "host_path", "mount"}`, before
/// any command runs.
fn mounts(submission: &Submission) -> Result<(), Response> {
    for (key, part) in parts(submission, &PROCESS) {
        for volume in part
            .get("volumes")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let mount = volume.get("mount").and_then(Value::as_str);
            if mount != Some(SAME) {
                return Err(Response::new(
                    422,
                    http::JSON,
                    json!({
                        "refusal": "MountNotSame",
                        "part": key,
                        "host_path": volume.get("host_path"),
                        "mount": mount,
                    })
                    .to_string(),
                ));
            }
        }
    }
    Ok(())
}

/// Refuses a service part weft cannot run (`story:cloudspec-service-parts`): the first, in key
/// order, is the route's `422` `{"refusal": "ServiceFieldUnsupported", "part", "field"}`, before
/// any command runs, its field the first of
///
/// - `isolation`, other than `container` (absent too: a service never runs as a host process,
///   and isolation defaults to deny);
/// - `replicas`, present and other than 1 (the apply rolls out one replica);
/// - `image`, naming no `sha256` digest ([`image_digest`]: weft runs an image by its digest).
///
/// A field the coverage refuses is read as absent ([`parts`]).
fn services(submission: &Submission) -> Result<(), Response> {
    for (key, part) in parts(submission, &SERVICE) {
        let isolation = part.get("isolation").and_then(Value::as_str).map(variant);
        let field = if isolation.as_deref() != Some("Container") {
            Some("isolation")
        } else if part
            .get("replicas")
            .is_some_and(|replicas| replicas.as_i64() != Some(1))
        {
            Some("replicas")
        } else if image_digest(&part).is_none() {
            Some("image")
        } else {
            None
        };
        if let Some(field) = field {
            return Err(Response::new(
                422,
                http::JSON,
                json!({"refusal": "ServiceFieldUnsupported", "part": key, "field": field})
                    .to_string(),
            ));
        }
    }
    Ok(())
}

/// The digest a part's `image` names: the text after its last `@` (or the whole text), when it
/// is `sha256:` and 64 lowercase hex digits; none for an image named by a tag alone.
fn image_digest(part: &Value) -> Option<&str> {
    let image = part.get("image")?.as_str()?;
    let digest = image.rsplit_once('@').map_or(image, |(_, digest)| digest);
    let hex = digest.strip_prefix("sha256:")?;
    let lower_hex = |b: u8| b.is_ascii_digit() || (b'a'..=b'f').contains(&b);
    (hex.len() == 64 && hex.bytes().all(lower_hex)).then_some(digest)
}

/// The cpu a workload of `profile` claims for `part`: for an image, the part's
/// `claims.cpu_millis` rounded up to whole cpus (the class `cpu` counts cpus), at least 1;
/// otherwise, and for an image whose claims name no cpu, the profile's.
fn cpu(profile: &Profile, part: &Value) -> i64 {
    part.get("claims")
        .and_then(|claims| claims.get("cpu_millis"))
        .and_then(Value::as_i64)
        .filter(|_| profile.image)
        .map_or(profile.cpu, |millis| {
            millis.saturating_add(999).div_euclid(1000).max(1)
        })
}

/// The commands of one apply, sent in its unit.
struct Sender<'u, 'a, 'h> {
    unit: &'u mut Unit<'a>,
    ports: &'h Ports,
    caller: Option<&'h Caller>,
    attributes: CallerAttributes,
}

impl Sender<'_, '_, '_> {
    /// `command` (a qualified name) with `input`, as the request's caller: its answer when it
    /// accepted; otherwise the unit commits nothing and the refusal is the error.
    fn send(&mut self, command: &str, input: Value) -> Result<Response, Response> {
        let attributes = self.attributes.clone();
        self.run(self.caller.copied(), attributes, command, input)
    }

    /// `command` as `weft.actors.ReleaseController` with `attributes`, as [`Sender::send`].
    fn as_controller(
        &mut self,
        attributes: &CallerAttributes,
        command: &str,
        input: Value,
    ) -> Result<Response, Response> {
        self.as_actor(Actor::ReleaseController, attributes, command, input)
    }

    /// `command` as the system actor `actor` with `attributes`, as [`Sender::send`].
    fn as_actor(
        &mut self,
        actor: Actor,
        attributes: &CallerAttributes,
        command: &str,
        input: Value,
    ) -> Result<Response, Response> {
        self.run(Some(Caller { actor }), attributes.clone(), command, input)
    }

    fn run(
        &mut self,
        caller: Option<Caller>,
        attributes: CallerAttributes,
        command: &str,
        input: Value,
    ) -> Result<Response, Response> {
        let short = command.rsplit('.').next().unwrap_or(command);
        let request = Request {
            method: "POST".to_owned(),
            path: format!("/weft/commands/{short}"),
            body: input.to_string().into_bytes(),
            ..Request::default()
        };
        let ports = self.ports;
        let answer = self.unit.run(
            Some(command),
            caller.as_ref().map(|caller| caller.actor.name()),
            |system| {
                ports.set_caller(attributes);
                let answer = if weft_api::ROUTES
                    .iter()
                    .any(|(_, path)| *path == request.path)
                {
                    weft_api::dispatch_with_events(system, caller.as_ref(), &request)
                } else {
                    weft_control::dispatch_with_events(system, caller.as_ref(), &request)
                };
                ports.set_caller(CallerAttributes::default());
                answer
            },
        );
        if (200..300).contains(&answer.status) {
            Ok(answer)
        } else {
            self.unit.abort();
            Err(answer)
        }
    }
}

/// The submission kept for the source `plan` names, or the `501` of a source with no readable
/// file (the submission route keeps the file with the source, so this is no state a caller
/// makes).
fn source_file(ports: &Ports, plan: &PlanSnapshot) -> Result<Submission, Response> {
    let unreadable = || {
        Response::unfinished(
            "the plan's source has no kept file that reads as a cloudspec submission",
            false,
        )
    };
    let source_id = plan.data.source_id.as_ref().ok_or_else(unreadable)?;
    let source = DeploymentSourceStorage::get(ports, source_id).ok_or_else(unreadable)?;
    let bytes =
        weft_impl::documents::get(ports, &source.data.source_digest).ok_or_else(unreadable)?;
    Submission::read(&bytes).map_err(|_| unreadable())
}

/// The coverage statuses whose objects the apply leaves out: `refused` (`story:cloudspec-apply-args`)
/// and `not_expressed` (cloudspec c1b38be, `story:cloudspec-pin-a8e1de6`: an object cloudspec does
/// not express yet, left out of what the step writes while the run goes on; no refusal, and listed
/// in the apply's answer by [`not_expressed`]).
const LEFT_OUT: [&str; 2] = ["refused", "not_expressed"];

/// The entries of every step of `submission`'s coverage, each with the name of its step, in the
/// coverage's order.
fn coverage_entries(submission: &Submission) -> impl Iterator<Item = (&str, &Value)> {
    submission
        .coverage()
        .get("steps")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .flat_map(|step| {
            let name = step.get("step").and_then(Value::as_str).unwrap_or_default();
            step.get("entries")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .map(move |entry| (name, entry))
        })
}

/// The apply's `not_expressed`: each coverage entry of status `not_expressed`, of every step in
/// the coverage's order, as `{"step", "object", "reason", "gap"}` (`gap` only when the entry names
/// one). The apply leaves each out ([`LeftOut`]) and goes on: none is a refusal.
fn not_expressed(submission: &Submission) -> Vec<Value> {
    coverage_entries(submission)
        .filter(|(_, entry)| entry.get("status").and_then(Value::as_str) == Some("not_expressed"))
        .map(|(step, entry)| {
            let mut listed = json!({
                "step": step,
                "object": entry.get("object").cloned().unwrap_or(Value::Null),
                "reason": entry.get("reason").cloned().unwrap_or(Value::Null),
            });
            if let Some(gap) = entry.get("gap") {
                listed["gap"] = gap.clone();
            }
            listed
        })
        .collect()
}

/// What the coverage of a submission leaves out: the `object` of each entry with a status of
/// [`LEFT_OUT`], `refused` or `not_expressed`, the path of a construct of the architecture, such
/// as `parts.<key>`, `parts.<key>.volumes[0]`, `parts.<key>.ports[0]`,
/// `parts.<key>.environment.<NAME>`, `links[4]` or `border.<part>`. The apply applies none of
/// them: it reads every part and link through [`LeftOut::applied`] and every border entry through
/// [`LeftOut::contains`].
struct LeftOut(BTreeSet<String>);

impl LeftOut {
    fn of(submission: &Submission) -> Self {
        LeftOut(
            coverage_entries(submission)
                .filter(|(_, entry)| {
                    entry
                        .get("status")
                        .and_then(Value::as_str)
                        .is_some_and(|status| LEFT_OUT.contains(&status))
                })
                .filter_map(|(_, entry)| entry.get("object").and_then(Value::as_str))
                .map(str::to_owned)
                .collect(),
        )
    }

    /// Whether the coverage leaves `path` out.
    fn contains(&self, path: &str) -> bool {
        self.0.contains(path)
    }

    /// `value`, found at `path`, without what the coverage leaves out: `None` when it leaves out
    /// `path` itself; else each member `name` of an object (path `<path>.<name>`) and each
    /// element `n` of a list (path `<path>[<n>]`, `n` its place in the submission) is kept as
    /// this answers for it, and a list that loses all its elements so is dropped from its
    /// object, as if the submission had not named it.
    fn applied(&self, path: &str, value: &Value) -> Option<Value> {
        if self.contains(path) {
            return None;
        }
        Some(match value {
            Value::Object(members) => members
                .iter()
                .filter_map(|(name, member)| {
                    let kept = self.applied(&format!("{path}.{name}"), member)?;
                    let emptied = matches!(
                        (member, &kept),
                        (Value::Array(before), Value::Array(after))
                            if after.is_empty() && !before.is_empty()
                    );
                    (!emptied).then(|| (name.clone(), kept))
                })
                .collect::<serde_json::Map<_, _>>()
                .into(),
            Value::Array(elements) => elements
                .iter()
                .enumerate()
                .filter_map(|(n, element)| self.applied(&format!("{path}[{n}]"), element))
                .collect(),
            scalar => scalar.clone(),
        })
    }

    /// The part `key` of `submission` as [`LeftOut::applied`] answers for `parts.<key>`.
    fn part(&self, submission: &Submission, key: &str) -> Option<Value> {
        let part = submission.architecture().get("parts")?.get(key)?;
        self.applied(&format!("parts.{key}"), part)
    }
}

/// The parts of `profile`'s kind in `submission`, by key, as its coverage maps them
/// ([`LeftOut::applied`]): a part it marks `refused` (`parts.<key>`) is left out, and so is
/// whatever it refuses inside a part it maps (`parts.<key>.volumes[0]`, ...).
fn parts(submission: &Submission, profile: &Profile) -> Vec<(String, Value)> {
    let refused = LeftOut::of(submission);
    let mut parts: Vec<(String, Value)> = submission
        .architecture()
        .get("parts")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter(|(_, part)| {
            weft_cloudspec::is_workload(part)
                && part.get("kind").and_then(Value::as_str) == Some(profile.part_kind)
        })
        .filter_map(|(key, _)| Some((key.clone(), refused.part(submission, key)?)))
        .collect();
    parts.sort_by(|a, b| a.0.cmp(&b.0));
    parts
}

/// The `node_selector` of each part of a `Daemon` profile of `submission` (process and service
/// parts, by key, refused parts left out): the resolved placement of its scope (`in`) and of its
/// `per` scope ([`placement::selector`]), empty for a part whose scope has no placement and no
/// `per`. The first part, in key order, whose placement names no pool or node, or whose `per`
/// scope has no placement, is the route's `422` refusal ([`refused`]).
fn selectors(
    ports: &Ports,
    submission: &Submission,
) -> Result<BTreeMap<String, BTreeMap<String, String>>, Response> {
    let mut selectors = BTreeMap::new();
    let mut daemons: Vec<(String, Value)> = PROFILES
        .iter()
        .filter(|profile| matches!(profile.shape, Shape::Daemon))
        .flat_map(|profile| parts(submission, profile))
        .collect();
    daemons.sort_by(|a, b| a.0.cmp(&b.0));
    for (key, part) in daemons {
        let scope = |field: &str| part.get(field).and_then(Value::as_str);
        let own = match scope("in") {
            Some(name) => submission
                .placement(name)
                .map(|placed| resolve(ports, &key, name, &placed))
                .transpose()?,
            None => None,
        };
        let per = match scope("per") {
            Some(name) => {
                let placed = submission
                    .placement(name)
                    .ok_or_else(|| refused("UnplacedPerScope", &key, name, None))?;
                Some(resolve(ports, &key, name, &placed)?)
            }
            None => None,
        };
        let mut selector = placement::selector(own.as_ref(), per.as_ref());
        if per.is_none() {
            if let Some(scope) = scope("in") {
                selector.extend(parity_entries(ports, submission, &key, scope)?);
            }
        }
        selectors.insert(key, selector);
    }
    Ok(selectors)
}

/// The parities of `submission`'s architecture (`story:slot-node-single-rules`), as its coverage
/// maps them (`parity`, or `parity[<n>]` of a list, refused: left out): each `{scopes, facts}`;
/// an architecture's `parity` is one such object or a list of them.
fn parities(submission: &Submission) -> Vec<Value> {
    let Some(parity) = submission.architecture().get("parity") else {
        return Vec::new();
    };
    match LeftOut::of(submission).applied("parity", parity) {
        Some(Value::Array(list)) => list,
        Some(object @ Value::Object(_)) => vec![object],
        _ => Vec::new(),
    }
}

/// The selector entries ([`placement::Parity::entry`]) of each parity that names `scope`, the
/// scope the part `part` is in: the parity's facts and the resolved placements of its other
/// scopes (a scope without a placement has no nodes and holds nothing). A placement that names no
/// pool or node is the route's `422` refusal, as for the part's own scope ([`resolve`]).
///
/// A part `per` another scope gets none (the caller passes no such part): it runs once for each
/// node of that scope, between the scopes, as slot's toolchain refresh does, which is what makes
/// the facts equal; holding it back by the facts it is to make equal would never let them be.
fn parity_entries(
    ports: &Ports,
    submission: &Submission,
    part: &str,
    scope: &str,
) -> Result<Vec<(String, String)>, Response> {
    let mut entries = Vec::new();
    for (index, parity) in parities(submission).iter().enumerate() {
        let words = |field: &str| -> Vec<String> {
            parity
                .get(field)
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        };
        let scopes = words("scopes");
        if !scopes.iter().any(|named| named == scope) {
            continue;
        }
        let mut peers = Vec::new();
        for other in scopes.iter().filter(|named| *named != scope) {
            if let Some(placed) = submission.placement(other) {
                peers.push(resolve(ports, part, other, &placed)?);
            }
        }
        entries.push(placement::Parity::entry(index, &words("facts"), &peers));
    }
    Ok(entries)
}

/// Refuses a reload that hands over to a new process (`story:slot-node-single-rules`): a process
/// part whose `upgrade` names `reload` with `new_pid: true` is the route's `422` `{"refusal":
/// "ReloadNewPidUnsupported", "part"}` (the first, in key order), before any command runs. The
/// node signals the running process and keeps its pid; it follows no hand-over.
fn upgrades(submission: &Submission) -> Result<(), Response> {
    for (key, part) in parts(submission, &PROCESS) {
        let new_pid = part
            .get("upgrade")
            .and_then(|upgrade| upgrade.get("reload"))
            .and_then(|reload| reload.get("new_pid"))
            .and_then(Value::as_bool);
        if new_pid == Some(true) {
            return Err(Response::new(
                422,
                http::JSON,
                json!({"refusal": "ReloadNewPidUnsupported", "part": key}).to_string(),
            ));
        }
    }
    Ok(())
}

/// The nodes `placed` names for the scope `scope` of `part`: the pool of that name that is not
/// `Deleted` (the least identity of several), or the node of that name (`Node.name`, as
/// `PlanFromSource`'s `unknown-placement-host` reads it; `story:placement-host-by-name`) that is
/// not `Gone` (the least identity of several: `ProvisionPoolNode` keeps a name to one node of a
/// cloud).
fn resolve(ports: &Ports, part: &str, scope: &str, placed: &Placement) -> Result<Nodes, Response> {
    match placed {
        Placement::Pool(name) => NodePoolStorage::list(ports)
            .into_iter()
            .filter(|row| row.state != NodePoolState::Deleted && &row.data.name == name)
            .map(|row| row.data.node_pool_id)
            .min_by(|a, b| a.0 .0.cmp(&b.0 .0))
            .map(Nodes::Pool)
            .ok_or_else(|| refused("UnknownPlacementPool", part, scope, Some(name))),
        Placement::Host(name) => NodeStorage::list(ports)
            .into_iter()
            .filter(|row| row.state != NodeState::Gone && &row.data.name == name)
            .map(|row| row.data.node_id)
            .min_by(|a, b| a.0 .0.cmp(&b.0 .0))
            .map(Nodes::Host)
            .ok_or_else(|| refused("UnknownPlacementHost", part, scope, Some(name))),
    }
}

/// The route's `422` refusal `refusal` of the placement of `scope`, for the part `part`, naming
/// `name`.
fn refused(refusal: &str, part: &str, scope: &str, name: Option<&str>) -> Response {
    Response::new(
        422,
        http::JSON,
        json!({"refusal": refusal, "part": part, "scope": scope, "name": name}).to_string(),
    )
}

/// The registered runtime named `name` (the least identity of several); a new identity, which
/// names no runtime, when none is registered, so `DefineWorkload` answers `no-runtime`.
fn runtime(ports: &Ports, name: &str) -> String {
    RuntimeStorage::list(ports)
        .into_iter()
        .filter(|row| row.state == RuntimeState::Registered && row.data.name == name)
        .map(|row| row.data.runtime_id.0 .0)
        .min()
        .unwrap_or_else(mint)
}

/// The component of `formation_id` named `name`.
fn component(ports: &Ports, formation_id: &str, name: &str) -> Option<String> {
    ComponentStorage::list(ports)
        .into_iter()
        .find(|row| row.data.formation_id.0 .0 == formation_id && row.data.name.0 == name)
        .map(|row| row.data.component_id.0 .0)
}

/// The input of `DefineWorkload` for the part `key` with `profile`; a `Daemon` takes `selector`
/// as its `node_selector` (none: empty).
fn define_workload(
    profile: &Profile,
    scope_id: &str,
    identity: &str,
    key: &str,
    runtime_id: &str,
    part: &Value,
    selector: Option<&BTreeMap<String, String>>,
) -> Value {
    let (shape, settings) = match profile.shape {
        Shape::Job {
            parallelism,
            gang,
            max_retries,
            backoff,
        } => (
            "Job",
            json!({
                "shape": "job",
                "value": {
                    "parallelism": parallelism,
                    "gang": gang,
                    "max_retries": max_retries,
                    "backoff": backoff,
                },
            }),
        ),
        Shape::Daemon => (
            "Daemon",
            json!({"shape": "daemon", "value": {"node_selector": selector.cloned().unwrap_or_default()}}),
        ),
    };
    let mut input = json!({
        "scope_id": scope_id,
        "identity": identity,
        "component": key,
        "package_kind": profile.package_kind,
        "artifact_digest": if profile.image {
            image_digest(part).unwrap_or_default()
        } else {
            profile.artifact_digest
        },
        "runtime_id": runtime_id,
        "isolation": profile.isolation,
        "shape": shape,
        "settings": settings,
        "claims": [{"name": "cpu", "class": "cpu", "amount": cpu(profile, part), "selector": {}}],
        "processes": [{
            "name": profile.process,
            "role": "Main",
            "command": command(part),
            "environment": environment(part.get("environment")),
            "checks": if profile.host_process { checks(part.get("checks")) } else { json!([]) },
        }],
        "restart_policy": restart_policy(profile, part),
        "priority": profile.priority,
    });
    if profile.host_process {
        input["run_as"] = part.get("run_as").cloned().unwrap_or(Value::Null);
        input["prestart"] = prestart(part.get("prestart"));
        input["stop"] = stop(part.get("stop"));
        input["restart"] = restart(part.get("restart"));
        input["volumes"] = volumes(part.get("volumes"));
        input["ports"] = served_ports(part.get("ports"));
        input["limits"] = limits(part.get("limits"));
        input["process_priority"] = process_priority(part.get("priority"));
        input["environment_files"] = environment_files(part.get("environment_files"));
        input["upgrade"] = upgrade(part.get("upgrade"));
    }
    if profile.image {
        input["ports"] = served_ports(part.get("ports"));
    }
    input
}

/// A part's `limits` as `weft.workloads.Limits` (`story:slot-node-single-rules`): `cpu_millis`,
/// `memory_mib` and `open_files` unchanged. None: none.
fn limits(limits: Option<&Value>) -> Value {
    let Some(limits) = limits.filter(|limits| limits.is_object()) else {
        return Value::Null;
    };
    json!({
        "cpu_millis": limits.get("cpu_millis"),
        "memory_mib": limits.get("memory_mib"),
        "open_files": limits.get("open_files"),
    })
}

/// A part's `priority` as `weft.workloads.ProcessPriority` (`story:slot-node-single-rules`): its
/// `cpu` by the variant name (`background` is `Background`). None: none.
fn process_priority(priority: Option<&Value>) -> Value {
    let Some(priority) = priority.filter(|priority| priority.is_object()) else {
        return Value::Null;
    };
    json!({"cpu": priority.get("cpu").and_then(Value::as_str).map(variant)})
}

/// A part's `environment_files` as `weft.workloads.EnvironmentFile`s, in list order
/// (`story:slot-node-single-rules`): `path` unchanged (`${home}` and `${runtime_dir}` are written
/// at instance creation) and `optional`. None: none.
fn environment_files(files: Option<&Value>) -> Value {
    let Some(Value::Array(files)) = files else {
        return Value::Null;
    };
    files
        .iter()
        .map(|file| json!({"path": file.get("path"), "optional": file.get("optional")}))
        .collect()
}

/// A part's `upgrade` as `weft.workloads.Upgrade` (`story:slot-node-single-rules`): `{reload:
/// {signal, new_pid}}` is `Reload` with that signal; `restart` (a word or a key) is `Restart`.
/// None, or anything else: none, which restarts.
fn upgrade(upgrade: Option<&Value>) -> Value {
    match upgrade {
        Some(Value::Object(members)) if members.contains_key("reload") => {
            let reload = &members["reload"];
            json!({
                "kind": "Reload",
                "signal": reload.get("signal"),
                "new_pid": reload.get("new_pid"),
            })
        }
        Some(Value::Object(members)) if members.contains_key("restart") => {
            json!({"kind": "Restart", "signal": null, "new_pid": null})
        }
        Some(Value::String(word)) if word == "restart" => {
            json!({"kind": "Restart", "signal": null, "new_pid": null})
        }
        _ => Value::Null,
    }
}

/// The defaults of a check that names no value (Kubernetes' probe defaults): first run at once,
/// every 10 s, each run ending after 1 s, 3 failures and 1 success.
const CHECK_PERIOD: i64 = 10;
const CHECK_TIMEOUT: i64 = 1;
const CHECK_FAILURES: i64 = 3;
const CHECK_SUCCESSES: i64 = 1;

/// A part's `checks` (`{ready | alive | startup: {kind, command, port, path, service, ...}}`) as
/// `weft.workloads.Check`s, in the order `startup`, `alive`, `ready` (`story:slot-node-single-rules`):
/// the role by its variant name, the kind (`exec` is `Command`; `http`, `tcp`, `grpc` by their
/// variant names), `command`, `port`, `path` and `service` unchanged, and `initial_delay`,
/// `period` and `timeout` (whole seconds, or a duration `<n>s`, `<n>m`, `<n>h`; each also as
/// `<name>_seconds`), `failure_threshold` and `success_threshold`, each with its default when
/// absent ([`CHECK_PERIOD`] and the others). A check that misses what its kind needs is passed on
/// for `DefineWorkload` to refuse (`invalid-check`).
fn checks(checks: Option<&Value>) -> Value {
    let Some(Value::Object(checks)) = checks else {
        return json!([]);
    };
    ["startup", "alive", "ready"]
        .iter()
        .filter_map(|role| Some((*role, checks.get(*role)?)))
        .map(|(role, check)| {
            let number = |names: &[&str], default: i64| {
                names
                    .iter()
                    .find_map(|name| match check.get(*name)? {
                        Value::Number(number) => number.as_i64(),
                        Value::String(text) => seconds(text),
                        _ => None,
                    })
                    .unwrap_or(default)
            };
            let kind = match check.get("kind").and_then(Value::as_str) {
                Some("exec" | "command") => "Command".to_owned(),
                Some(other) => variant(other),
                None => "Command".to_owned(),
            };
            json!({
                "role": variant(role),
                "kind": kind,
                "port": check.get("port"),
                "path": check.get("path"),
                "command": check.get("command"),
                "service": check.get("service"),
                "initial_delay_seconds": number(&["initial_delay", "initial_delay_seconds"], 0),
                "period_seconds": number(&["period", "period_seconds"], CHECK_PERIOD),
                "timeout_seconds": number(&["timeout", "timeout_seconds"], CHECK_TIMEOUT),
                "failure_threshold": number(&["failure_threshold"], CHECK_FAILURES),
                "success_threshold": number(&["success_threshold"], CHECK_SUCCESSES),
            })
        })
        .collect()
}

/// The command of a part's `Main` process (`story:cloudspec-apply-args`): its `command` words
/// followed by its `args` (cloudspec maps both to `cloud.workloads.Process.command`); `[]` for a
/// part that names neither. A `command` that is not a list is passed unchanged, for
/// `DefineWorkload` to refuse.
fn command(part: &Value) -> Value {
    let mut command = part.get("command").cloned().unwrap_or_else(|| json!([]));
    if let (Value::Array(words), Some(Value::Array(args))) = (&mut command, part.get("args")) {
        words.extend(args.iter().cloned());
    }
    command
}

/// A part's `ports` as `weft.workloads.ServedPort`s, in list order (`story:slot-node-network`):
/// `name`, the TCP `port`, the `unix` or `fifo` path unchanged (`${home}` and `${runtime_dir}` are
/// written at instance creation), `protocol`, and `bind` and `activation` by their variant names
/// (`loopback` is `Loopback`); a bare number, as a service part may write one, is that TCP
/// `port`. No ports: none.
fn served_ports(ports: Option<&Value>) -> Value {
    let Some(Value::Array(ports)) = ports else {
        return Value::Null;
    };
    if ports.is_empty() {
        return Value::Null;
    }
    ports
        .iter()
        .map(|port| match port {
            Value::Number(_) => json!({"port": port}),
            other => other.clone(),
        })
        .map(|port| {
            let word = |field: &str| port.get(field).and_then(Value::as_str).map(variant);
            json!({
                "name": port.get("name"),
                "tcp": port.get("tcp"),
                "port": port.get("port"),
                "unix": port.get("unix"),
                "fifo": port.get("fifo"),
                "bind": word("bind"),
                "protocol": port.get("protocol"),
                "activation": word("activation"),
            })
        })
        .collect()
}

/// A part's `volumes` as `weft.workloads.HostPathMount`s, in list order
/// (`story:slot-node-host-paths`): `host_path` and `mount` unchanged (`${home}` and
/// `${runtime_dir}` are written at instance creation), the `mode` by its variant name (`rw` is
/// `Rw`).
fn volumes(volumes: Option<&Value>) -> Value {
    let Some(Value::Array(volumes)) = volumes else {
        return Value::Null;
    };
    volumes
        .iter()
        .map(|volume| {
            json!({
                "host_path": volume.get("host_path"),
                "mount": volume.get("mount"),
                "mode": volume.get("mode").and_then(Value::as_str).map(variant),
            })
        })
        .collect()
}

/// The part's `environment` as `weft.workloads.Process.environment` takes it: each value as its
/// text, a number or a Boolean as JSON writes it (cloudspec writes `POOLD_SLOTS: 8`).
fn environment(environment: Option<&Value>) -> Value {
    let Some(Value::Object(variables)) = environment else {
        return json!({});
    };
    variables
        .iter()
        .map(|(name, value)| {
            let text = match value {
                Value::String(text) => text.clone(),
                other => other.to_string(),
            };
            (name.clone(), Value::String(text))
        })
        .collect::<serde_json::Map<_, _>>()
        .into()
}

/// The restart policy (`weft.workloads.RestartPolicy`) of a part: the profile's mode, or for a
/// host process the mode of its `restart.policy`, with its `delay` (whole seconds, at least 1) as
/// the initial backoff, so the node's report of a restart after that delay lies within the
/// policy (`weft.node.RestartProcess`, `backoff-out-of-range`).
fn restart_policy(profile: &Profile, part: &Value) -> Value {
    let restart = part.get("restart").filter(|_| profile.host_process);
    let mode = restart
        .and_then(|restart| restart.get("policy"))
        .and_then(Value::as_str)
        .map_or_else(|| profile.restart_mode.to_owned(), variant);
    let initial = restart
        .and_then(|restart| restart.get("delay"))
        .and_then(Value::as_str)
        .and_then(seconds)
        .unwrap_or(1)
        .max(1);
    json!({
        "mode": mode,
        "backoff_initial_seconds": initial,
        "backoff_max_seconds": initial.max(60),
        "backoff_limit": 5,
        "backoff_window_seconds": 600,
    })
}

/// A part's `prestart` as `weft.workloads.PrestartStep`s, in list order: each step's `command`
/// and `privileged` unchanged.
fn prestart(prestart: Option<&Value>) -> Value {
    let Some(Value::Array(steps)) = prestart else {
        return Value::Null;
    };
    steps
        .iter()
        .map(|step| json!({"command": step.get("command"), "privileged": step.get("privileged")}))
        .collect()
}

/// A part's `stop` as `weft.workloads.Stop`: the `grace` unchanged, the `kill` scope by its
/// variant name (`group` is `Group`).
fn stop(stop: Option<&Value>) -> Value {
    let Some(stop) = stop.filter(|stop| stop.is_object()) else {
        return Value::Null;
    };
    json!({
        "grace": stop.get("grace"),
        "kill": stop.get("kill").and_then(Value::as_str).map(variant),
    })
}

/// A part's `restart` as `weft.workloads.ProcessRestart`: the `policy` by its variant name
/// (`always` is `Always`, `on-failure` is `OnFailure`), `delay` and `keep_down_on_exit`
/// unchanged.
fn restart(restart: Option<&Value>) -> Value {
    let Some(restart) = restart.filter(|restart| restart.is_object()) else {
        return Value::Null;
    };
    json!({
        "policy": restart.get("policy").and_then(Value::as_str).map(variant),
        "delay": restart.get("delay"),
        "keep_down_on_exit": restart.get("keep_down_on_exit"),
    })
}

/// The variant name of a cloudspec word: each word of `on-failure`, `on_failure` or `group`
/// capitalized and joined (`OnFailure`, `Group`); a variant name stays as it is.
fn variant(word: &str) -> String {
    word.split(['-', '_'])
        .map(|piece| {
            let mut chars = piece.chars();
            chars.next().map_or_else(String::new, |first| {
                first.to_uppercase().chain(chars).collect()
            })
        })
        .collect()
}

/// The seconds of a duration `<n>s`, `<n>m` or `<n>h` (`n` a whole number), as cloudspec writes
/// `stop.grace` and `restart.delay`.
fn seconds(duration: &str) -> Option<i64> {
    let (number, scale) = if let Some(number) = duration.strip_suffix('s') {
        (number, 1)
    } else if let Some(number) = duration.strip_suffix('m') {
        (number, 60)
    } else {
        (duration.strip_suffix('h')?, 3600)
    };
    number.parse::<i64>().ok()?.checked_mul(scale)
}

/// The text member `field` of the first event `answer` published (empty when absent: the
/// command that reads it then refuses).
fn published(answer: &Response, field: &str) -> String {
    serde_json::from_str::<Value>(&answer.body)
        .ok()
        .and_then(|body| {
            body["published"][0]["payload"][field]
                .as_str()
                .map(str::to_owned)
        })
        .unwrap_or_default()
}
