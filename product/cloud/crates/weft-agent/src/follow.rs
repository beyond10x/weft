//! The node agent's work list (`ess/5-runtime/nodes.yaml`, view `weft.nodes.AssignmentsOfNode`):
//! once its session is open, the agent follows what is assigned to its node.
//!
//! Every [`PASS`] it reads its work list with its own `node_id` and the `Scheduled` and
//! `Starting` instances of its `Active` assignments in `weft.workloads.Instances`. It takes each
//! instance that reads `Scheduled`, and one that reads `Starting` only when this run sent its
//! `RecordArtifactVerified` and took no answer (the command took effect and its answer was lost).
//! Any other instance in `Starting` was started by another run of the agent, one before a restart,
//! and is left as it is: this run starts nothing twice. For each instance it takes:
//!
//! 0. With an adapter of the `images` port ([`Follower::images`], `story:ports-node-images-local`):
//!    [`Images::prepare`] of the instance's `artifact_digest` and its workload's package kind
//!    (`weft.workloads.NodeInstanceRuns`). A refusal `DigestMismatch` or `KindNotServed` is sent
//!    as `weft.workloads.RecordArtifactRejected` with the refusal's name as its `reason`
//!    (`Scheduled` -> `Failed`), no `RecordArtifactVerified` follows, and the instance is not
//!    taken again once it was answered. `NotFound` and `Unavailable` leave it `Scheduled`: the
//!    next pass prepares it again. Without an adapter nothing is prepared.
//!    For an instance of package kind `Image` the prepare is wrapped with the node's image records
//!    (`weft.node.NodeImage`, `story:node-image-records`, [`Follower::prepare`]): a `Preparing`
//!    row of the digest in `weft.node.ImagesOfNode` is reused, else `PrepareImage` makes one;
//!    `RecordImagePresent` follows a prepared root, `RecordImageFailed` a `DigestMismatch` or
//!    `KindNotServed` (beside `RecordArtifactRejected`), and `NotFound` or `Unavailable` leave the
//!    row `Preparing` for the next pass. A `PrepareImage` answered `already-present` calls no
//!    `prepare`: the root is [`Images::observe`] of the digest. The root goes on the instance's
//!    specs as `WorkloadSpec::root`. A refused image record is logged, and the image is prepared
//!    either way.
//! 1. `weft.workloads.RecordArtifactVerified` as the NodeAgent, with the instance's own
//!    `artifact_digest`: `Scheduled` -> `Starting` under its guards. It checks no signature: the
//!    snippet is the command of the instance's process.
//!    Its answer is `starting`, whose `InstanceHealthStarting` the hand-run binding
//!    `edge-backend-restarting` delivers (`RecordBackendNotReady`, `not-ready` dropped on a first
//!    start). An answer `501` with `committed: true` is taken as `starting` too: it took effect,
//!    and a generated binding of an event it published reached a command no behaviour implements;
//!    only `starting` publishes.
//! 2. `{"started": <instance_id>, "pass": <n>}` in the report file.
//! 3. Each process through the `exec` port ([`Exec::run`]), on a thread of its own: `run` blocks
//!    until the exec ends, and the passes over the work list go on meanwhile. The limits of a
//!    process come from its instance ([`limits`]). A process of a `Service` replica goes through
//!    the `workloads` port instead when the follower has an adapter of the instance's
//!    `minimum_isolation` ([`Follower::workloads_at`], `story:workload-environment-and-args`,
//!    `story:node-workloads-by-isolation`): [`Workloads::start`] under the key of its
//!    assignment and process name, with the process's command and environment as its instance
//!    names them, then [`Workloads::observe`] once a pass until it reads `running` (or `exited`:
//!    it ran). A refused start, or a start that ends `failed`, `stopped` or `unknown`, is one
//!    report line with its code ([`workload_refusal_code`]) and is not started again.
//! 4. `weft.workloads.RecordInstanceRunning` as the NodeAgent, once every process of the instance
//!    is `running`, or has `exited` before the agent saw it `running` (it ran); a process of a
//!    process workload once `weft.node.StartProcess` of it was sent (`follow::supervise`).
//! 5. The exit code and output of each process that `exited`, one line of the report file.
//! 6. `weft.workloads.RecordInstanceExited` with exit code 0 as the NodeAgent
//!    (`story:cloudspec-submission-job-exit`), once every process of an instance whose restart
//!    mode is `Never` has exited 0 and its `RecordInstanceRunning` was answered. An instance of
//!    another restart mode is not reported (its owner restarts an exit: the skeleton `Service`),
//!    nor one with a process that ended otherwise (a non-zero exit, a signal, a refusal; recording
//!    a failure is `RecordInstanceFailed`, outside this story), nor one with no process (it has no
//!    exit code to report).
//!
//! A start the place refused before the process ran with `retriable: true` (the place says it
//! started nothing) is started again [`RETRY_AFTER`] passes later, while the instance reads
//! `Starting`, at most [`ATTEMPTS`] times in all. Any other refusal is not started again: a start
//! refused `Unavailable` may have started the process (the exec port's contract: "a start that is
//! not answered is refused `Unavailable`, never started again"), and the others will not change.
//! A refusal it does not start again (not retriable, or the last attempt) is one report line
//! `{"instance_id": <id>, "refusal": <code>}` ([`refusal_code`]).
//!
//! The time between passes and the passes before a refused start is made again are
//! [`Follower::pacing`], [`PASS`] and [`RETRY_AFTER`] unless a caller sets them.
//!
//! With several processes, a process refused for good closes the instance's start: the others run
//! to their ends and their exits are reported, but `RecordInstanceRunning` is never sent, since
//! one process of the instance never ran (recording the failure is `RecordInstanceFailed`, outside
//! this epic), and nothing is left waiting for the refused process. While a refused process waits
//! for its next attempt, `RecordInstanceRunning` waits with it; at most [`ATTEMPTS`] attempts
//! later the process ran or was refused for good.
//!
//! After each pass it writes `{"pass": <n>}`, `n` counting from 1. An instance the agent took
//! once in this run is not taken again, whatever `RecordArtifactVerified` answered. A work list
//! that is not answered is read again in the next pass; a `RecordArtifactVerified` that is not
//! answered is sent again while the instance reads `Scheduled`; a `RecordInstanceRunning` that is
//! not answered is sent again in each pass while the instance reads `Starting`; a `RecordInstanceExited`
//! that is not answered is sent again at the start of each pass, before the work list is read
//! (the instance reads `Running` and is no longer on it). A `5xx` answer without
//! `committed: true` counts as no answer.
//!
//! An instance of an `Active` assignment that reads `Exited` or `Failed`, an end the agent
//! records, is reported in each pass with `weft.nodes.InstanceObserved`, observed `Stopped`: its
//! assignment ends and its placement is released, so the node's capacity comes back
//! (`follow::stopped`, `story:failed-instance-releases-placement`).
//!
//! An instance whose workload has package kind `Process` (`weft.workloads.NodeInstanceRuns`,
//! read in a pass that takes an instance) is verified the same way and then runs through the
//! `workloads` port as a `Service` replica does, never through the exec port (without an adapter
//! of its level its start is refused `not-served`). Its specs add the workload's host user,
//! stop, host directories (checked before the start, `story:slot-node-host-paths`) and the `Main`
//! process's prestart steps; once a process ran, the agent holds it, restarts
//! it by the workload's `restart` and stops it when its assignment is no longer held
//! (`follow::supervise`, `story:slot-node-process`).
//!
//! `story:slot-node-single-rules` adds to such a start: the workload's limits and CPU priority on
//! the spec; its environment files read before the start, under its own environment
//! (`crate::env_files`; a file that fails ends the start); a new version of a running process
//! whose `upgrade` is `Reload` signals it instead of starting one (`follow::reload`); and the
//! process's `ready` checks of kind `Command` run through the `exec` port once it runs
//! (`follow::checks`).
//!
//! `story:node-workloads-by-isolation`: the follower holds one adapter of the `workloads` port
//! per isolation level ([`Follower::workloads_at`]; [`Follower::workloads`] is the one of
//! `None`, the host-process adapter), and each instance goes to the adapter of its
//! `minimum_isolation`, never to another. An instance whose workload has package kind `Image`
//! runs through that adapter as a `Service` replica does, its spec naming the image by the
//! instance's `artifact_digest` (`WorkloadSpec::image`); without an adapter of its level it is
//! one report line `{"instance_id": <id>, "refusal": "not-served", "field": "isolation"}` and is
//! never run through another adapter or the `exec` port (cloudspec's isolation rule: default
//! deny, no silent fallback). A `Service` replica of another package kind without an adapter of
//! its level runs through the `exec` port, as a snippet does.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::Scope;
use std::time::Duration;

