//! The processes of a process workload (`story:slot-node-process`): an instance whose workload
//! has package kind `Process` starts through the `workloads` port as a `Service` replica does
//! (`Follower::start_workloads`), and the agent goes on holding each of its processes once it ran.
//!
//! - Start: each process's spec adds what the workload names ([`run_spec`]): its host user
//!   (`run_as`), its host directories (`story:slot-node-host-paths`: each checked before the
//!   start, a missing `rw` one made; one that fails ends the start, a report line names its path,
//!   and the instance does not reach `Running`), its stop (`grace`, `kill`), and for the `Main`
//!   process its prestart steps in list order, a privileged step passed as such. The port runs the steps before the command; a
//!   step that fails ends the start in `failed`, a report line with the failure, and the instance
//!   does not reach `Running`.
//! - A process that ran is recorded in the node's own records with `weft.node.StartProcess`
//!   ([`NodeRecords`](crate::records::NodeRecords)) before its instance is recorded `Running`
//!   (`story:released-assignment-start-race`: an assignment released once the instance reads
//!   `Running` finds its process recorded), and observed once a pass. Every process
//!   started through the port is held so, a `Service` replica's too: its workload names no
//!   `restart`, so an exit keeps it down.
//! - An exit that keeps a process down (by the workload's `restart`, or under `Never`) ends it
//!   for good and counts in its instance's exit bookkeeping as an exit through the exec port
//!   does (`Follower::ended`): an instance of restart mode `Never` whose processes all exited 0
//!   is recorded with `RecordInstanceExited`.
//! - Restart: the agent passes the port the restart rule `Never` and decides itself, by the
//!   workload's `restart`: after an exit it keeps the process down (`policy`, or a code in
//!   `keep_down_on_exit`), or waits `delay`, calls [`Workloads::restart`] and records the restart
//!   with `weft.node.RestartProcess` (reason `Exited`, the restarts in the policy's window, and
//!   the delay as the wait, within the policy's backoff bounds). Each exit and restart is a report
//!   line.
//! - Stop: a process whose assignment no longer reads `Active` on this node (released, ended, or
//!   gone from the work list) or is ordered stopped (`desired: Stop`) is stopped through the port
//!   with the workload's grace and kill scope, recorded with `weft.node.StopProcess`, reported,
//!   and no longer held: it is started nowhere else.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::Scope;
use std::time::{Duration, Instant};

use serde_json::Value;
use weft_platform::node::{
    CpuPriority, HostVolume, IsolationLevel, KillScope, Observation, PrestartStep, ProcessExit,
    ProcessLimits, RestartMode, RestartRule, StopRule, WorkloadError, WorkloadKey, WorkloadSpec,
    WorkloadState,
};

use super::checks::{self, Probe, ReadyCommand};
use super::{lock, Follower, Start};

/// Whether the row of `weft.workloads.NodeInstanceRuns` names a workload of package kind
/// `Process`.
pub(super) fn is_process(run: &Value) -> bool {
    run["package_kind"] == "Process"
}

/// The `mount` of a host directory seen at its own path.
const SAME: &str = "same";

/// `spec` of `process` (a row of an instance's `processes`) with what `run`, the instance's row
/// of `weft.workloads.NodeInstanceRuns`, names of its workload: the host user, the host
/// directories (`mount: same` at the host path, writable under `Rw`), the stop, and for the
/// `Main` process the prestart steps. A `run` without them leaves the port's defaults.
pub(super) fn run_spec(mut spec: WorkloadSpec, process: &Value, run: &Value) -> WorkloadSpec {
    if let Some(user) = run["run_as"]["user"].as_str() {
        spec = spec.run_as(user);
    }
    for volume in run["volumes"].as_array().into_iter().flatten() {
        let Some(host_path) = volume["host_path"].as_str() else {
            continue;
        };
        let mount = match volume["mount"].as_str() {
            Some(SAME) | None => host_path,
            Some(mount) => mount,
        };
        spec = spec.volume(HostVolume::new(host_path, mount, volume["mode"] == "Rw"));
    }
    if !run["stop"].is_null() {
        spec = spec.stop(stop_rule(&run["stop"]));
    }
    // story:slot-node-single-rules: the ceilings and the CPU share of the workload.
    let limit = |name: &str| run["limits"][name].as_u64();
    spec = spec.limits(ProcessLimits {
        cpu_millis: limit("cpu_millis"),
        memory_mib: limit("memory_mib"),
        open_files: limit("open_files"),
    });
    if let Some(priority) = run["process_priority"]["cpu"]
        .as_str()
        .and_then(CpuPriority::from_name)
    {
        spec = spec.priority(priority);
    }
    if process["role"] == "Main" {
        for step in run["prestart"].as_array().into_iter().flatten() {
            spec = spec.prestart(
                PrestartStep::new(strings(&step["command"])).privileged(step["privileged"] == true),
            );
        }
    }
    spec
}

