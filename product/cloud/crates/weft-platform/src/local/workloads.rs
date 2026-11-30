//! The local adapter of the `workloads` port (N3) for isolation `None` (cloudspec's
//! [`docs/platform-ports.md`](https://github.com/beyond10x/cloudspec/blob/2ed72c2866bbd165da2de75250b2bfcb340a96ae/docs/platform-ports.md)
//! § 5 N3, § 8): each process runs unconfined on this host as one of substrate's host processes
//! (ADR 0036), through the client of [`super::host_process`]. The confined levels are not served
//! here.
//!
//! - [`Workloads::start`] refuses, before anything runs, what substrate's host processes cannot
//!   keep ([`HostWorkloads::check`]), checks the host directories
//!   ([`WorkloadSpec::prepare_volumes`]), then runs each prestart step as one host process to its
//!   end, in list order, and then the command as one more. Each record has the node agent's
//!   session as its owner session, a name of its own (`<key>#<n>`, a prestart step
//!   `<key>#<n>.prestart-<step>`), the workload key in its reason, and a lease. A second start of
//!   a live key answers its observation.
//! - [`Workloads::observe`] reads the command's record and maps its state and exit. An end the
//!   adapter did not order (an exit, or an end by the daemon: a lease that ran out, a stop by
//!   another client) is an end of the command: the spec's restart rule decides between `exited`
//!   and `restarting`. substrate restarts nothing, so the adapter does: once the rule's delay
//!   passed, an observe starts the prestart steps and the command again as new records under the
//!   same key, and `restarts` counts them.
//! - [`Workloads::stop`] keeps the rule's grace itself (`story:host-stop-grace`): `SIGTERM` to
//!   the leader of the record's cgroup (kill `Mixed`) or to every process of it (kill `Group`),
//!   a wait of at most the grace for the record's end, then substrate's stop (its own `SIGTERM`
//!   and grace of 10 s, then `cgroup.kill`) for a record that still runs. The kill `Main` is
//!   refused `NotServed` with the field `stop.kill`: substrate's stop ends the whole cgroup. A
//!   waiting restart is dropped.
//! - [`Workloads::processes`] reads `cgroup.procs` of the record's cgroup beneath the daemon's
//!   delegated cgroup root ([`HostWorkloadsConfig::cgroup_root`]), the root of the tree first.
//! - Limits and priority (`story:slot-node-single-rules`, decision A): right after the command's
//!   record started, `cpu.max`, `memory.max` and `cpu.weight` are written into its cgroup from the
//!   spec's `cpu_millis`, `memory_mib` and priority (`HostWorkloads::confine`); the process runs
//!   those first milliseconds without them, and a write that fails stops the record and fails the
//!   start. An open-file limit is refused `NotServed` with the field `limits.open_files`: it must
//!   be set before the program runs, and substrate's start takes none.
//! - [`Workloads::signal`] sends the signal to the leader of the command's cgroup, the first of
//!   `processes`, a process of the daemon's uid; nothing starts again.
//! - Leases: one thread renews every live record at half its TTL. A record whose renewal is
//!   refused is renewed no more, and its next observe reports it as the daemon ended it.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use super::host_process::{
    EndedBy, HostProcessClient, HostProcessError, Owner, ProcessRecord, RecordExit, RecordState,
    StartRequest, STOP_GRACE,
};
use crate::node::{
    IsolationLevel, KillScope, Observation, ProcessExit, StartFailure, StopEnd, StopRule,
    WorkloadError, WorkloadKey, WorkloadSpec, WorkloadState, Workloads,
};
use crate::Refusal;

/// What [`HostWorkloads`] is built with.
#[derive(Debug, Clone)]
pub struct HostWorkloadsConfig {
    /// The `substrate-daemon`'s personal Unix socket.
    pub socket: PathBuf,
    /// The daemon's delegated cgroup root (its `--cgroup-root`): a record's cgroup is a directory
    /// beneath it.
    pub cgroup_root: PathBuf,
    /// The daemon's user: every host process runs as it.
    pub user: String,
    /// The owner session of every record: the node agent's.
    pub session: String,
    /// The TTL of each record's lease (substrate: 1 s to 24 h); renewed at half of it.
    pub lease: Duration,
    /// The wait between two reads of a record that is to end (a prestart step, a stop).
    pub poll: Duration,
    /// The working directory of a workload that names none.
    pub working_dir: PathBuf,
    /// The longest a prestart step runs; substrate ends it then (`timeout_ms`).
    pub prestart_timeout: Duration,
    /// The longest a stop waits for the record's end after substrate's stop, past the rule's own
    /// grace: substrate's grace and a margin.
    pub stop_wait: Duration,
}