use serde_json::{json, Value};
use weft_client::{Answer, Client};
use weft_platform::node::{
    Exec, ExecError, ExecState, ImageRefusal, Images, IsolationLevel, Limits, Observation, Process,
    RootRef, WorkloadError, WorkloadKey, WorkloadSpec, WorkloadState, Workloads,
};
use weft_platform::Refusal;

use crate::agent::NODE_AGENT;
use crate::records::{ImagePrepare, NodeRecords, UNKEPT};
use crate::report::Report;

mod checks;
mod reload;
mod resume;
mod stopped;
mod supervise;

use supervise::Supervised;

/// The time between two passes over the work list, by default.
pub const PASS: Duration = Duration::from_millis(500);

/// How many times one process is started, the first time included.
const ATTEMPTS: u32 = 5;

/// The passes from a refused start to the next start of the same process, by default: two
/// seconds at [`PASS`], so a place out of sandboxes is not asked again at every pass.
pub const RETRY_AFTER: u64 = 4;

/// The work list view.
const WORK_LIST: &str = "weft.nodes.AssignmentsOfNode";

/// The instances view.
const INSTANCES: &str = "weft.workloads.Instances";

/// What the node runs with how: the host user, prestart, stop and restart of a process workload.
const RUNS: &str = "weft.workloads.NodeInstanceRuns";

/// The command that records an instance `Running`.
const RUNNING: &str = "weft.workloads.RecordInstanceRunning";

/// The command that records an instance `Exited`.
const EXITED: &str = "weft.workloads.RecordInstanceExited";

/// The command that records an artifact the `images` port refused for good: `Scheduled` ->
/// `Failed`.
const REJECTED: &str = "weft.workloads.RecordArtifactRejected";

/// What the agent follows its work list with.
pub struct Follower<'a> {
    client: &'a Client,
    node_id: &'a str,
    exec: &'a (dyn Exec + Sync),
    /// The adapters of the `workloads` port, one per isolation level the node serves
    /// (`story:node-workloads-by-isolation`): an instance starts through the one of its
    /// `minimum_isolation` ([`Follower::adapter`]), never through another.
    workloads: Vec<(IsolationLevel, &'a (dyn Workloads + Sync))>,
    report: &'a Mutex<Report>,
    /// The instances whose processes all ran and whose `RecordInstanceRunning` was not answered.
    unrecorded: Mutex<HashMap<String, Arc<Start>>>,
    /// The instances whose `RecordInstanceExited` is due and was not answered.
    unexited: Mutex<HashSet<String>>,
    /// The refused starts to make again.
    retries: Mutex<Vec<Retry>>,
    /// The time between two passes.
    pass: Duration,
    /// The passes from a refused start to the next start of the same process.
    retry_after: u64,
    /// The node's own records (`weft.node`) of the processes of process workloads.
    records: &'a (dyn NodeRecords + Sync),
    /// The processes of process workloads that ran and that this run still holds.
    supervised: Mutex<Vec<Supervised>>,
    /// The session this run opened (`hello`), which `weft.nodes.InstanceObserved` names.
    session_id: Option<String>,
    /// The assignments whose ended instance this run reported observed `Stopped`, answered.
    observed: Mutex<HashSet<String>>,
    /// The adapter of the `images` port (`story:ports-node-images-local`): each instance it takes
    /// is prepared through it before `RecordArtifactVerified`. Without one, nothing is prepared.
    images: Option<&'a (dyn Images + Sync)>,
}

/// What one read of the work list gives ([`Follower::work`]).
struct Work {
    /// The `Scheduled` and `Starting` instances of the `Active` assignments.
    instances: Vec<Value>,
    /// The `Active` assignments, as rows of the work list.
    assignments: Vec<Value>,
    /// The `Exited` and `Failed` instances of the `Active` assignments (`follow::stopped`).
    ended: Vec<Value>,
}

/// The instances of this run that [`Follower::pass`] reads and writes.
#[derive(Default)]
struct Taken {
    /// Taken once in this run: not taken again.
    done: HashSet<String>,
    /// `RecordArtifactVerified` sent and not answered: `Starting` means it took effect.
    verifying: HashSet<String>,
    /// The root the `images` port answered for an instance not started yet.
    roots: HashMap<String, RootRef>,
}

/// What `RecordArtifactVerified` answered.
enum Verified {
    /// The instance is `Starting`.
    Starting,
    /// A refusal: the instance did not move.
    Refused,
    /// No answer: the command may or may not have taken effect.
    Unanswered(String),
}