/// Where a held process is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// Started again; not yet seen `running` since.
    Starting,
    /// Seen `running`.
    Up,
    /// Ended on its own; started again at this instant.
    Due(Instant),
    /// Ended on its own and kept down.
    Down,
    /// A start again that did not reach `running`.
    Failed,
}

/// The bounds of the instance's restart policy (`weft.workloads.RestartPolicy`) that a recorded
/// restart must keep.
#[derive(Debug, Clone, Copy)]
struct Backoff {
    initial: i64,
    max: i64,
    window: Duration,
}

/// One process started through the `workloads` port that ran and that this run holds.
pub(super) struct Supervised {
    pub(super) instance_id: String,
    /// The start of its instance, whose exit bookkeeping an end of this process counts in.
    pub(super) start: Arc<Start>,
    pub(super) process: String,
    /// The key the port holds it under: the first instance's assignment and the process name.
    pub(super) key: WorkloadKey,
    /// The assignment it runs for: its key's, or the one of the instance a reload handed it to
    /// (`story:slot-node-single-rules`); stopped once that one is no longer held.
    pub(super) follows: String,
    /// Its workload's identity: a new version of the same identity whose `upgrade` is `Reload`
    /// signals this process instead of starting one ([`super::reload`]).
    pub(super) identity: Option<String>,
    /// The isolation level of the instance it was started for: its adapter of the `workloads`
    /// port is the one of that level (`story:node-workloads-by-isolation`).
    pub(super) isolation: Option<IsolationLevel>,
    /// Its `ready` checks of kind `Command`, and the stop flag of their probes once started.
    pub(super) checks: Vec<ReadyCommand>,
    pub(super) probing: Option<Arc<AtomicBool>>,
    stop: StopRule,
    /// The workload's own restart rule, which the agent applies.
    restart: RestartRule,
    backoff: Backoff,
    phase: Phase,
    /// Its `weft.node.LocalProcess`, once `StartProcess` was answered.
    pub(super) local_process_id: Option<String>,
    /// The restarts so far, and the instants of those within the policy's window.
    restarts: u32,
    restarted_at: Vec<Instant>,
}

impl Supervised {
    /// The process under `key` of `instance`, started as `start`, before it ran. Its stop and
    /// restart are the workload's as `run` names them; a workload that names no restart (a
    /// `Service` replica) is never restarted by the agent.
    pub(super) fn new(start: &Arc<Start>, instance: &Value, run: &Value, key: WorkloadKey) -> Self {
        Self {
            instance_id: start.instance_id.clone(),
            start: Arc::clone(start),
            process: key.process.clone(),
            follows: key.assignment.clone(),
            identity: run["identity"].as_str().map(str::to_owned),
            isolation: super::level_of(instance),
            checks: checks::ready_commands(instance, &key.process),
            probing: None,
            key,
            stop: stop_rule(&run["stop"]),
            restart: restart_rule(&run["restart"]),
            backoff: backoff(&instance["restart_policy"]),
            phase: Phase::Starting,
            local_process_id: None,
            restarts: 0,
            restarted_at: Vec::new(),
        }
    }
}

impl Supervised {
    /// Whether its command runs or is being started again: a reload can signal it.
    pub(super) fn runs(&self) -> bool {
        matches!(self.phase, Phase::Up | Phase::Starting)
    }