impl HostWorkloadsConfig {
    /// A lease of 60 s, a poll of 100 ms, `/` as the working directory, prestart steps of at most
    /// 90 s (systemd's `DefaultTimeoutStartSec`) and a stop that waits 15 s.
    pub fn new(
        socket: impl Into<PathBuf>,
        cgroup_root: impl Into<PathBuf>,
        user: impl Into<String>,
        session: impl Into<String>,
    ) -> Self {
        Self {
            socket: socket.into(),
            cgroup_root: cgroup_root.into(),
            user: user.into(),
            session: session.into(),
            lease: Duration::from_secs(60),
            poll: Duration::from_millis(100),
            working_dir: PathBuf::from("/"),
            prestart_timeout: Duration::from_secs(90),
            stop_wait: STOP_GRACE + Duration::from_secs(5),
        }
    }

    #[must_use]
    pub const fn lease(mut self, lease: Duration) -> Self {
        self.lease = lease;
        self
    }

    #[must_use]
    pub const fn poll(mut self, poll: Duration) -> Self {
        self.poll = poll;
        self
    }

    /// The daemon's user, read once from its socket: substrate serves host processes only to a
    /// peer of its own uid and runs them as that uid, the owner of its personal socket. The name
    /// is that uid's in `/etc/passwd`, else, when the uid is this process's own, `USER` (or
    /// `LOGNAME`); `None` when neither names it.
    pub fn daemon_user(socket: &Path) -> Option<String> {
        use std::os::unix::fs::MetadataExt;

        let uid = std::fs::metadata(socket).ok()?.uid();
        let passwd = std::fs::read_to_string("/etc/passwd").unwrap_or_default();
        let named = passwd.lines().find_map(|line| {
            let mut fields = line.split(':');
            let name = fields.next()?;
            let owner: u32 = fields.nth(1)?.parse().ok()?;
            (owner == uid && !name.is_empty()).then(|| name.to_owned())
        });
        named.or_else(|| {
            let status = std::fs::read_to_string("/proc/self/status").ok()?;
            let own: u32 = status
                .lines()
                .find_map(|line| line.strip_prefix("Uid:"))?
                .split_whitespace()
                .next()?
                .parse()
                .ok()?;
            let var = |name: &str| std::env::var(name).ok().filter(|value| !value.is_empty());
            (own == uid).then(|| var("USER").or_else(|| var("LOGNAME")))?
        })
    }
}

/// The command's record of a workload: its id and its cgroup's name.
#[derive(Debug, Clone)]
struct Current {
    id: String,
    cgroup: String,
}

struct Entry {
    spec: WorkloadSpec,
    /// Starts of the workload, the first included: part of each record's owner name.
    generation: u32,
    record: Option<Current>,
    state: WorkloadState,
    last_exit: Option<ProcessExit>,
    restarts: u32,
    stopped: Option<StopEnd>,
    failure: Option<StartFailure>,
    restart_at: Instant,
    /// `restarting` was answered to a caller since the workload entered it.
    restart_answered: bool,
}

impl Entry {
    fn observation(&self) -> Observation {
        Observation {
            state: self.state,
            last_exit: self.last_exit,
            restarts: self.restarts,
            stopped: self.stopped,
            failure: self.failure.clone(),
        }
    }

    fn restarting(&mut self, delay: Duration, answered: bool) {
        self.restarts += 1;
        self.state = WorkloadState::Restarting;
        self.record = None;
        self.stopped = None;
        self.restart_at = Instant::now() + delay;
        self.restart_answered = answered;
    }
}

/// The live records whose leases the renewer holds, by id with their last renewal, and those
/// whose renewal was refused.
#[derive(Default)]
struct Leases {
    held: BTreeMap<String, Instant>,
    refused: BTreeSet<String>,
    closed: bool,
}