/// What [`Follower::prepare`] did with an instance's artifact.
enum Prepared {
    /// The `images` port prepared its root, here (or the follower holds no such port, none):
    /// verify it.
    Ready(Option<RootRef>),
    /// The port refused it for good and `RecordArtifactRejected` was answered: not taken again.
    Rejected,
    /// Not prepared yet (`NotFound`, `Unavailable`, or a rejection not answered): the next pass
    /// prepares it again while it reads `Scheduled`.
    Later,
}

/// The node's image record (`weft.node.NodeImage`) a prepare of an instance's digest is made
/// under ([`Follower::image_row`]).
enum ImageRow {
    /// A `Preparing` row, reused or made by `PrepareImage`: it records what the port answers.
    Held(String),
    /// `PrepareImage` answered `already-present`: the root is observed, not prepared.
    Present,
    /// No record: the instance is not of package kind `Image`, or the records refused.
    Unrecorded,
}

/// The start of one instance: its processes that have not run yet, and what its exit waits for.
struct Start {
    instance_id: String,
    left: AtomicUsize,
    /// Its restart mode is `Never`: an exit 0 of every process is recorded.
    never: bool,
    /// How many processes it has.
    processes: usize,
    end: Mutex<End>,
}

/// What [`Follower::record_exit_when_due`] waits for.
#[derive(Default)]
struct End {
    /// `RecordInstanceRunning` was answered.
    running: bool,
    /// The processes that exited 0.
    exited: usize,
    /// A process ended otherwise: another exit code, a signal, a refusal for good.
    failed: bool,
    /// `RecordInstanceExited` was sent once.
    sent: bool,
}

/// A refused start of `process` to make again in pass `due`, as attempt `attempt`.
struct Retry {
    start: Arc<Start>,
    process: Process,
    attempt: u32,
    due: u64,
}

impl<'a> Follower<'a> {
    /// A follower of `node_id`'s work list on the control host of `client`, starting processes
    /// through `exec` and writing to `report`.
    pub fn new(
        client: &'a Client,
        node_id: &'a str,
        exec: &'a (dyn Exec + Sync),
        report: &'a Mutex<Report>,
    ) -> Self {
        Self {
            client,
            node_id,
            exec,
            workloads: Vec::new(),
            report,
            unrecorded: Mutex::new(HashMap::new()),
            unexited: Mutex::new(HashSet::new()),
            retries: Mutex::new(Vec::new()),
            pass: PASS,
            retry_after: RETRY_AFTER,
            records: &UNKEPT,
            supervised: Mutex::new(Vec::new()),
            session_id: None,
            observed: Mutex::new(HashSet::new()),
            images: None,
        }
    }

    /// The same follower with `images` as its adapter of the `images` port: each instance it
    /// takes in `Scheduled` is prepared through it, with its digest and its workload's package
    /// kind, before `RecordArtifactVerified` ([`Follower::prepare`]).
    #[must_use]
    pub fn images(mut self, images: &'a (dyn Images + Sync)) -> Self {
        self.images = Some(images);
        self
    }

    /// The same follower with `records` as the node's own records (`weft.node`). Without them,
    /// each `StartProcess`, `RestartProcess` and `StopProcess` is refused, logged and reported,
    /// and the process runs either way.
    #[must_use]
    pub fn records(mut self, records: &'a (dyn NodeRecords + Sync)) -> Self {
        self.records = records;
        self
    }

    /// The same follower with `pass` between two passes and `retry_after` passes from a refused
    /// start to the next start of the same process (defaults [`PASS`] and [`RETRY_AFTER`]).
    #[must_use]
    pub fn pacing(mut self, pass: Duration, retry_after: u64) -> Self {
        self.pass = pass;
        self.retry_after = retry_after;
        self
    }

    /// The same follower on the session `session_id` its run opened: each instance of its
    /// `Active` assignments that reads `Exited` or `Failed` is reported observed `Stopped`, which
    /// ends the assignment and releases its placement (`follow::stopped`). Without a session,
    /// nothing is reported.
    #[must_use]
    pub fn session(mut self, session_id: &str) -> Self {
        self.session_id = Some(session_id.to_owned());
        self
    }

    /// The same follower with `workloads` as its adapter of the `workloads` port for isolation
    /// `None`, the host-process one ([`Follower::workloads_at`] with `None`).
    #[must_use]
    pub fn workloads(self, workloads: &'a (dyn Workloads + Sync)) -> Self {
        self.workloads_at(IsolationLevel::None, workloads)
    }

    /// The same follower with `workloads` as its adapter of the `workloads` port for isolation
    /// `level`, in place of one it held for that level (`story:node-workloads-by-isolation`). An
    /// instance of that `minimum_isolation` starts through it when it is a `Service` replica, a
    /// process workload or an image workload ([`Follower::start`]); an instance of a level with
    /// no adapter is never started through another.
    #[must_use]
    pub fn workloads_at(
        mut self,
        level: IsolationLevel,
        workloads: &'a (dyn Workloads + Sync),
    ) -> Self {
        self.workloads.retain(|(held, _)| *held != level);
        self.workloads.push((level, workloads));
        self
    }