    /// Hands the process to the instance of `start`, held by the assignment `assignment`, after a
    /// reload signalled it (`story:slot-node-single-rules`): its exits count for that instance
    /// from now on, it is stopped once that assignment is no longer held, its local process is
    /// recorded again for it, and its probes start again for it.
    pub(super) fn hand_to(&mut self, start: &Arc<Start>, assignment: &str) {
        if let Some(probing) = self.probing.take() {
            probing.store(true, Ordering::SeqCst);
        }
        self.instance_id = start.instance_id.clone();
        self.start = Arc::clone(start);
        self.follows = assignment.to_owned();
        self.local_process_id = None;
    }
}

impl Follower<'_> {
    /// Holds `process` from its first `observation` that ran (`running`, or `exited` before the
    /// agent saw it `running`): recorded with `weft.node.StartProcess`, and an exit already seen
    /// handled as [`Follower::tend`] handles one.
    pub(super) fn hold(
        &self,
        mut process: Supervised,
        observation: &Observation,
    ) -> Result<(), String> {
        self.local_process(&mut process);
        self.observed(&mut process, observation)?;
        lock(&self.supervised).push(process);
        Ok(())
    }

    /// One pass over the held processes: each whose assignment is no longer held, or is ordered
    /// stopped, is dropped and stopped on a thread of `scope` (its grace does not hold up the
    /// pass); every other one is observed. `assignments` are this node's `Active` assignments.
    pub(super) fn tend<'scope>(
        &'scope self,
        scope: &'scope Scope<'scope, '_>,
        assignments: &[Value],
    ) -> Result<(), String> {
        let held = std::mem::take(&mut *lock(&self.supervised));
        let mut kept = Vec::with_capacity(held.len());
        for mut process in held {
            let assignment = assignments
                .iter()
                .find(|row| row["assignment_id"] == process.follows.as_str());
            if assignment.is_none_or(|row| row["desired"] == "Stop") {
                // A stop waits out the workload's grace (hours for a part that drains,
                // `story:host-stop-grace`), so it runs on a thread of its own and the passes go
                // on. The process is not held meanwhile, so no second stop of it begins; one
                // that is not stopped is held again, to stop in a later pass.
                scope.spawn(move || match self.stopped(&process) {
                    Ok(true) => {}
                    Ok(false) => lock(&self.supervised).push(process),
                    Err(error) => eprintln!("weft-agent: stop {}: {error}", process.key),
                });
                continue;
            }
            self.probe(scope, &mut process);
            let Some(workloads) = self.adapter(process.isolation) else {
                kept.push(process);
                continue;
            };
            match workloads.observe(&process.key) {
                Ok(observation) => self.observed(&mut process, &observation)?,
                Err(error) => eprintln!("weft-agent: observe {}: {error}", process.key),
            }
            kept.push(process);
        }
        lock(&self.supervised).extend(kept);
        Ok(())
    }

    /// Starts the probes of the `ready` checks of `process` on threads of `scope`
    /// (`story:slot-node-single-rules`, [`checks::run`]) once it is seen `running` and its
    /// instance was recorded `Running`, unless they run already.
    fn probe<'scope>(&'scope self, scope: &'scope Scope<'scope, '_>, process: &mut Supervised) {
        if process.checks.is_empty()
            || process.probing.is_some()
            || process.phase != Phase::Up
            || !lock(&process.start.end).running
        {
            return;
        }
        let stop = Arc::new(AtomicBool::new(false));
        for check in &process.checks {
            let probe = Probe {
                instance_id: process.instance_id.clone(),
                process: process.process.clone(),
                check: check.clone(),
                stop: Arc::clone(&stop),
            };
            scope.spawn(move || checks::run(self.client, self.node_id, self.exec, &probe));
        }
        process.probing = Some(stop);
    }

    /// What `observation` of `process` asks of the agent.
    fn observed(&self, process: &mut Supervised, observation: &Observation) -> Result<(), String> {
        // story:slot-node-network: the ports of a running process, observed once a pass.
        crate::ports::observe(
            self.client,
            self.node_id,
            self.adapter(process.isolation),
            self.report,
            &process.key,
            &process.instance_id,
            observation,
        );
        match observation.state {
            WorkloadState::Running => process.phase = Phase::Up,
            WorkloadState::Exited => match process.phase {
                Phase::Starting | Phase::Up => {
                    let exit = observation.last_exit.unwrap_or(ProcessExit::Signal);
                    let kept_down = !process.restart.restarts_after(exit);
                    self.write(|report| {
                        report.process_exited(
                            &process.instance_id,
                            &process.process,
                            exit,
                            kept_down,
                        )
                    })?;
                    if kept_down {
                        // Ended for good: counted as the exec path counts an exit, so an
                        // instance of restart mode `Never` whose processes all exited 0 is
                        // recorded `Exited`.
                        process.phase = Phase::Down;
                        self.ended(&process.start, exit == ProcessExit::Code(0));
                    } else {
                        process.phase = Phase::Due(Instant::now() + process.restart.delay);
                        self.restart_if_due(process)?;
                    }
                }
                Phase::Due(_) => self.restart_if_due(process)?,
                Phase::Down | Phase::Failed => {}
            },
            WorkloadState::Failed if process.phase != Phase::Failed => {
                process.phase = Phase::Failed;
                if let Some(failure) = &observation.failure {
                    self.write(|report| {
                        report.process_failed(&process.instance_id, &process.process, failure)
                    })?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// Starts `process` again through the port when its delay passed, and records the restart
    /// with `weft.node.RestartProcess`.
    fn restart_if_due(&self, process: &mut Supervised) -> Result<(), String> {
        let Phase::Due(at) = process.phase else {
            return Ok(());
        };
        let Some(workloads) = self.adapter(process.isolation) else {
            return Ok(());
        };
        if Instant::now() < at {
            return Ok(());
        }
        if let Err(error) = workloads.restart(&process.key) {
            eprintln!("weft-agent: restart {}: {error}", process.key);
            return Ok(());
        }
        process.phase = Phase::Starting;
        process.restarts += 1;
        let now = Instant::now();
        process
            .restarted_at
            .retain(|then| now.duration_since(*then) < process.backoff.window);
        process.restarted_at.push(now);
        self.write(|report| {
            report.process_restarted(&process.instance_id, &process.process, process.restarts)
        })?;
        self.record_restart(process);
        Ok(())
    }

    /// `weft.node.RestartProcess` of `process`, after `StartProcess` when its local process is
    /// not recorded yet. A refusal is logged and reported; the process runs either way.
    fn record_restart(&self, process: &mut Supervised) {
        let Some(local_process_id) = self.local_process(process) else {
            return;
        };
        let in_window = i64::try_from(process.restarted_at.len()).unwrap_or(i64::MAX);
        let delay = i64::try_from(process.restart.delay.as_secs()).unwrap_or(i64::MAX);
        let wait = delay.clamp(process.backoff.initial, process.backoff.max);
        if let Err(refusal) =
            self.records
                .restart_process(&local_process_id, self.node_id, in_window, wait)
        {
            self.record_refused(process, "RestartProcess", &refusal);
        }
    }

    /// Logs and reports that the node's records refused `record` of `process` with `refusal`. A
    /// report that cannot be written is logged too: the process runs either way.
    fn record_refused(&self, process: &Supervised, record: &str, refusal: &str) {
        eprintln!("weft-agent: {record} {}: {refusal}", process.key);
        if let Err(error) = self.write(|report| {
            report.record_refused(&process.instance_id, &process.process, record, refusal)
        }) {
            eprintln!("weft-agent: {record} {}: {error}", process.key);
        }
    }

    /// The local process of `process`: recorded with `weft.node.StartProcess` the first time it
    /// is asked for; `None` while that is refused.
    pub(super) fn local_process(&self, process: &mut Supervised) -> Option<String> {
        if process.local_process_id.is_none() {
            match self.records.start_process(
                self.node_id,
                &process.follows,
                &process.instance_id,
                &process.process,
            ) {
                Ok(id) => process.local_process_id = Some(id),
                Err(refusal) => self.record_refused(process, "StartProcess", &refusal),
            }
        }
        process.local_process_id.clone()
    }

    /// Stops `process` through the port with its stop rule, records and reports the stop:
    /// whether it is no longer held (a refusal other than an unknown workload keeps it, to stop
    /// again in the next pass).
    fn stopped(&self, process: &Supervised) -> Result<bool, String> {
        if let Some(probing) = &process.probing {
            probing.store(true, Ordering::SeqCst);
        }
        let end = match self
            .adapter(process.isolation)
            .map(|workloads| workloads.stop(&process.key, &process.stop))
        {
            Some(Ok(observation)) => observation.stopped,
            Some(Err(WorkloadError::UnknownWorkload(_))) | None => None,
            Some(Err(error)) => {
                eprintln!("weft-agent: stop {}: {error}", process.key);
                return Ok(false);
            }
        };
        if let Some(local_process_id) = &process.local_process_id {
            if let Err(refusal) = self.records.stop_process(local_process_id, self.node_id) {
                self.record_refused(process, "StopProcess", &refusal);
            }
        }
        self.write(|report| report.process_stopped(&process.instance_id, &process.process, end))?;
        Ok(true)
    }
}

/// The texts of a JSON list.
fn strings(list: &Value) -> Vec<String> {
    list.as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}

/// The longest duration a workload may state (`story:stop-grace-overflow`): a century. A longer
/// `stop.grace`, `restart.delay` or check interval is refused at parse: it is not understood, as
/// a text that is not `<n>s|m|h` or a number past `u64` is not, and the rule takes its default.
/// The agent and the `workloads` port add these durations to the current `Instant`, which panics
/// on overflow; a century is far below what an `Instant` can be advanced by.
pub(super) const LONGEST: Duration = Duration::from_secs(100 * 365 * 24 * 60 * 60);

/// A duration `<n>s`, `<n>m` or `<n>h` (`n` a whole number) of at most [`LONGEST`], as a
/// workload states `stop.grace` and `restart.delay`.
fn duration(text: &str) -> Option<Duration> {
    let (number, scale) = if let Some(number) = text.strip_suffix('s') {
        (number, 1)
    } else if let Some(number) = text.strip_suffix('m') {
        (number, 60)
    } else {
        (text.strip_suffix('h')?, 3600)
    };
    number
        .parse::<u64>()
        .ok()?
        .checked_mul(scale)
        .map(Duration::from_secs)
        .filter(|duration| *duration <= LONGEST)
}

/// The stop rule of a workload's `stop` (`weft.workloads.Stop`): its grace and kill scope, each
/// the port's default when absent or not understood.
fn stop_rule(stop: &Value) -> StopRule {
    let default = StopRule::default();
    let grace = stop["grace"]
        .as_str()
        .and_then(duration)
        .unwrap_or(default.grace);
    let kill = match stop["kill"].as_str() {
        Some("Main") => KillScope::Main,
        Some("Mixed") => KillScope::Mixed,
        Some("Group") => KillScope::Group,
        _ => default.kill,
    };
    StopRule::new(grace, kill)
}

/// The restart rule of a workload's `restart` (`weft.workloads.ProcessRestart`): its policy,
/// delay and the exit codes that keep the process down. Absent: `Never`.
fn restart_rule(restart: &Value) -> RestartRule {
    let policy = match restart["policy"].as_str() {
        Some("Always") => RestartMode::Always,
        Some("OnFailure") => RestartMode::OnFailure,
        _ => RestartMode::Never,
    };
    let delay = restart["delay"]
        .as_str()
        .and_then(duration)
        .unwrap_or(Duration::ZERO);
    RestartRule::new(policy, delay).keep_down_on_exit(
        restart["keep_down_on_exit"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_u64)
            .filter_map(|code| u8::try_from(code).ok()),
    )
}

/// The backoff bounds of an instance's `restart_policy`.
fn backoff(policy: &Value) -> Backoff {
    let initial = policy["backoff_initial_seconds"].as_i64().unwrap_or(1);
    Backoff {
        initial,
        max: policy["backoff_max_seconds"]
            .as_i64()
            .unwrap_or(initial)
            .max(initial),
        window: Duration::from_secs(policy["backoff_window_seconds"].as_u64().unwrap_or(600)),
    }
}