struct Shared {
    client: HostProcessClient,
    config: HostWorkloadsConfig,
    entries: Mutex<BTreeMap<WorkloadKey, Entry>>,
    leases: Mutex<Leases>,
    wake: Condvar,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Shared {
    fn hold(&self, id: &str) {
        lock(&self.leases)
            .held
            .insert(id.to_owned(), Instant::now());
    }

    fn release(&self, id: &str) {
        let mut leases = lock(&self.leases);
        leases.held.remove(id);
        leases.refused.remove(id);
    }

    fn refused(&self, id: &str) -> bool {
        lock(&self.leases).refused.contains(id)
    }

    /// Renews each held lease at half its TTL until the adapter is dropped. A refusal drops the
    /// lease and marks the record; no answer is tried again at the next tick.
    fn renew(&self) {
        let ttl = self.config.lease;
        let half = ttl / 2;
        let tick = (ttl / 10).max(Duration::from_millis(1));
        let mut leases = lock(&self.leases);
        loop {
            if leases.closed {
                return;
            }
            let now = Instant::now();
            let due: Vec<String> = leases
                .held
                .iter()
                .filter(|(_, renewed)| now.duration_since(**renewed) >= half)
                .map(|(id, _)| id.clone())
                .collect();
            if due.is_empty() {
                leases = self
                    .wake
                    .wait_timeout(leases, tick)
                    .unwrap_or_else(PoisonError::into_inner)
                    .0;
                continue;
            }
            drop(leases);
            for id in due {
                let renewed = self.client.renew(&id, ttl);
                let mut leases = lock(&self.leases);
                match renewed {
                    Ok(_) => {
                        if let Some(at) = leases.held.get_mut(&id) {
                            *at = Instant::now();
                        }
                    }
                    Err(HostProcessError::Refused { .. }) => {
                        if leases.held.remove(&id).is_some() {
                            leases.refused.insert(id);
                        }
                    }
                    Err(_) => {}
                }
            }
            leases = lock(&self.leases);
        }
    }
}

/// The `workloads` adapter on substrate's host processes.
pub struct HostWorkloads {
    shared: Arc<Shared>,
    renewer: Option<JoinHandle<()>>,
}

impl Drop for HostWorkloads {
    /// Ends the renewer. The records run on until their leases run out, then the daemon stops
    /// them.
    fn drop(&mut self) {
        lock(&self.shared.leases).closed = true;
        self.shared.wake.notify_all();
        if let Some(renewer) = self.renewer.take() {
            let _ = renewer.join();
        }
    }
}

/// The period of `cpu.max`, in µs: the kernel's default, 100 ms.
const CPU_PERIOD_US: u64 = 100_000;

fn not_served(operation: &str) -> WorkloadError {
    WorkloadError::Shared(Refusal::NotServed {
        operation: operation.to_owned(),
    })
}

fn shared(error: &HostProcessError) -> WorkloadError {
    WorkloadError::Shared(error.refusal())
}

fn not_found(error: &HostProcessError) -> bool {
    error.code() == Some("process.not-found")
}

fn exit_of(record: &ProcessRecord) -> Option<ProcessExit> {
    match &record.exit {
        Some(RecordExit::Code(code)) => Some(ProcessExit::Code(*code)),
        Some(RecordExit::Signal(_)) => Some(ProcessExit::Signal),
        None => None,
    }
}

/// `SIGKILL` as substrate names it (`SIGKILL`), or bare.
fn killed(signal: &str) -> bool {
    matches!(signal, "SIGKILL" | "KILL" | "9")
}

/// A stop rule the adapter keeps (`story:host-stop-grace`): it sends the stop signal itself and
/// waits out any grace, then ends the record with substrate's stop, which ends every member of the
/// cgroup (`cgroup.kill` at the latest). So the kill reaches the whole cgroup: `Group` and `Mixed`
/// are served, `Main` (the kill of the main process only) is not.
fn check_stop(rule: &StopRule) -> Result<(), WorkloadError> {
    if rule.kill == KillScope::Main {
        return Err(not_served("stop.kill"));
    }
    Ok(())
}

/// `SIGTERM`, the stop signal of every stop rule.
const STOP_SIGNAL: &str = "TERM";

/// Sends the signal `name` to `pid`, a process of the daemon's uid, which is this agent's.
fn send(pid: u32, name: &str) -> Result<(), WorkloadError> {
    let invalid = |reason: String| {
        WorkloadError::Shared(Refusal::Invalid {
            field: "signal".to_owned(),
            reason,
        })
    };
    let number =
        crate::node::signal_number(name).ok_or_else(|| invalid(format!("no signal {name}")))?;
    let process = libc::pid_t::try_from(pid)
        .map_err(|_| invalid(format!("the process {pid} has no pid of this host")))?;
    // SAFETY: kill(2) takes two integers and touches no memory of this process.
    if unsafe { libc::kill(process, number) } != 0 {
        let error = std::io::Error::last_os_error();
        return Err(WorkloadError::Shared(Refusal::Unavailable {
            detail: format!("kill -{name} {pid}: {error}"),
        }));
    }
    Ok(())
}

/// `pids` with the root of their tree first: the first whose parent is not among them (the
/// daemon started the leader, from outside its cgroup). The others keep their order.
fn root_first(mut pids: Vec<u32>) -> Vec<u32> {
    let parent = |pid: u32| -> Option<u32> {
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        let (_, after) = stat.rsplit_once(')')?;
        after.split_whitespace().nth(1)?.parse().ok()
    };
    let root = pids
        .iter()
        .position(|pid| parent(*pid).is_some_and(|ppid| !pids.contains(&ppid)));
    if let Some(root) = root {
        let pid = pids.remove(root);
        pids.insert(0, pid);
    }
    pids
}

impl HostWorkloads {
    /// The adapter for the daemon `config` names, without asking the daemon anything.
    pub fn new(config: HostWorkloadsConfig) -> Self {
        let shared = Arc::new(Shared {
            client: HostProcessClient::new(config.socket.clone()),
            config,
            entries: Mutex::new(BTreeMap::new()),
            leases: Mutex::new(Leases::default()),
            wake: Condvar::new(),
        });
        let renewing = Arc::clone(&shared);
        let renewer = std::thread::Builder::new()
            .name("weft-host-leases".to_owned())
            .spawn(move || renewing.renew())
            .ok();
        Self { shared, renewer }
    }