    /// The adapter of the `workloads` port for isolation `level`, when the follower holds one;
    /// none for a level not named (default deny).
    pub(crate) fn adapter(
        &self,
        level: Option<IsolationLevel>,
    ) -> Option<&'a (dyn Workloads + Sync)> {
        let level = level?;
        self.workloads
            .iter()
            .find(|(held, _)| *held == level)
            .map(|(_, workloads)| *workloads)
    }

    /// Follows the work list until the report file cannot be written. The starts run on threads
    /// of this call's scope.
    ///
    /// # Errors
    ///
    /// The report file cannot be written.
    pub fn follow(&self) -> Result<(), String> {
        std::thread::scope(|scope| {
            let mut taken = Taken::default();
            let mut pass = 0;
            loop {
                pass += 1;
                self.pass(scope, pass, &mut taken)?;
                self.write(|report| report.pass(pass))?;
                std::thread::sleep(self.pass);
            }
        })
    }

    /// One pass over the work list: the `RecordInstanceExited` not answered are sent again, then
    /// the work list is read, its ended instances are reported observed `Stopped`
    /// (`follow::stopped`), the `RecordInstanceRunning` not answered are sent again, the refused
    /// starts that are due are made again, and every instance it takes is started; each start on
    /// a thread of `scope`.
    fn pass<'scope>(
        &'scope self,
        scope: &'scope Scope<'scope, '_>,
        pass: u64,
        taken: &mut Taken,
    ) -> Result<(), String> {
        self.record_unexited();
        let Work {
            instances,
            assignments,
            ended,
        } = match self.work() {
            Ok(work) => work,
            Err(error) => {
                eprintln!("weft-agent: pass {pass}: the work list: {error}");
                return Ok(());
            }
        };
        self.observe_stopped(&ended)?;
        self.record_unrecorded(&instances);
        self.retry_due(scope, pass, &instances);
        // How the workload of each instance on the node runs, read once in a pass that takes an
        // instance.
        let mut runs: Option<HashMap<String, Value>> = None;
        for instance in &instances {
            let Some(instance_id) = instance["instance_id"].as_str().map(str::to_owned) else {
                continue;
            };
            if taken.done.contains(&instance_id) {
                continue;
            }
            let takeable = match instance["state"].as_str() {
                Some("Scheduled") => true,
                Some("Starting") => taken.verifying.contains(&instance_id),
                _ => false,
            };
            if !takeable {
                continue;
            }
            if runs.is_none() {
                match self.runs() {
                    Ok(read) => runs = Some(read),
                    Err(error) => {
                        eprintln!("weft-agent: pass {pass}: {error}");
                        break;
                    }
                }
            }
            let run = runs
                .as_ref()
                .and_then(|runs| runs.get(&instance_id))
                .cloned()
                .unwrap_or(Value::Null);
            match instance["state"].as_str() {
                Some("Scheduled") => {
                    match self.prepare(instance, &run)? {
                        Prepared::Ready(root) => {
                            if let Some(root) = root {
                                taken.roots.insert(instance_id.clone(), root);
                            }
                        }
                        Prepared::Rejected => {
                            taken.done.insert(instance_id);
                            continue;
                        }
                        Prepared::Later => continue,
                    }
                    taken.verifying.insert(instance_id.clone());
                    match self.verify(instance) {
                        Verified::Starting => {}
                        Verified::Refused => {
                            taken.verifying.remove(&instance_id);
                            taken.roots.remove(&instance_id);
                            taken.done.insert(instance_id);
                            continue;
                        }
                        Verified::Unanswered(error) => {
                            eprintln!("weft-agent: RecordArtifactVerified {instance_id}: {error}");
                            continue;
                        }
                    }
                }
                // This run's `RecordArtifactVerified` took effect; its answer was lost.
                Some("Starting") if taken.verifying.contains(&instance_id) => {}
                // Started by another run of the agent: left as it is.
                _ => continue,
            }
            taken.verifying.remove(&instance_id);
            taken.done.insert(instance_id.clone());
            let root = taken.roots.remove(&instance_id);
            self.start(scope, pass, instance, &run, root, instance_id)?;
        }
        self.tend(scope, &assignments)
    }

    /// Starts the processes of `instance`, whose workload runs as `run` (its row of
    /// `weft.workloads.NodeInstanceRuns`, `null` when absent) from `root` (what the `images` port
    /// prepared, when it did), each on a thread of `scope`.
    fn start<'scope>(
        &'scope self,
        scope: &'scope Scope<'scope, '_>,
        pass: u64,
        instance: &Value,
        run: &Value,
        root: Option<RootRef>,
        instance_id: String,
    ) -> Result<(), String> {
        let process_workload = supervise::is_process(run);
        let image_workload = is_image(run);
        if process_workload || image_workload || !instance["service_id"].is_null() {
            if let Some(workloads) = self.adapter(level_of(instance)) {
                return self.start_workloads(scope, pass, instance, run, root, workloads);
            }
        }
        if image_workload {
            // story:node-workloads-by-isolation: an image runs only through the adapter of its
            // level, never through another one nor as an exec (default deny, no fallback).
            self.write(|report| report.started(&instance_id, pass))?;
            eprintln!(
                "weft-agent: {instance_id} is an image workload at isolation {} and no workloads adapter of that level runs it",
                instance["minimum_isolation"]
            );
            return self.write(|report| report.refused_on(&instance_id, "not-served", "isolation"));
        }
        if process_workload {
            // A process workload runs on the host as itself, never as an exec in a sandbox.
            self.write(|report| report.started(&instance_id, pass))?;
            eprintln!(
                "weft-agent: {instance_id} is a process workload and no workloads port runs it"
            );
            return self.write(|report| report.refused(&instance_id, "not-served"));
        }
        let processes = processes(instance);
        self.write(|report| report.started(&instance_id, pass))?;
        // An instance without a process has nothing to wait for: it runs as it starts.
        let start = Arc::new(Start {
            instance_id,
            left: AtomicUsize::new(processes.len().max(1)),
            never: instance["restart_policy"]["mode"] == "Never",
            processes: processes.len(),
            end: Mutex::new(End::default()),
        });
        if processes.is_empty() {
            self.ran(&start);
        }
        for process in processes {
            let start = Arc::clone(&start);
            scope.spawn(move || self.run(start, process, 1, pass));
        }
        Ok(())
    }

    /// Starts the processes of `instance` (a `Service` replica, or a process workload as `run`
    /// describes it, from `root` when the `images` port prepared one) through `workloads`, each
    /// supervised to `running` on a thread of `scope`. A process of a process workload that ran
    /// is then held ([`Follower::tend`]).
    fn start_workloads<'scope>(
        &'scope self,
        scope: &'scope Scope<'scope, '_>,
        pass: u64,
        instance: &Value,
        run: &Value,
        root: Option<RootRef>,
        workloads: &'scope (dyn Workloads + Sync),
    ) -> Result<(), String> {
        let instance_id = instance["instance_id"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        let specs = workload_specs(instance, run, root.as_ref());
        self.write(|report| report.started(&instance_id, pass))?;
        let start = Arc::new(Start {
            instance_id,
            left: AtomicUsize::new(specs.len().max(1)),
            never: instance["restart_policy"]["mode"] == "Never",
            processes: specs.len(),
            end: Mutex::new(End::default()),
        });
        if specs.is_empty() {
            self.ran(&start);
        }
        let files = crate::env_files::of_run(run);
        for (key, spec) in specs {
            // story:slot-node-single-rules: a new version of a running process may reload it.
            if self.reloaded(workloads, spec.isolation, &start, run, &key) {
                continue;
            }
            let start = Arc::clone(&start);
            let held = Supervised::new(&start, instance, run, key.clone());
            let files = files.clone();
            scope.spawn(move || self.supervise(workloads, &start, &key, &spec, &files, held));
        }
        Ok(())
    }

    /// Checks the host directories of `spec` first (`story:slot-node-host-paths`,
    /// [`WorkloadSpec::prepare_volumes`]: a missing `rw` one is made); one that fails is a report
    /// line with its path, nothing starts and the process ended otherwise than with exit 0.
    /// Starts `spec` under `key` through `workloads` and observes it once a pass until it ran
    /// (`running`, or `exited` before the agent saw it `running`); a refusal, or an end in
    /// `failed`, `stopped` or `unknown`, is one report line (a failed start also one line with
    /// its failure), the instance is not recorded `Running`, and the process ended otherwise
    /// than with exit 0 ([`Follower::ended`]). A process that ran is `held` from then on
    /// ([`Follower::tend`]): its exits are seen there.
    fn supervise(
        &self,
        workloads: &(dyn Workloads + Sync),
        start: &Arc<Start>,
        key: &WorkloadKey,
        spec: &WorkloadSpec,
        files: &[crate::env_files::EnvironmentFile],
        held: Supervised,
    ) {
        let instance_id = &start.instance_id;
        if let Err(error) = spec.prepare_volumes() {
            eprintln!("weft-agent: the workload {key} of {instance_id} did not start: {error}");
            if let Err(error) =
                self.write(|report| report.host_path_refused(instance_id, &key.process, &error))
            {
                eprintln!("weft-agent: {instance_id}: {error}");
            }
            self.ended(start, false);
            return;
        }
        // story:slot-node-single-rules: the environment files, read now, under the workload's own
        // environment; a file that fails ends the start as a failed prestart step does.
        let spec = match crate::env_files::read(files) {
            Ok(variables) => WorkloadSpec {
                env: crate::env_files::merged(variables, &spec.env),
                ..spec.clone()
            },
            Err(error) => {
                eprintln!("weft-agent: the workload {key} of {instance_id} did not start: {error}");
                for line in [
                    self.write(|report| {
                        report.environment_file_failed(instance_id, &key.process, &error)
                    }),
                    self.write(|report| report.refused(instance_id, "workload-failed")),
                ] {
                    if let Err(error) = line {
                        eprintln!("weft-agent: {instance_id}: {error}");
                    }
                }
                self.ended(start, false);
                return;
            }
        };
        let spec = &spec;
        let mut answer = workloads.start(key, spec);
        loop {
            let code = match answer {
                Ok(
                    observation @ Observation {
                        state: WorkloadState::Running | WorkloadState::Exited,
                        ..
                    },
                ) => {
                    // Held first, so `StartProcess` is answered before the instance can read
                    // `Running`: an assignment released once it reads `Running` finds the
                    // process recorded (`story:released-assignment-start-race`).
                    if let Err(error) = self.hold(held, &observation) {
                        eprintln!("weft-agent: {instance_id}: {error}");
                    }
                    self.ran(start);
                    return;
                }
                Ok(Observation {
                    state: WorkloadState::Starting | WorkloadState::Restarting,
                    ..
                }) => {
                    std::thread::sleep(self.pass);
                    answer = workloads.observe(key);
                    continue;
                }
                Ok(Observation { state, failure, .. }) => {
                    if let Some(failure) = &failure {
                        if let Err(error) = self.write(|report| {
                            report.process_failed(instance_id, &key.process, failure)
                        }) {
                            eprintln!("weft-agent: {instance_id}: {error}");
                        }
                    }
                    format!("workload-{state:?}").to_lowercase()
                }
                Err(error) => workload_refusal_code(&error),
            };
            eprintln!("weft-agent: the workload {key} of {instance_id} did not run: {code}");
            if let Err(error) = self.write(|report| report.refused(instance_id, &code)) {
                eprintln!("weft-agent: {instance_id}: {error}");
            }
            self.ended(start, false);
            return;
        }
    }

    /// The `Scheduled` and `Starting` instances of the `Active` assignments of this node's work
    /// list and its ended ones (`Exited`, `Failed`), as rows of `weft.workloads.Instances`, each
    /// with the `assignment_id` of its assignment, and those assignments, as rows of the work
    /// list.
    fn work(&self) -> Result<Work, String> {
        let assigned = rows(
            self.client
                .view(WORK_LIST, &[("node_id", self.node_id)])
                .map_err(|error| format!("{WORK_LIST}: {error}"))?,
            WORK_LIST,
        )?;
        let assignments: Vec<Value> = assigned
            .into_iter()
            .filter(|row| row["state"] == "Active" && row["node_id"] == self.node_id)
            .collect();
        // Each instance with the assignment that holds it: the key of its workloads.
        let active: HashMap<Value, Value> = assignments
            .iter()
            .map(|row| (row["instance_id"].clone(), row["assignment_id"].clone()))
            .collect();
        if active.is_empty() {
            return Ok(Work {
                instances: Vec::new(),
                assignments,
                ended: Vec::new(),
            });
        }
        let instances = rows(
            self.client
                .view(INSTANCES, &[])
                .map_err(|error| format!("{INSTANCES}: {error}"))?,
            INSTANCES,
        )?;
        let (ended, instances): (Vec<Value>, Vec<Value>) = instances
            .into_iter()
            .filter(|row| {
                let state = row["state"].as_str().unwrap_or_default();
                matches!(state, "Scheduled" | "Starting") || stopped::ENDED.contains(&state)
            })
            .filter_map(|mut row| {
                let assignment_id = active.get(&row["instance_id"])?.clone();
                row["assignment_id"] = assignment_id;
                Some(row)
            })
            .partition(|row| stopped::ENDED.contains(&row["state"].as_str().unwrap_or_default()));
        Ok(Work {
            instances,
            assignments,
            ended,
        })
    }

    /// How the workload of each instance on this node runs, by instance: the rows of
    /// `weft.workloads.NodeInstanceRuns`.
    fn runs(&self) -> Result<HashMap<String, Value>, String> {
        let runs = rows(
            self.client
                .view(RUNS, &[("node_id", self.node_id)])
                .map_err(|error| format!("{RUNS}: {error}"))?,
            RUNS,
        )?;
        Ok(runs
            .into_iter()
            .filter_map(|row| Some((row["instance_id"].as_str()?.to_owned(), row)))
            .collect())
    }

    /// Prepares the artifact of `instance`, whose workload runs as `run`, through the `images`
    /// port before its `RecordArtifactVerified` (`story:ports-node-images-local`): its
    /// `artifact_digest` and the package kind of `run` (none: an empty name, which no adapter
    /// serves). A refusal for good (`DigestMismatch`, `KindNotServed`) is sent as
    /// `RecordArtifactRejected` with the refusal's name as its reason, and written as one report
    /// line `{"instance_id": <id>, "refusal": "digest-mismatch" | "kind-not-served"}` once
    /// answered. Without an `images` port the instance is ready as it is.
    ///
    /// An instance of package kind `Image` is prepared under the node's record of its image
    /// ([`Follower::image_row`], `story:node-image-records`): the root prepared is recorded
    /// `RecordImagePresent` before the instance is verified, a refusal for good
    /// `RecordImageFailed` with the refusal's name before `RecordArtifactRejected`; `NotFound`
    /// and `Unavailable` leave the row `Preparing`. A digest the node holds present is not
    /// prepared again: its root is [`Images::observe`] of it, or a prepare when the port observes
    /// none.
    ///
    /// # Errors
    ///
    /// The report file cannot be written.
    fn prepare(&self, instance: &Value, run: &Value) -> Result<Prepared, String> {
        let Some(images) = self.images else {
            return Ok(Prepared::Ready(None));
        };
        let instance_id = instance["instance_id"].as_str().unwrap_or_default();
        let digest = instance["artifact_digest"].as_str().unwrap_or_default();
        let kind = run["package_kind"].as_str().unwrap_or_default();
        let row = if is_image(run) {
            self.image_row(instance_id, digest)
        } else {
            ImageRow::Unrecorded
        };
        let observed = match row {
            ImageRow::Present => match images.observe(digest) {
                Ok(Some(root)) => Some(root),
                Ok(None) => None,
                Err(refusal) => {
                    eprintln!("weft-agent: the image {digest} of {instance_id} is not observed: {refusal}");
                    None
                }
            },
            _ => None,
        };
        let answer = match observed {
            Some(root) => Ok(root),
            None => images.prepare(digest, kind),
        };
        let refusal = match answer {
            Ok(root) => {
                if let ImageRow::Held(node_image_id) = &row {
                    image_record(instance_id, "RecordImagePresent", || {
                        self.records
                            .record_image_present(node_image_id, self.node_id)
                    });
                }
                return Ok(Prepared::Ready(Some(root)));
            }
            Err(refusal) => refusal,
        };
        if !refusal.rejects() {
            eprintln!(
                "weft-agent: the artifact {digest} of {instance_id} is not prepared, prepared again in the next pass: {refusal}"
            );
            return Ok(Prepared::Later);
        }
        eprintln!("weft-agent: the artifact {digest} of {instance_id} is rejected: {refusal}");
        if let ImageRow::Held(node_image_id) = &row {
            image_record(instance_id, "RecordImageFailed", || {
                self.records
                    .record_image_failed(node_image_id, self.node_id, refusal.name())
            });
        }
        if !self.reject(instance_id, refusal.name()) {
            return Ok(Prepared::Later);
        }
        let code = match refusal {
            ImageRefusal::DigestMismatch { .. } => "digest-mismatch",
            _ => "kind-not-served",
        };
        self.write(|report| report.refused(instance_id, code))?;
        Ok(Prepared::Rejected)
    }

    /// The node's record of the image `digest` of `instance_id` before it is prepared
    /// (`story:node-image-records`): the `Preparing` row of the digest in
    /// `weft.node.ImagesOfNode`, reused so a prepare again adds no row; else the row
    /// `weft.node.PrepareImage` makes, or [`ImageRow::Present`] when it answers `already-present`.
    /// Records that refuse leave the prepare without a record ([`ImageRow::Unrecorded`]).
    fn image_row(&self, instance_id: &str, digest: &str) -> ImageRow {
        match self.records.preparing_image(self.node_id, digest) {
            Ok(Some(node_image_id)) => return ImageRow::Held(node_image_id),
            Ok(None) => {}
            Err(refusal) => {
                eprintln!("weft-agent: ImagesOfNode {digest} of {instance_id}: {refusal}");
            }
        }
        match self.records.prepare_image(self.node_id, digest) {
            Ok(ImagePrepare::Preparing(node_image_id)) => ImageRow::Held(node_image_id),
            Ok(ImagePrepare::AlreadyPresent) => ImageRow::Present,
            Err(refusal) => {
                eprintln!("weft-agent: PrepareImage {digest} of {instance_id}: {refusal}");
                ImageRow::Unrecorded
            }
        }
    }

    /// `RecordArtifactRejected` of `instance_id` with `reason`: whether the control host answered
    /// it. A refusal is an answer (the instance does not read `Scheduled` any more, or is not
    /// this node's: it is not sent again).
    fn reject(&self, instance_id: &str, reason: &str) -> bool {
        match self.command(
            REJECTED,
            json!({"instance_id": instance_id, "node_id": self.node_id, "reason": reason}),
        ) {
            Ok(answer) if answer.body["outcome"] == "rejected" || committed(&answer) => true,
            Ok(answer) => {
                eprintln!(
                    "weft-agent: {REJECTED} {instance_id} answered {}: {}",
                    answer.status, answer.body
                );
                answer.status < 500
            }
            Err(error) => {
                eprintln!("weft-agent: {REJECTED} {instance_id}: {error}");
                false
            }
        }
    }

    /// `RecordArtifactVerified` of `instance`.
    fn verify(&self, instance: &Value) -> Verified {
        let answer = match self.command(
            "weft.workloads.RecordArtifactVerified",
            json!({
                "instance_id": instance["instance_id"],
                "node_id": self.node_id,
                "artifact_digest": instance["artifact_digest"],
            }),
        ) {
            Ok(answer) => answer,
            Err(error) => return Verified::Unanswered(error),
        };
        if answer.body["outcome"] == "starting" || committed(&answer) {
            return Verified::Starting;
        }
        if answer.status >= 500 {
            return Verified::Unanswered(format!("answered {}: {}", answer.status, answer.body));
        }
        eprintln!(
            "weft-agent: RecordArtifactVerified {} answered {}: {}",
            instance["instance_id"], answer.status, answer.body
        );
        Verified::Refused
    }

    /// Sends `RecordInstanceRunning` again for each instance whose last one was not answered and
    /// that reads `Starting`; an instance that reads otherwise, or is gone from the work list, is
    /// no longer followed.
    fn record_unrecorded(&self, instances: &[Value]) {
        let unrecorded: Vec<Arc<Start>> = {
            let mut unrecorded = lock(&self.unrecorded);
            unrecorded.retain(|instance_id, _| reads_starting(instances, instance_id));
            unrecorded.values().cloned().collect()
        };
        for start in unrecorded {
            if self.record_running(&start.instance_id) {
                lock(&self.unrecorded).remove(&start.instance_id);
                self.running_answered(&start);
            }
        }
    }

    /// Sends `RecordInstanceExited` again for each instance whose last one was not answered.
    fn record_unexited(&self) {
        let unexited: Vec<String> = lock(&self.unexited).iter().cloned().collect();
        for instance_id in unexited {
            if self.record_exited(&instance_id) {
                lock(&self.unexited).remove(&instance_id);
            }
        }
    }

    /// Makes again each refused start due in `pass`, on a thread of `scope`, while its instance
    /// reads `Starting`; a start whose instance reads otherwise is dropped.
    fn retry_due<'scope>(
        &'scope self,
        scope: &'scope Scope<'scope, '_>,
        pass: u64,
        instances: &[Value],
    ) {
        let due: Vec<Retry> = {
            let mut retries = lock(&self.retries);
            let (due, later) = retries.drain(..).partition(|retry| retry.due <= pass);
            *retries = later;
            due
        };
        for retry in due {
            if !reads_starting(instances, &retry.start.instance_id) {
                eprintln!(
                    "weft-agent: {} no longer reads Starting: its refused process is not started again",
                    retry.start.instance_id
                );
                continue;
            }
            scope.spawn(move || self.run(retry.start, retry.process, retry.attempt, pass));
        }
    }

    /// Runs `process` of `start` through the exec port to its end, as attempt `attempt` made in
    /// pass `pass`, and writes its exit to the report. A refusal before the process ran is
    /// started again or reported.
    fn run(&self, start: Arc<Start>, process: Process, attempt: u32, pass: u64) {
        let mut ran = false;
        let ended = self.exec.run(&process, &mut |state| {
            if !ran && matches!(state, ExecState::Running | ExecState::Exited) {
                ran = true;
                self.ran(&start);
            }
        });
        let instance_id = &start.instance_id;
        match ended {
            Ok(exited) => {
                if !ran {
                    self.ran(&start);
                }
                if let Err(error) = self.write(|report| report.exited(instance_id, &exited)) {
                    eprintln!("weft-agent: {instance_id}: {error}");
                }
                self.ended(&start, exited.code == Some(0));
            }
            Err(error) if ran => {
                eprintln!("weft-agent: a process of {instance_id} through the exec port: {error}");
                self.ended(&start, false);
            }
            Err(error) if again(&error) && attempt < ATTEMPTS => {
                let due = pass + self.retry_after;
                eprintln!(
                    "weft-agent: a process of {instance_id} refused (attempt {attempt} of {ATTEMPTS}), started again in pass {due}: {error}"
                );
                lock(&self.retries).push(Retry {
                    start,
                    process,
                    attempt: attempt + 1,
                    due,
                });
            }
            Err(error) => {
                eprintln!(
                    "weft-agent: a process of {instance_id} refused (attempt {attempt} of {ATTEMPTS}), not started again: {error}"
                );
                let code = refusal_code(&error);
                if let Err(error) = self.write(|report| report.refused(instance_id, &code)) {
                    eprintln!("weft-agent: {instance_id}: {error}");
                }
                self.ended(&start, false);
            }
        }
    }

    /// One process of `start` ran; after the last one, `RecordInstanceRunning`, followed again in
    /// the next passes when it is not answered.
    fn ran(&self, start: &Arc<Start>) {
        let before = start
            .left
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |left| {
                left.checked_sub(1)
            });
        if before != Ok(1) {
            return;
        }
        if self.record_running(&start.instance_id) {
            self.running_answered(start);
        } else {
            lock(&self.unrecorded).insert(start.instance_id.clone(), Arc::clone(start));
        }
    }

    /// `RecordInstanceRunning` of `start` was answered.
    fn running_answered(&self, start: &Start) {
        lock(&start.end).running = true;
        self.record_exit_when_due(start);
    }

    /// A process of `start` ended for good: it exited 0 (`zero`), or it ended otherwise.
    fn ended(&self, start: &Start, zero: bool) {
        {
            let mut end = lock(&start.end);
            if zero {
                end.exited += 1;
            } else {
                end.failed = true;
            }
        }
        self.record_exit_when_due(start);
    }

    /// `RecordInstanceExited` of `start`, once: when its restart mode is `Never`, its
    /// `RecordInstanceRunning` was answered and every one of its processes (at least one) exited
    /// 0. Followed again in the next passes when it is not answered.
    fn record_exit_when_due(&self, start: &Start) {
        {
            let mut end = lock(&start.end);
            let due = start.never
                && start.processes > 0
                && end.running
                && !end.failed
                && end.exited == start.processes
                && !end.sent;
            if !due {
                return;
            }
            end.sent = true;
        }
        if !self.record_exited(&start.instance_id) {
            lock(&self.unexited).insert(start.instance_id.clone());
        }
    }

    /// `RecordInstanceExited` of `instance_id` with exit code 0: whether the control host
    /// answered it. A refusal is an answer (the instance does not read `Running` any more: it is
    /// not sent again).
    fn record_exited(&self, instance_id: &str) -> bool {
        match self.command(
            EXITED,
            json!({"instance_id": instance_id, "node_id": self.node_id, "exit_code": 0}),
        ) {
            Ok(answer)
                if matches!(
                    answer.body["outcome"].as_str(),
                    Some("exited" | "exited-restart")
                ) || committed(&answer) =>
            {
                true
            }
            Ok(answer) => {
                eprintln!(
                    "weft-agent: {EXITED} {instance_id} answered {}: {}",
                    answer.status, answer.body
                );
                answer.status < 500
            }
            Err(error) => {
                eprintln!("weft-agent: {EXITED} {instance_id}: {error}");
                false
            }
        }
    }

    /// `RecordInstanceRunning` of `instance_id`: whether the control host answered it.
    fn record_running(&self, instance_id: &str) -> bool {
        match self.command(
            RUNNING,
            json!({"instance_id": instance_id, "node_id": self.node_id}),
        ) {
            Ok(answer)
                if matches!(
                    answer.body["outcome"].as_str(),
                    Some("running-ready" | "running")
                ) || committed(&answer) =>
            {
                true
            }
            Ok(answer) => {
                eprintln!(
                    "weft-agent: {RUNNING} {instance_id} answered {}: {}",
                    answer.status, answer.body
                );
                answer.status < 500
            }
            Err(error) => {
                eprintln!("weft-agent: {RUNNING} {instance_id}: {error}");
                false
            }
        }
    }

    fn command(&self, command: &str, input: Value) -> Result<Answer, String> {
        self.client
            .command(command, NODE_AGENT, json!({}), input)
            .map_err(|error| format!("the control host did not answer: {error}"))
    }

    fn write(&self, line: impl FnOnce(&mut Report) -> std::io::Result<()>) -> Result<(), String> {
        line(&mut lock(self.report)).map_err(|error| format!("report: {error}"))
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// An answer `501` whose command took effect (a binding of its event is not implemented).
fn committed(answer: &Answer) -> bool {
    answer.status == 501 && answer.body["committed"] == true
}

/// Sends the image record `record` of `instance_id` (`story:node-image-records`); a refusal is
/// logged and nothing waits on it.
fn image_record(instance_id: &str, record: &str, send: impl FnOnce() -> Result<String, String>) {
    if let Err(refusal) = send() {
        eprintln!("weft-agent: {record} of {instance_id}: {refusal}");
    }
}

/// Whether `instance_id` reads `Starting` in `instances`.
fn reads_starting(instances: &[Value], instance_id: &str) -> bool {
    instances
        .iter()
        .any(|row| row["instance_id"] == instance_id && row["state"] == "Starting")
}

/// Whether a start refused with `error` is made again: the place refused it with `retriable:
/// true`, so it started nothing and the same request may succeed later. `Unavailable` is not:
/// the place did not answer and may have started the process.
fn again(error: &ExecError) -> bool {
    matches!(
        error,
        ExecError::Refused {
            retriable: true,
            ..
        }
    )
}

/// The code of a refusal in the report: the place's own code (`exec.sandbox-unavailable`), or,
/// for a refusal of the port itself, its name.
fn refusal_code(error: &ExecError) -> String {
    match error {
        ExecError::Refused { code, .. }
        | ExecError::Ended {
            refusal: Some(code),
            ..
        } => code.clone(),
        ExecError::Ended { refusal: None, .. } => "ended".to_owned(),
        ExecError::EmptyCommand => "empty-command".to_owned(),
        ExecError::HostPath(_) => "host-path".to_owned(),
        ExecError::NoExit(_) => "no-exit".to_owned(),
        ExecError::Shared(Refusal::Unavailable { .. }) => "unavailable".to_owned(),
        ExecError::Shared(Refusal::NotServed { .. }) => "not-served".to_owned(),
        ExecError::Shared(Refusal::Invalid { .. }) => "invalid".to_owned(),
    }
}

/// The rows of a view's answer.
fn rows(answer: Answer, view: &str) -> Result<Vec<Value>, String> {
    if answer.status != 200 {
        return Err(format!(
            "{view} answered {}: {}",
            answer.status, answer.body
        ));
    }
    match answer.body["rows"].as_array() {
        Some(rows) => Ok(rows.clone()),
        None => Err(format!("{view}: no rows in {}", answer.body)),
    }
}

/// The limits of every process of `instance`. A process of a `Service` replica (its instance
/// names a `service_id`) runs until it is stopped, so it gets the longest `timeout` and
/// `cpu_time` the exec port accepts ([`Limits::LONGEST`], 24 hours); any other instance (a
/// snippet's invocation, a job's task) runs to its end under the port's default limits.
///
/// An exec is not a long-lived workload: substrate has none on the host driver (substrate gap 1,
/// cloudspec's [`docs/platform-ports.md`](https://github.com/beyond10x/cloudspec/blob/2ed72c2866bbd165da2de75250b2bfcb340a96ae/docs/platform-ports.md) § 10), so a replica still ends after 24 hours. Running it until it is
/// stopped is `story:ports-node-workloads-local` (the `workloads` port).
fn limits(instance: &Value) -> Limits {
    if instance["service_id"].is_null() {
        Limits::default()
    } else {
        Limits {
            timeout: Limits::LONGEST,
            cpu_time: Limits::LONGEST,
            ..Limits::default()
        }
    }
}

/// The processes of an instance row: each one's command and environment, under the instance's
/// [`limits`].
fn processes(instance: &Value) -> Vec<Process> {
    let limits = limits(instance);
    process_rows(instance)
        .iter()
        .map(|process| {
            let mut started = Process::new(command(process)).limits(limits);
            for (name, value) in environment(process) {
                started = started.env(name, value);
            }
            started
        })
        .collect()
}

/// The processes of an instance row as workloads of the `workloads` port: each under the key of
/// the instance's assignment and the process's name, with its command and environment, the
/// instance's `minimum_isolation` (an adapter that runs only some levels refuses the others,
/// `story:ports-node-workloads-local`), and what `run` (the instance's row of
/// `weft.workloads.NodeInstanceRuns`) names of its workload: the host user, the stop, and for
/// the `Main` process the prestart steps ([`supervise::run_spec`]). The port's defaults for what
/// `run` does not name; never a restart by the place (the agent decides restarts,
/// `follow::supervise`). An image workload's specs name its image by the instance's digest and
/// carry `root`, the root filesystem the `images` port prepared for it
/// (`story:node-image-records`).
fn workload_specs(
    instance: &Value,
    run: &Value,
    root: Option<&RootRef>,
) -> Vec<(WorkloadKey, WorkloadSpec)> {
    let assignment = instance["assignment_id"].as_str().unwrap_or_default();
    let isolation = level_of(instance);
    // story:node-workloads-by-isolation: an image workload's image, by the instance's digest.
    let image = instance["artifact_digest"]
        .as_str()
        .filter(|_| is_image(run));
    let root = root.filter(|_| is_image(run));
    process_rows(instance)
        .iter()
        .map(|process| {
            let key = WorkloadKey::new(assignment, process["name"].as_str().unwrap_or_default());
            let mut spec = WorkloadSpec::new(command(process));
            if let Some(level) = isolation {
                spec = spec.isolation(level);
            }
            if let Some(digest) = image {
                spec = spec.image(digest);
            }
            if let Some(root) = root {
                spec = spec.root(root.clone());
            }
            for (name, value) in environment(process) {
                spec = spec.env(name, value);
            }
            (key, supervise::run_spec(spec, process, run))
        })
        .collect()
}

/// The isolation level of an instance row, its `minimum_isolation`: the level whose adapter of
/// the `workloads` port starts it; none for a name the agent does not know.
pub(crate) fn level_of(instance: &Value) -> Option<IsolationLevel> {
    instance["minimum_isolation"]
        .as_str()
        .and_then(IsolationLevel::from_name)
}

/// Whether the row of `weft.workloads.NodeInstanceRuns` names a workload of package kind `Image`
/// (`story:node-workloads-by-isolation`).
pub(crate) fn is_image(run: &Value) -> bool {
    run["package_kind"] == "Image"
}

/// The `processes` of an instance row.
fn process_rows(instance: &Value) -> &[Value] {
    instance["processes"].as_array().map_or(&[], Vec::as_slice)
}

/// A process's `command`: its program and its arguments.
fn command(process: &Value) -> Vec<String> {
    process["command"]
        .as_array()
        .map(|argv| {
            argv.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

/// A process's `environment`: each variable with its text value.
fn environment(process: &Value) -> Vec<(String, String)> {
    process["environment"]
        .as_object()
        .map(|environment| {
            environment
                .iter()
                .filter_map(|(name, value)| Some((name.clone(), value.as_str()?.to_owned())))
                .collect()
        })
        .unwrap_or_default()
}

/// The code of a refusal of the `workloads` port in the report, named as [`refusal_code`] names
/// the refusals every port shares.
fn workload_refusal_code(error: &WorkloadError) -> String {
    match error {
        WorkloadError::UnknownWorkload(_) => "unknown-workload",
        WorkloadError::Shared(Refusal::Unavailable { .. }) => "unavailable",
        WorkloadError::Shared(Refusal::NotServed { .. }) => "not-served",
        WorkloadError::Shared(Refusal::Invalid { .. }) => "invalid",
    }
    .to_owned()
}