    /// The adapter, once the daemon says it serves host processes (the fact `process.host`).
    ///
    /// # Errors
    ///
    /// `NotServed` with the operation `process.host` when the daemon withholds the fact;
    /// `Unavailable` when it does not answer.
    pub fn connect(config: HostWorkloadsConfig) -> Result<Self, WorkloadError> {
        match HostProcessClient::new(config.socket.clone()).serves_host_processes() {
            Ok(true) => Ok(Self::new(config)),
            Ok(false) => Err(not_served("process.host")),
            Err(error) => Err(shared(&error)),
        }
    }

    fn config(&self) -> &HostWorkloadsConfig {
        &self.shared.config
    }

    fn entries(&self) -> MutexGuard<'_, BTreeMap<WorkloadKey, Entry>> {
        lock(&self.shared.entries)
    }

    /// What substrate's host processes cannot keep, refused by its field before anything runs:
    /// an isolation other than `None` (or none named), an image, a host user other than the
    /// daemon's, a privileged prestart step, a stop rule the adapter cannot keep ([`check_stop`]).
    ///
    /// # Errors
    ///
    /// `Invalid` for a spec that fails [`WorkloadSpec::check`]; `NotServed` with the field.
    pub fn check(&self, spec: &WorkloadSpec) -> Result<(), WorkloadError> {
        spec.check()?;
        if spec.isolation != Some(IsolationLevel::None) {
            return Err(not_served("isolation"));
        }
        // A host process runs no image (story:node-workloads-by-isolation).
        if spec.image.is_some() {
            return Err(not_served("image"));
        }
        if spec
            .run_as
            .as_deref()
            .is_some_and(|user| user != self.config().user)
        {
            return Err(not_served("run_as"));
        }
        if spec.prestart.iter().any(|step| step.privileged) {
            return Err(not_served("prestart.privileged"));
        }
        // The open-file limit must be set before the program runs, and substrate's start takes
        // none (`story:slot-node-single-rules`, decision A).
        if spec.limits.open_files.is_some() {
            return Err(not_served("limits.open_files"));
        }
        check_stop(&spec.stop)
    }

    /// Writes the ceilings and the CPU share of `spec` into the record's cgroup `cgroup`, beneath
    /// the delegated root (`story:slot-node-single-rules`, decision A): `cpu.max` from
    /// `cpu_millis` (a quota of `cpu_millis × 100` µs in each period of [`CPU_PERIOD_US`]),
    /// `memory.max` from `memory_mib` in bytes, `cpu.weight` from the priority
    /// ([`crate::node::CpuPriority::weight`]). Each file only when the spec names its value. The
    /// process runs from its start until the write without them.
    ///
    /// # Errors
    ///
    /// The file that could not be written, with what the file system said.
    fn confine(&self, cgroup: &str, spec: &WorkloadSpec) -> Result<(), String> {
        let dir = self.config().cgroup_root.join(cgroup);
        let mut files = Vec::new();
        if let Some(millis) = spec.limits.cpu_millis {
            files.push((
                "cpu.max",
                format!("{} {CPU_PERIOD_US}", millis.saturating_mul(100)),
            ));
        }
        if let Some(mib) = spec.limits.memory_mib {
            files.push(("memory.max", mib.saturating_mul(1024 * 1024).to_string()));
        }
        if let Some(priority) = spec.priority {
            files.push(("cpu.weight", priority.weight().to_string()));
        }
        for (file, value) in files {
            let path = dir.join(file);
            std::fs::write(&path, format!("{value}\n"))
                .map_err(|error| format!("{}: {error}", path.display()))?;
        }
        Ok(())
    }

    fn observation(&self, key: &WorkloadKey) -> Result<Observation, WorkloadError> {
        self.entries()
            .get(key)
            .map(Entry::observation)
            .ok_or_else(|| WorkloadError::UnknownWorkload(key.clone()))
    }

    /// The start request of the command (`step` none) or of a prestart step of `spec`.
    fn request(
        &self,
        key: &WorkloadKey,
        generation: u32,
        step: Option<usize>,
        argv: &[String],
        spec: &WorkloadSpec,
    ) -> StartRequest {
        let config = self.config();
        let (name, reason) = match step {
            Some(step) => (
                format!("{key}#{generation}.prestart-{step}"),
                format!("weft workload {key}, prestart step {step}"),
            ),
            None => (
                format!("{key}#{generation}"),
                format!("weft workload {key}"),
            ),
        };
        StartRequest {
            argv: argv.to_vec(),
            cwd: spec
                .working_dir
                .clone()
                .unwrap_or_else(|| config.working_dir.clone()),
            env: spec.env.clone(),
            owner: Owner {
                session: config.session.clone(),
                name,
            },
            reason,
            lease: config.lease,
            timeout: step.map(|_| config.prestart_timeout),
        }
    }

    /// Runs one host process to its end: its exit, `None` for an end without one.
    fn run_to_end(&self, request: &StartRequest) -> Result<Option<ProcessExit>, HostProcessError> {
        let mut record = self.shared.client.start(request)?;
        let id = record.id.clone();
        self.shared.hold(&id);
        let deadline = Instant::now() + self.config().prestart_timeout + self.config().stop_wait;
        loop {
            if record.state == RecordState::Ended {
                self.shared.release(&id);
                return Ok(exit_of(&record));
            }
            if Instant::now() > deadline {
                self.shared.release(&id);
                let _ = self.shared.client.stop(&id);
                return Err(HostProcessError::Unavailable(format!(
                    "the host process {id} did not end within {:?}",
                    self.config().prestart_timeout
                )));
            }
            std::thread::sleep(self.config().poll);
            record = match self.shared.client.get(&id) {
                Ok(record) => record,
                Err(error) if not_found(&error) => {
                    self.shared.release(&id);
                    return Ok(None);
                }
                Err(error) => return Err(error),
            };
        }
    }

    fn failed(&self, key: &WorkloadKey, generation: u32, failure: StartFailure) {
        if let Some(entry) = self
            .entries()
            .get_mut(key)
            .filter(|entry| entry.generation == generation)
        {
            entry.state = WorkloadState::Failed;
            entry.failure = Some(failure);
            entry.record = None;
        }
    }

    /// Runs the prestart steps of `key`'s spec, each to its end, then starts its command. A step
    /// that ends otherwise than with code 0, or a program that cannot be executed, ends the start
    /// in `failed`.
    ///
    /// # Errors
    ///
    /// A refusal of the first request, when nothing ran.
    fn launch(&self, key: &WorkloadKey) -> Result<(), WorkloadError> {
        let (spec, generation) = {
            let mut entries = self.entries();
            let entry = entries
                .get_mut(key)
                .ok_or_else(|| WorkloadError::UnknownWorkload(key.clone()))?;
            entry.generation += 1;
            entry.state = WorkloadState::Starting;
            entry.record = None;
            entry.stopped = None;
            entry.failure = None;
            (entry.spec.clone(), entry.generation)
        };
        let spawn_failed = |error: &HostProcessError| error.code() == Some("process.spawn-failed");
        let mut ran = false;
        for (step, prestart) in spec.prestart.iter().enumerate() {
            let request = self.request(key, generation, Some(step), &prestart.argv, &spec);
            match self.run_to_end(&request) {
                Ok(Some(ProcessExit::Code(0))) => ran = true,
                Ok(exit) => {
                    let exit = exit.unwrap_or(ProcessExit::Signal);
                    self.failed(key, generation, StartFailure::Prestart { step, exit });
                    return Ok(());
                }
                Err(error) if !ran && !spawn_failed(&error) => return Err(shared(&error)),
                Err(error) => {
                    let reason = format!("prestart step {step}: {error}");
                    self.failed(key, generation, StartFailure::Command { reason });
                    return Ok(());
                }
            }
        }
        let request = self.request(key, generation, None, &spec.argv, &spec);
        match self.shared.client.start(&request) {
            Ok(record) => {
                self.shared.hold(&record.id);
                let current = Current {
                    id: record.id.clone(),
                    cgroup: record.cgroup_name(),
                };
                if let Err(reason) = self.confine(&current.cgroup, &spec) {
                    // A ceiling the start named cannot be held: the command does not run on
                    // without it (default deny).
                    self.shared.release(&record.id);
                    let _ = self.shared.client.stop(&record.id);
                    let reason = format!("the limits of the record's cgroup: {reason}");
                    self.failed(key, generation, StartFailure::Command { reason });
                    return Ok(());
                }
                let mut entries = self.entries();
                if let Some(entry) = entries
                    .get_mut(key)
                    .filter(|entry| entry.generation == generation)
                {
                    entry.state = match record.state {
                        RecordState::Starting => WorkloadState::Starting,
                        _ => WorkloadState::Running,
                    };
                    entry.record = Some(current);
                }
                Ok(())
            }
            Err(error) if !ran && !spawn_failed(&error) => Err(shared(&error)),
            Err(error) => {
                let reason = error.to_string();
                self.failed(key, generation, StartFailure::Command { reason });
                Ok(())
            }
        }
    }

    /// A start again by the restart rule or by [`Workloads::restart`]: no answer keeps the
    /// workload `restarting`, to try again at the next observe; another refusal fails it.
    fn relaunch(&self, key: &WorkloadKey) -> Result<(), WorkloadError> {
        match self.launch(key) {
            Ok(()) => Ok(()),
            Err(error @ WorkloadError::Shared(Refusal::Unavailable { .. })) => {
                if let Some(entry) = self.entries().get_mut(key) {
                    entry.state = WorkloadState::Restarting;
                    entry.restart_answered = true;
                    entry.restart_at = Instant::now();
                }
                Err(error)
            }
            Err(error) => {
                if let Some(entry) = self.entries().get_mut(key) {
                    entry.state = WorkloadState::Failed;
                    entry.failure = Some(StartFailure::Command {
                        reason: error.to_string(),
                    });
                }
                Ok(())
            }
        }
    }

    /// What the record `record` of `key` (read now) says about the workload.
    fn apply(&self, key: &WorkloadKey, record: &ProcessRecord) {
        let refused = self.shared.refused(&record.id);
        let mut entries = self.entries();
        let Some(entry) = entries.get_mut(key) else {
            return;
        };
        if entry.record.as_ref().map(|current| current.id.as_str()) != Some(record.id.as_str()) {
            return;
        }
        match record.state {
            RecordState::Starting if !refused => entry.state = WorkloadState::Starting,
            RecordState::Running | RecordState::Stopping if !refused => {
                entry.state = WorkloadState::Running;
            }
            _ => {
                // Ended, or the daemon refused its lease and ends it: an end the adapter did
                // not order.
                self.shared.release(&record.id);
                let exit = exit_of(record).unwrap_or(ProcessExit::Signal);
                entry.last_exit = Some(exit);
                entry.record = None;
                let rule = entry.spec.restart.clone();
                if rule.restarts_after(exit) {
                    entry.restarting(rule.delay, true);
                } else {
                    entry.state = WorkloadState::Exited;
                }
            }
        }
    }

    /// The processes of the record's cgroup `cgroup` (its `cgroup.procs`), the root of the tree
    /// first; none when the cgroup is gone.
    fn members(&self, cgroup: &str) -> Result<Vec<u32>, WorkloadError> {
        let path = self.config().cgroup_root.join(cgroup).join("cgroup.procs");
        match std::fs::read_to_string(&path) {
            Ok(text) => Ok(root_first(
                text.lines()
                    .filter_map(|line| line.trim().parse().ok())
                    .collect(),
            )),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
            Err(error) => Err(WorkloadError::Shared(Refusal::Unavailable {
                detail: format!("{}: {error}", path.display()),
            })),
        }
    }

    /// Stops the record `current` with `rule` (`story:host-stop-grace`): the stop signal to the
    /// leader of its cgroup (kill `Mixed`) or to every process of it (kill `Group`), the leader the
    /// first of [`Self::members`]; then it reads the record until it ends, at most the rule's
    /// grace. A record that ended so ended within the grace and gets no substrate stop. Else, or
    /// when no process of the cgroup got the signal, substrate's stop ends it
    /// ([`Self::stop_by_substrate`]).
    fn stop_record(&self, current: &Current, rule: &StopRule) -> Result<StopEnd, WorkloadError> {
        let id = current.id.as_str();
        // A cgroup that cannot be read gets no signal: substrate's stop still ends the record.
        let members = self.members(&current.cgroup).unwrap_or_default();
        let targets = match rule.kill {
            KillScope::Mixed => &members[..members.len().min(1)],
            KillScope::Group | KillScope::Main => &members[..],
        };
        // A process that ended since `cgroup.procs` was read cannot get the signal; the record's
        // own end says what happened.
        let signalled = targets
            .iter()
            .filter(|pid| send(**pid, STOP_SIGNAL).is_ok())
            .count();
        if signalled == 0 {
            return self.stop_by_substrate(id, None);
        }
        let deadline = Instant::now() + rule.grace;
        loop {
            match self.shared.client.get(id) {
                Ok(record) if record.state == RecordState::Ended => {
                    self.shared.release(id);
                    return Ok(StopEnd::WithinGrace);
                }
                Ok(_) => {}
                Err(error) if not_found(&error) => {
                    self.shared.release(id);
                    return Ok(StopEnd::WithinGrace);
                }
                // No answer now: the grace may be long; the next read or substrate's stop tells.
                Err(HostProcessError::Unavailable(_)) => {}
                Err(error) => return Err(shared(&error)),
            }
            let now = Instant::now();
            if now >= deadline {
                return self.stop_by_substrate(id, Some(rule.kill));
            }
            std::thread::sleep(self.config().poll.min(deadline - now));
        }
    }

    /// Sends substrate's stop for the record `id` (`SIGTERM` to every member, [`STOP_GRACE`], then
    /// `cgroup.kill`) and waits for its end, at most [`HostWorkloadsConfig::stop_wait`]. `past`
    /// names the rule's kill scope when the rule's own grace ran out before: a record the stop
    /// ends is then `Killed` with that scope.
    fn stop_by_substrate(
        &self,
        id: &str,
        past: Option<KillScope>,
    ) -> Result<StopEnd, WorkloadError> {
        let mut record = match self.shared.client.stop(id) {
            Ok(record) => record,
            Err(error) if not_found(&error) => {
                self.shared.release(id);
                return Ok(past.map_or(StopEnd::NotRunning, |_| StopEnd::WithinGrace));
            }
            Err(error) => return Err(shared(&error)),
        };
        let deadline = Instant::now() + self.config().stop_wait;
        while record.state != RecordState::Ended && Instant::now() < deadline {
            std::thread::sleep(self.config().poll);
            record = match self.shared.client.get(id) {
                Ok(record) => record,
                Err(error) if not_found(&error) => break,
                Err(error) => return Err(shared(&error)),
            };
        }
        self.shared.release(id);
        let ordered = record.state != RecordState::Ended || record.ended_by == Some(EndedBy::Stop);
        Ok(match (past, record.state, record.ended_by, &record.exit) {
            // The rule's grace ran out: substrate's stop is its kill.
            (Some(scope), _, _, _) if ordered => StopEnd::Killed(scope),
            // It ended on its own as the grace ran out.
            (Some(_), _, _, _) => StopEnd::WithinGrace,
            (None, RecordState::Ended, Some(EndedBy::Stop), Some(RecordExit::Signal(signal)))
                if killed(signal) =>
            {
                StopEnd::Killed(KillScope::Group)
            }
            (None, RecordState::Ended, Some(EndedBy::Stop), _) => StopEnd::WithinGrace,
            (None, RecordState::Ended, _, _) => StopEnd::NotRunning,
            // Not ended within the wait: substrate kills the cgroup once its grace ran out.
            (None, _, _, _) => StopEnd::Killed(KillScope::Group),
        })
    }

    /// The command's record of `key` when the workload is starting or running.
    fn live(&self, key: &WorkloadKey) -> Result<Option<Current>, WorkloadError> {
        let entries = self.entries();
        let entry = entries
            .get(key)
            .ok_or_else(|| WorkloadError::UnknownWorkload(key.clone()))?;
        Ok(match entry.state {
            WorkloadState::Starting | WorkloadState::Running => entry.record.clone(),
            _ => None,
        })
    }
}

impl Workloads for HostWorkloads {
    fn start(&self, key: &WorkloadKey, spec: &WorkloadSpec) -> Result<Observation, WorkloadError> {
        self.check(spec)?;
        spec.prepare_volumes().map_err(|error| {
            WorkloadError::Shared(Refusal::Invalid {
                field: "volumes".to_owned(),
                reason: error.to_string(),
            })
        })?;
        let previous = {
            let mut entries = self.entries();
            let active = entries.get(key).is_some_and(|entry| {
                matches!(
                    entry.state,
                    WorkloadState::Starting | WorkloadState::Running | WorkloadState::Restarting
                )
            });
            if active {
                drop(entries);
                return self.observe(key);
            }
            let previous = entries.remove(key);
            entries.insert(
                key.clone(),
                Entry {
                    spec: spec.clone(),
                    generation: previous.as_ref().map_or(0, |entry| entry.generation),
                    record: None,
                    state: WorkloadState::Starting,
                    last_exit: previous.as_ref().and_then(|entry| entry.last_exit),
                    restarts: 0,
                    stopped: None,
                    failure: None,
                    restart_at: Instant::now(),
                    restart_answered: false,
                },
            );
            previous
        };
        if let Err(error) = self.launch(key) {
            let mut entries = self.entries();
            entries.remove(key);
            if let Some(previous) = previous {
                entries.insert(key.clone(), previous);
            }
            return Err(error);
        }
        self.observation(key)
    }

    fn stop(&self, key: &WorkloadKey, rule: &StopRule) -> Result<Observation, WorkloadError> {
        check_stop(rule)?;
        let end = match self.live(key)? {
            Some(current) => self.stop_record(&current, rule)?,
            None => StopEnd::NotRunning,
        };
        let mut entries = self.entries();
        let entry = entries
            .get_mut(key)
            .ok_or_else(|| WorkloadError::UnknownWorkload(key.clone()))?;
        entry.state = WorkloadState::Stopped;
        entry.stopped = Some(end);
        entry.record = None;
        Ok(entry.observation())
    }

    fn restart(&self, key: &WorkloadKey) -> Result<Observation, WorkloadError> {
        if let Some(current) = self.live(key)? {
            let rule = self
                .entries()
                .get(key)
                .map(|entry| entry.spec.stop)
                .unwrap_or_default();
            check_stop(&rule)?;
            self.stop_record(&current, &rule)?;
        }
        let mut entries = self.entries();
        let entry = entries
            .get_mut(key)
            .ok_or_else(|| WorkloadError::UnknownWorkload(key.clone()))?;
        entry.restarting(Duration::ZERO, true);
        Ok(entry.observation())
    }

    fn observe(&self, key: &WorkloadKey) -> Result<Observation, WorkloadError> {
        let (state, current) = {
            let mut entries = self.entries();
            let entry = entries
                .get_mut(key)
                .ok_or_else(|| WorkloadError::UnknownWorkload(key.clone()))?;
            if entry.state == WorkloadState::Restarting && !entry.restart_answered {
                entry.restart_answered = true;
                return Ok(entry.observation());
            }
            (entry.state, entry.record.clone())
        };
        match (state, current) {
            (WorkloadState::Restarting, _) => {
                let due = self
                    .entries()
                    .get(key)
                    .is_some_and(|entry| Instant::now() >= entry.restart_at);
                if due {
                    self.relaunch(key)?;
                }
            }
            (WorkloadState::Starting | WorkloadState::Running, Some(current)) => {
                match self.shared.client.get(&current.id) {
                    Ok(record) => self.apply(key, &record),
                    Err(error) if not_found(&error) => {
                        self.shared.release(&current.id);
                        if let Some(entry) = self.entries().get_mut(key) {
                            entry.state = WorkloadState::Unknown;
                            entry.record = None;
                        }
                    }
                    Err(error) => return Err(shared(&error)),
                }
            }
            _ => {}
        }
        self.observation(key)
    }

    fn processes(&self, key: &WorkloadKey) -> Result<Vec<u32>, WorkloadError> {
        match self.live(key)? {
            Some(current) => self.members(&current.cgroup),
            None => Ok(Vec::new()),
        }
    }

    /// Sends the signal `name` to the leader of the command's cgroup, the first of
    /// [`Workloads::processes`] (`story:slot-node-single-rules`): a process of the daemon's uid,
    /// which is this agent's, so no right beyond its own is needed. Nothing is started again.
    fn signal(&self, key: &WorkloadKey, name: &str) -> Result<Observation, WorkloadError> {
        let invalid = |reason: String| {
            WorkloadError::Shared(Refusal::Invalid {
                field: "signal".to_owned(),
                reason,
            })
        };
        if crate::node::signal_number(name).is_none() {
            return Err(invalid(format!("no signal {name}")));
        }
        let leader = self
            .processes(key)?
            .first()
            .copied()
            .ok_or_else(|| invalid(format!("the command of {key} does not run")))?;
        send(leader, name)?;
        self.observation(key)
    }
}
