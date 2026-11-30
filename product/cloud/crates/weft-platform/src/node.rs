//! The node-layer ports of the first build (cloudspec's [`docs/platform-ports.md`](https://github.com/beyond10x/cloudspec/blob/2ed72c2866bbd165da2de75250b2bfcb340a96ae/docs/platform-ports.md) § 5): N1 [`Exec`], one
//! confined process that runs to its end, N2 [`NodeFacts`], what the node observes about
//! itself, and N3 [`Workloads`], long-lived supervised workloads, served for isolation `None` by
//! [`crate::local::workloads::HostWorkloads`] on substrate's host processes, and in memory by the
//! stub of [`crate::local::stub`]; and N6 [`Images`], an artifact's bytes to a root filesystem,
//! served for kind `Snippet` by [`crate::local::images::LocalImages`]
//! (`story:ports-node-images-local`). All are synchronous: `weft-agent` is a
//! blocking program, and an adapter that needs a runtime keeps its own.

use std::collections::BTreeMap;
use std::fmt;
use std::path::PathBuf;
use std::time::Duration;

use crate::Refusal;

/// A host file bound read-only into the exec at `mount`: a program or a configuration file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostFile {
    pub host_path: PathBuf,
    pub mount: String,
}

impl HostFile {
    pub fn new(host_path: impl Into<PathBuf>, mount: impl Into<String>) -> Self {
        Self {
            host_path: host_path.into(),
            mount: mount.into(),
        }
    }
}

/// The bounds of one exec. Substrate takes no default for any of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub timeout: Duration,
    pub cpu_time: Duration,
    pub memory_bytes: u64,
    pub processes: u32,
    pub output_bytes: u64,
}

impl Limits {
    /// The longest `timeout` and `cpu_time` the exec port accepts: substrate's
    /// `MAX_EXEC_DURATION`, 24 hours. A case of weft-platform's tests holds the two equal and
    /// runs an exec with it; a longer one is refused `Invalid`.
    pub const LONGEST: Duration = Duration::from_secs(24 * 60 * 60);
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            timeout: Duration::from_secs(20),
            cpu_time: Duration::from_secs(10),
            memory_bytes: 256 * 1024 * 1024,
            processes: 64,
            output_bytes: 1024 * 1024,
        }
    }
}

/// One process of an instance: its command line, its environment and the host files it reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Process {
    pub argv: Vec<String>,
    pub env: BTreeMap<String, String>,
    pub files: Vec<HostFile>,
    pub limits: Limits,
}

impl Process {
    pub fn new<I, S>(argv: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        Self {
            argv: argv.into_iter().map(Into::into).collect(),
            env: BTreeMap::new(),
            files: Vec::new(),
            limits: Limits::default(),
        }
    }

    pub fn env(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.env.insert(name.into(), value.into());
        self
    }

    pub fn file(mut self, file: HostFile) -> Self {
        self.files.push(file);
        self
    }

    pub fn limits(mut self, limits: Limits) -> Self {
        self.limits = limits;
        self
    }
}

/// The state of an exec, in lifecycle order: `accepted`, `running`, then one of the ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ExecState {
    Accepted,
    Running,
    Exited,
    Cancelled,
    Expired,
    Unknown,
}

impl ExecState {
    /// The exec has ended: `exited`, `cancelled` or `expired`. `unknown` is not an end.
    pub const fn terminal(self) -> bool {
        matches!(self, Self::Exited | Self::Cancelled | Self::Expired)
    }
}

/// The end of an exec that reached `exited`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Exited {
    /// The exit code; absent when a signal ended the process.
    pub code: Option<u8>,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    /// The place kept less than the process wrote (`output_bytes`).
    pub truncated: bool,
}

/// The class of a refusal of the place (`{class, code, message, retriable}`,
/// cloudspec's [`docs/platform-ports.md`](https://github.com/beyond10x/cloudspec/blob/2ed72c2866bbd165da2de75250b2bfcb340a96ae/docs/platform-ports.md) § 3.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RefusalClass {
    Refused,
    Conflict,
    Unserved,
    Exhausted,
    Failed,
}

/// The refusals of [`Exec::run`] (cloudspec's [`docs/platform-ports.md`](https://github.com/beyond10x/cloudspec/blob/2ed72c2866bbd165da2de75250b2bfcb340a96ae/docs/platform-ports.md) § 5 N1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExecError {
    /// The process has no command.
    EmptyCommand,
    /// A host file has no path in UTF-8.
    HostPath(PathBuf),
    /// The exec ended in a state other than `exited` (`cancelled`, `expired`).
    Ended {
        state: ExecState,
        refusal: Option<String>,
    },
    /// No `exited` within the exec's timeout and a grace.
    NoExit(Duration),
    /// The place refused the request with its own code, such as `exec.sandbox-unavailable`,
    /// carried as the place states it (cloudspec's [`docs/platform-ports.md`](https://github.com/beyond10x/cloudspec/blob/2ed72c2866bbd165da2de75250b2bfcb340a96ae/docs/platform-ports.md) § 3.4).
    Refused {
        class: RefusalClass,
        code: String,
        message: String,
        /// The place says the same request may succeed later.
        retriable: bool,
    },
    /// A refusal every port shares: the place did not answer (`Unavailable`), or an input broke
    /// a bound it states (`Invalid`).
    Shared(Refusal),
}

impl fmt::Display for ExecError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyCommand => write!(f, "the process has no command"),
            Self::HostPath(path) => write!(f, "the host file {} has no UTF-8 path", path.display()),
            Self::Ended { state, refusal } => {
                write!(f, "the exec ended {state:?}, not exited")?;
                match refusal {
                    Some(refusal) => write!(f, ": {refusal}"),
                    None => Ok(()),
                }
            }
            Self::NoExit(after) => write!(f, "no exec.exited after {after:?}"),
            Self::Refused {
                class,
                code,
                message,
                retriable,
            } => {
                let again = if *retriable { ", retriable" } else { "" };
                write!(f, "refused {code} ({class:?}{again}): {message}")
            }
            Self::Shared(refusal) => write!(f, "{refusal}"),
        }
    }
}

impl std::error::Error for ExecError {}

impl From<Refusal> for ExecError {
    fn from(refusal: Refusal) -> Self {
        Self::Shared(refusal)
    }
}

/// N1 `exec`: one confined process that runs to its end.
pub trait Exec {
    /// Runs `process` as one exec of the place and returns its end once the place reports it
    /// `exited`. `on_state` gets each state the place records for the exec, in their order, once
    /// per change; `accepted` comes first. `on_state` runs on the caller's thread and may call
    /// the same adapter again. One call is one operation of the place: a start that is not
    /// answered is refused `Unavailable`, never started again.
    ///
    /// # Errors
    ///
    /// The refusals of [`ExecError`].
    fn run(
        &self,
        process: &Process,
        on_state: &mut dyn FnMut(ExecState),
    ) -> Result<Exited, ExecError>;
}

/// An isolation level of the specification (`weft.shared.IsolationLevel`), weakest first. `None`:
/// no sandbox, the workload runs on the host as its host user (`weft.workloads.RunAs`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum IsolationLevel {
    None,
    ProcessSandbox,
    Container,
    UserKernel,
    MicroVm,
}

impl IsolationLevel {
    /// The variant's name in the specification.
    pub const fn name(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::ProcessSandbox => "ProcessSandbox",
            Self::Container => "Container",
            Self::UserKernel => "UserKernel",
            Self::MicroVm => "MicroVm",
        }
    }

    /// The variant the specification names `name`.
    pub fn from_name(name: &str) -> Option<Self> {
        [
            Self::None,
            Self::ProcessSandbox,
            Self::Container,
            Self::UserKernel,
            Self::MicroVm,
        ]
        .into_iter()
        .find(|level| level.name() == name)
    }
}

/// An amount of one resource class the node offers (`weft.shared.ResourceAmount`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Capacity {
    pub resource_class: String,
    pub amount: u64,
}

/// What the node proves about the confinement of its processes (`weft.shared.IsolationFacts`).
/// A fact the place withholds is `None`, never `false`.
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(
    clippy::struct_field_names,
    reason = "the names are the fields of weft.shared.IsolationFacts"
)]
pub struct Isolation {
    pub levels: Vec<IsolationLevel>,
    pub cgroups_delegated: Option<bool>,
    pub egress_denied: Option<bool>,
    pub kvm_present: Option<bool>,
    pub gpu_passthrough: Option<bool>,
}

/// The user the node deploys for (`weft.nodes.Deployer`, `story:slot-node-host-paths`): its
/// name, home and runtime directory on the node. A workload that runs as `deployer` runs as this
/// user, and its `${home}` and `${runtime_dir}` are these directories.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Deployer {
    pub user: String,
    pub home: PathBuf,
    pub runtime_dir: PathBuf,
}

impl Deployer {
    /// The user this process runs as, from its environment: `USER` (or `LOGNAME`), `HOME` and
    /// `XDG_RUNTIME_DIR`, each absolute where a path; `None` when one is missing.
    pub fn of_this_process() -> Option<Self> {
        let var = |name: &str| std::env::var(name).ok().filter(|value| !value.is_empty());
        let path = |name: &str| {
            var(name)
                .map(PathBuf::from)
                .filter(|path| path.is_absolute())
        };
        Some(Self {
            user: var("USER").or_else(|| var("LOGNAME"))?,
            home: path("HOME")?,
            runtime_dir: path("XDG_RUNTIME_DIR")?,
        })
    }
}

/// One concrete unit the node observed (`weft.inventory.Device`, `story:node-gpu-facts`): the
/// fields `weft.inventory.ReportDevice` takes from the node. `class_name` is one of the device
/// classes of the specification (`gpu`, `gpu-slice`, `accelerator`, `interconnect`); the readers
/// of [`crate::local::gpu`] answer `gpu`. A value the host does not give is `None`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    pub class_name: String,
    /// The identifier the node reads from the hardware: a GPU UUID, or a PCI address.
    pub hardware_id: String,
    pub vendor: String,
    pub model: String,
    pub memory_bytes: Option<u64>,
    pub driver_version: Option<String>,
}

/// What the node observed about itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Facts {
    pub capacity: Vec<Capacity>,
    pub isolation: Isolation,
    /// The user the node deploys for, beside its capacity; absent: none, and a workload that runs
    /// as `deployer` gets no instance on it.
    pub deployer: Option<Deployer>,
    /// The devices the node observed (`story:node-gpu-facts`), each reported with
    /// `weft.inventory.ReportDevice`; empty on a host with none.
    pub devices: Vec<Device>,
}

/// N2 `node-facts`: what the node observes about itself. Reads only.
pub trait NodeFacts {
    /// The node's capacity and isolation facts, observed now.
    ///
    /// # Errors
    ///
    /// [`Refusal::Unavailable`]: the place did not answer.
    fn observe(&self) -> Result<Facts, Refusal>;
}

/// The key of one workload on the node: the assignment that holds it and the name of the process
/// in the instance's `processes` (`weft.node.LocalProcess`: `assignment_id`, `process`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WorkloadKey {
    pub assignment: String,
    pub process: String,
}

impl WorkloadKey {
    pub fn new(assignment: impl Into<String>, process: impl Into<String>) -> Self {
        Self {
            assignment: assignment.into(),
            process: process.into(),
        }
    }
}

impl fmt::Display for WorkloadKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.assignment, self.process)
    }
}

/// How a process ended on its own: with an exit code, or by a signal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProcessExit {
    Code(u8),
    Signal,
}

/// What a stop reaches (`weft.workloads.KillScope`): `Main` the main process only, `Group` every
/// process the workload started (the specification's default), `Mixed` the stop signal to the
/// main process and the kill to all of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum KillScope {
    Main,
    #[default]
    Group,
    Mixed,
}

/// How a process is stopped (`weft.workloads.Stop`): the stop signal, then the kill of `kill`
/// once `grace` passed without an end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct StopRule {
    pub grace: Duration,
    pub kill: KillScope,
}

impl StopRule {
    /// The grace of a workload that names none: systemd's `DefaultTimeoutStopSec`, 90 seconds.
    pub const DEFAULT_GRACE: Duration = Duration::from_secs(90);

    pub const fn new(grace: Duration, kill: KillScope) -> Self {
        Self { grace, kill }
    }
}

impl Default for StopRule {
    fn default() -> Self {
        Self::new(Self::DEFAULT_GRACE, KillScope::Group)
    }
}

/// Whether a process is started again after it ended (`weft.workloads.RestartMode`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum RestartMode {
    #[default]
    Never,
    OnFailure,
    Always,
}

/// The restart rule of a workload (`weft.workloads.ProcessRestart`): the policy, the wait before
/// the start again, and the exit codes after which the process stays down. An adapter applies it
/// to the exits of the command; a caller that decides restarts itself (`weft-agent`, which reports
/// each with `weft.node.RestartProcess`) passes the default, `Never`, and calls
/// [`Workloads::restart`].
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct RestartRule {
    pub policy: RestartMode,
    pub delay: Duration,
    pub keep_down_on_exit: Vec<u8>,
}

impl RestartRule {
    pub const fn new(policy: RestartMode, delay: Duration) -> Self {
        Self {
            policy,
            delay,
            keep_down_on_exit: Vec::new(),
        }
    }

    pub fn keep_down_on_exit(mut self, codes: impl IntoIterator<Item = u8>) -> Self {
        self.keep_down_on_exit.extend(codes);
        self
    }

    /// The process is started again after `exit`: never under `Never`, nor after a code in
    /// `keep_down_on_exit`; under `OnFailure` after any end but code 0; under `Always` after
    /// every end.
    pub fn restarts_after(&self, exit: ProcessExit) -> bool {
        let kept_down =
            matches!(exit, ProcessExit::Code(code) if self.keep_down_on_exit.contains(&code));
        if kept_down {
            return false;
        }
        match self.policy {
            RestartMode::Never => false,
            RestartMode::OnFailure => exit != ProcessExit::Code(0),
            RestartMode::Always => true,
        }
    }
}

/// A command run before the command of the workload, in list order
/// (`weft.workloads.PrestartStep`). `privileged` runs it with the host's full rights, not as the
/// workload's user; an adapter that cannot refuses the start `NotServed` with the operation
/// `prestart.privileged`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct PrestartStep {
    pub argv: Vec<String>,
    pub privileged: bool,
}

impl PrestartStep {
    pub fn new<I, S>(argv: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        Self {
            argv: argv.into_iter().map(Into::into).collect(),
            privileged: false,
        }
    }

    pub const fn privileged(mut self, privileged: bool) -> Self {
        self.privileged = privileged;
        self
    }
}

/// A host directory of a workload (`weft.workloads.HostPathMount`, `story:slot-node-host-paths`):
/// the directory `host_path` of the node, seen by the workload at `mount` (its own path for a
/// process with no sandbox, `mount: same`), written by it when `writable` (`rw`).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct HostVolume {
    pub host_path: PathBuf,
    pub mount: PathBuf,
    pub writable: bool,
}

/// Why a host directory failed its check before a start: the path and what was found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostPathError {
    pub path: PathBuf,
    pub reason: String,
}

impl fmt::Display for HostPathError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "the host path {}: {}", self.path.display(), self.reason)
    }
}

impl std::error::Error for HostPathError {}

impl HostVolume {
    pub fn new(host_path: impl Into<PathBuf>, mount: impl Into<PathBuf>, writable: bool) -> Self {
        Self {
            host_path: host_path.into(),
            mount: mount.into(),
            writable,
        }
    }

    /// Checks the directory on this node before a start, with this process's own rights: it is an
    /// absolute path of a directory, made (with its parents) when it is missing and `writable`; its
    /// entries can be read; and under `writable` a file can be made in it (a probe file, removed
    /// again).
    ///
    /// # Errors
    ///
    /// The first check that fails, naming the path.
    pub fn prepare(&self) -> Result<(), HostPathError> {
        let path = &self.host_path;
        let fail = |reason: String| {
            Err(HostPathError {
                path: path.clone(),
                reason,
            })
        };
        if !path.is_absolute() {
            return fail("not an absolute path".to_owned());
        }
        match std::fs::metadata(path) {
            Ok(found) if found.is_dir() => {}
            Ok(_) => return fail("not a directory".to_owned()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                if !self.writable {
                    return fail("does not exist".to_owned());
                }
                if let Err(error) = std::fs::create_dir_all(path) {
                    return fail(format!("cannot be made: {error}"));
                }
            }
            Err(error) => return fail(format!("cannot be read: {error}")),
        }
        if let Err(error) = std::fs::read_dir(path) {
            return fail(format!("cannot be read: {error}"));
        }
        if self.writable {
            let probe = path.join(format!(".weft-write-check-{}", std::process::id()));
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&probe)
            {
                Ok(_) => {
                    let _ = std::fs::remove_file(&probe);
                }
                Err(error) => return fail(format!("cannot be written: {error}")),
            }
        }
        Ok(())
    }
}

/// The ceilings a host enforces on a long-lived workload (`weft.workloads.Limits`,
/// `story:slot-node-single-rules`), beside its claims: `cpu_millis` (1000 is one core),
/// `memory_mib`, and `open_files`, the file descriptors it may hold open. Each absent: no ceiling.
/// An adapter that cannot set one refuses the start `NotServed` with the field
/// `limits.<name>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct ProcessLimits {
    pub cpu_millis: Option<u64>,
    pub memory_mib: Option<u64>,
    pub open_files: Option<u64>,
}

/// The share of the CPU a workload gets while the host is busy (`weft.workloads.CpuPriority`):
/// `Background` yields, `Interactive` goes first. No ceiling.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CpuPriority {
    Background,
    Normal,
    Interactive,
}

impl CpuPriority {
    /// The cgroup v2 `cpu.weight` of the priority: 20, 100 (the kernel's default) and 200.
    pub const fn weight(self) -> u32 {
        match self {
            Self::Background => 20,
            Self::Normal => 100,
            Self::Interactive => 200,
        }
    }

    /// The variant the specification names `name`.
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "Background" => Some(Self::Background),
            "Normal" => Some(Self::Normal),
            "Interactive" => Some(Self::Interactive),
            _ => None,
        }
    }
}

/// The signals a workload may be sent by name, without the `SIG` prefix ([`Workloads::signal`]),
/// with their numbers on Linux.
pub const SIGNALS: [(&str, i32); 8] = [
    ("HUP", 1),
    ("INT", 2),
    ("QUIT", 3),
    ("KILL", 9),
    ("USR1", 10),
    ("USR2", 12),
    ("TERM", 15),
    ("WINCH", 28),
];

/// The number of the signal named `name` (`HUP` or `SIGHUP`), from [`SIGNALS`].
pub fn signal_number(name: &str) -> Option<i32> {
    let bare = name.strip_prefix("SIG").unwrap_or(name);
    SIGNALS
        .iter()
        .find(|(known, _)| *known == bare)
        .map(|(_, number)| *number)
}

/// One long-lived workload: its command line, environment, working directory and host user, the
/// host directories it uses, the prestart steps run before each start of the command, how it is
/// stopped and whether the place starts it again after an exit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkloadSpec {
    pub argv: Vec<String>,
    pub env: BTreeMap<String, String>,
    /// The isolation the workload is placed at (its instance's `minimum_isolation`); absent: not
    /// named. An adapter that runs only some levels refuses any other, and one not named,
    /// `NotServed` with the field `isolation` (default deny).
    pub isolation: Option<IsolationLevel>,
    /// The image the workload runs from, named by its artifact digest (`sha256:<hex>`): set for a
    /// workload of package kind `Image` from its instance's `artifact_digest`
    /// (`story:node-workloads-by-isolation`); absent for any other package kind. An adapter that
    /// runs no image refuses a spec that names one `NotServed` with the field `image`.
    pub image: Option<String>,
    /// The root filesystem the node's `images` port prepared for [`WorkloadSpec::image`]
    /// ([`Images::prepare`], or [`Images::observe`] of a digest the node holds present;
    /// `story:node-image-records`); absent when nothing was prepared.
    pub root: Option<RootRef>,
    /// Absent: the place's default.
    pub working_dir: Option<PathBuf>,
    /// The host user the command runs as (`weft.workloads.RunAs`); absent: the place's own.
    pub run_as: Option<String>,
    /// The host directories, in the workload's order; the caller checks each before the start
    /// ([`WorkloadSpec::prepare_volumes`]).
    pub volumes: Vec<HostVolume>,
    pub prestart: Vec<PrestartStep>,
    pub stop: StopRule,
    pub restart: RestartRule,
    /// The ceilings (`story:slot-node-single-rules`); none by default.
    pub limits: ProcessLimits,
    /// The CPU share; absent: the place's default.
    pub priority: Option<CpuPriority>,
}

impl WorkloadSpec {
    pub fn new<I, S>(argv: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        Self {
            argv: argv.into_iter().map(Into::into).collect(),
            env: BTreeMap::new(),
            isolation: None,
            image: None,
            root: None,
            working_dir: None,
            run_as: None,
            volumes: Vec::new(),
            prestart: Vec::new(),
            stop: StopRule::default(),
            restart: RestartRule::default(),
            limits: ProcessLimits {
                cpu_millis: None,
                memory_mib: None,
                open_files: None,
            },
            priority: None,
        }
    }

    pub fn env(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.env.insert(name.into(), value.into());
        self
    }

    pub const fn limits(mut self, limits: ProcessLimits) -> Self {
        self.limits = limits;
        self
    }

    pub const fn priority(mut self, priority: CpuPriority) -> Self {
        self.priority = Some(priority);
        self
    }

    pub const fn isolation(mut self, level: IsolationLevel) -> Self {
        self.isolation = Some(level);
        self
    }

    /// The spec with its image named by `digest`, the artifact digest of the image.
    pub fn image(mut self, digest: impl Into<String>) -> Self {
        self.image = Some(digest.into());
        self
    }

    /// The spec with `root`, the root filesystem the `images` port prepared for its image.
    #[must_use]
    pub fn root(mut self, root: RootRef) -> Self {
        self.root = Some(root);
        self
    }

    pub fn working_dir(mut self, dir: impl Into<PathBuf>) -> Self {
        self.working_dir = Some(dir.into());
        self
    }

    pub fn run_as(mut self, user: impl Into<String>) -> Self {
        self.run_as = Some(user.into());
        self
    }

    pub fn prestart(mut self, step: PrestartStep) -> Self {
        self.prestart.push(step);
        self
    }

    pub fn volume(mut self, volume: HostVolume) -> Self {
        self.volumes.push(volume);
        self
    }

    /// Checks every host directory in order ([`HostVolume::prepare`]): a missing `writable` one
    /// is made.
    ///
    /// # Errors
    ///
    /// The first directory that fails its check, with its path.
    pub fn prepare_volumes(&self) -> Result<(), HostPathError> {
        self.volumes.iter().try_for_each(HostVolume::prepare)
    }

    pub const fn stop(mut self, stop: StopRule) -> Self {
        self.stop = stop;
        self
    }

    pub fn restart(mut self, restart: RestartRule) -> Self {
        self.restart = restart;
        self
    }

    /// The bounds every adapter checks before it runs anything: a command, and a command in
    /// each prestart step.
    ///
    /// # Errors
    ///
    /// [`Refusal::Invalid`] on the field `argv` or `prestart[<n>].argv`.
    pub fn check(&self) -> Result<(), WorkloadError> {
        let empty = |field: String| {
            Err(WorkloadError::Shared(Refusal::Invalid {
                field,
                reason: "no command".to_owned(),
            }))
        };
        if self.argv.is_empty() {
            return empty("argv".to_owned());
        }
        match self.prestart.iter().position(|step| step.argv.is_empty()) {
            Some(step) => empty(format!("prestart[{step}].argv")),
            None => Ok(()),
        }
    }
}

/// The state of a workload. `starting`: accepted, the prestart steps or the command are being
/// started; `running`; `exited`: the command ended on its own and stays down; `restarting`: it
/// ended or a restart was asked, and it starts again; `failed`: a start that did not reach
/// `running`; `stopped`: ended by a stop; `unknown`: the place lost track of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WorkloadState {
    Starting,
    Running,
    Exited,
    Restarting,
    Failed,
    Stopped,
    Unknown,
}

/// Why a start did not reach `running`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum StartFailure {
    /// Prestart step `step` (from 0) ended with `exit` other than code 0; the later steps and the
    /// command did not run.
    Prestart { step: usize, exit: ProcessExit },
    /// The command did not start (no such program, a user that does not exist).
    Command { reason: String },
}

/// How a stop ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StopEnd {
    /// The process ended within the grace.
    WithinGrace,
    /// The grace ran out and the kill reached this scope.
    Killed(KillScope),
    /// No process ran: it had exited, failed or been stopped, or waited for a restart.
    NotRunning,
}

/// What the place observed about a workload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Observation {
    pub state: WorkloadState,
    /// The last end of the command on its own, kept across restarts and stops.
    pub last_exit: Option<ProcessExit>,
    /// The starts again since the first start: by the restart rule or by [`Workloads::restart`].
    pub restarts: u32,
    /// The end of the last stop; present in state `stopped`.
    pub stopped: Option<StopEnd>,
    /// Present in state `failed`.
    pub failure: Option<StartFailure>,
}

/// The refusals of [`Workloads`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkloadError {
    /// The place holds no workload under this key.
    UnknownWorkload(WorkloadKey),
    /// A refusal every port shares: the place did not answer (`Unavailable`), an operation or a
    /// field it does not serve (`NotServed`, such as `prestart.privileged`), or an input that
    /// breaks a bound it states (`Invalid`).
    Shared(Refusal),
}

impl fmt::Display for WorkloadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownWorkload(key) => write!(f, "no workload {key}"),
            Self::Shared(refusal) => write!(f, "{refusal}"),
        }
    }
}

impl std::error::Error for WorkloadError {}

impl From<Refusal> for WorkloadError {
    fn from(refusal: Refusal) -> Self {
        Self::Shared(refusal)
    }
}

/// N3 `workloads`: long-lived supervised workloads on the node, each under its [`WorkloadKey`].
/// Each call is one operation of the place and answers the workload's observation after it.
pub trait Workloads {
    /// Starts the workload: the prestart steps in list order, then the command. A second start
    /// of a key that is starting, running or restarting answers its observation and starts
    /// nothing; a start of a key that exited, failed or was stopped starts it anew with `spec`.
    ///
    /// # Errors
    ///
    /// [`WorkloadError::Shared`]: `Invalid` for a spec that fails [`WorkloadSpec::check`],
    /// `NotServed` for a field the place cannot run, `Unavailable`.
    fn start(&self, key: &WorkloadKey, spec: &WorkloadSpec) -> Result<Observation, WorkloadError>;

    /// Stops the workload with `rule`: the stop signal, the kill of its scope after the grace. A
    /// workload that waits for a restart stays down. The call answers once the workload ended,
    /// so it may take the whole grace: a caller that tends other workloads calls it off its loop.
    ///
    /// # Errors
    ///
    /// [`WorkloadError::UnknownWorkload`], [`WorkloadError::Shared`] (`Unavailable`).
    fn stop(&self, key: &WorkloadKey, rule: &StopRule) -> Result<Observation, WorkloadError>;

    /// Starts the workload again with its spec, stopping a running command first with the
    /// spec's stop rule; the prestart steps run again.
    ///
    /// # Errors
    ///
    /// [`WorkloadError::UnknownWorkload`], [`WorkloadError::Shared`] (`Unavailable`).
    fn restart(&self, key: &WorkloadKey) -> Result<Observation, WorkloadError>;

    /// The workload's state, observed now.
    ///
    /// # Errors
    ///
    /// [`WorkloadError::UnknownWorkload`], [`WorkloadError::Shared`] (`Unavailable`).
    fn observe(&self, key: &WorkloadKey) -> Result<Observation, WorkloadError>;

    /// The host process ids of the workload's command, the root of its process tree first
    /// (`story:slot-node-network`: the node reads the ports this tree serves). An adapter that
    /// cannot name them refuses `NotServed` with the operation `processes`, the default.
    ///
    /// # Errors
    ///
    /// [`WorkloadError::UnknownWorkload`], [`WorkloadError::Shared`] (`NotServed`,
    /// `Unavailable`).
    fn processes(&self, key: &WorkloadKey) -> Result<Vec<u32>, WorkloadError> {
        let _ = key;
        Err(WorkloadError::Shared(Refusal::NotServed {
            operation: "processes".to_owned(),
        }))
    }

    /// Sends the signal `name` (without the `SIG` prefix, as `weft.workloads.Upgrade.signal`
    /// names it: `HUP`, `USR2`) to the workload's running command, and starts nothing again
    /// (`story:slot-node-single-rules`: a new version of a workload whose `upgrade` is `Reload`).
    /// An adapter that cannot refuses `NotServed` with the operation `signal`, the default.
    ///
    /// # Errors
    ///
    /// [`WorkloadError::UnknownWorkload`], [`WorkloadError::Shared`] (`Invalid` on the field
    /// `signal` for a name not in [`SIGNALS`], or for a workload whose command does not run;
    /// `NotServed`, `Unavailable`).
    fn signal(&self, key: &WorkloadKey, name: &str) -> Result<Observation, WorkloadError> {
        let _ = (key, name);
        Err(WorkloadError::Shared(Refusal::NotServed {
            operation: "signal".to_owned(),
        }))
    }
}

/// The package kind `Snippet` of `weft.artifacts.ArtifactKind`: code run as the command of an
/// exec, in the empty workspace the place gives every exec.
pub const SNIPPET: &str = "Snippet";

/// The root filesystem an adapter of the `images` port prepared for one digest: a name the
/// adapter gives it and reads back in [`Images::release`]. Keyed by digest: the same digest gets
/// the same reference.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RootRef(pub String);

/// The refusals of the `images` port (cloudspec's `docs/platform-ports.md` § 5 N6), keyed by
/// digest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImageRefusal {
    /// The bytes the place holds for the digest have another digest; the node records it with
    /// `weft.workloads.RecordArtifactRejected`.
    DigestMismatch { digest: String, found: String },
    /// The adapter serves no artifact of this package kind (a variant name of
    /// `weft.artifacts.ArtifactKind`); the node records it with
    /// `weft.workloads.RecordArtifactRejected`.
    KindNotServed { kind: String },
    /// The place holds no bytes for the digest, or no root of that reference.
    NotFound,
    /// The place did not answer; the same request may succeed later.
    Unavailable { detail: String },
}

impl ImageRefusal {
    /// The refusal's name, as the port names it: what the node writes into the `reason` of
    /// `weft.workloads.RecordArtifactRejected`.
    pub const fn name(&self) -> &'static str {
        match self {
            Self::DigestMismatch { .. } => "DigestMismatch",
            Self::KindNotServed { .. } => "KindNotServed",
            Self::NotFound => "NotFound",
            Self::Unavailable { .. } => "Unavailable",
        }
    }

    /// The refusal says the artifact can never start on this node: `DigestMismatch` and
    /// `KindNotServed`. `NotFound` and `Unavailable` may change.
    pub const fn rejects(&self) -> bool {
        matches!(
            self,
            Self::DigestMismatch { .. } | Self::KindNotServed { .. }
        )
    }
}

impl fmt::Display for ImageRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DigestMismatch { digest, found } => {
                write!(
                    f,
                    "DigestMismatch: the bytes of {digest} have the digest {found}"
                )
            }
            Self::KindNotServed { kind } => write!(f, "KindNotServed: kind {kind}"),
            Self::NotFound => f.write_str("NotFound"),
            Self::Unavailable { detail } => write!(f, "Unavailable: {detail}"),
        }
    }
}

impl std::error::Error for ImageRefusal {}

/// N6 `images`: an artifact's bytes to a root filesystem. The bytes come from the cloud port
/// `objects` (C5) and their digest is checked on the node. An adapter names the package kinds it
/// serves and refuses any other `KindNotServed`. Every operation is keyed by digest: a repeat
/// answers the first outcome.
pub trait Images {
    /// Prepares the root filesystem of the artifact `digest` (`sha256:<hex>`) of package kind
    /// `kind` (a variant name of `weft.artifacts.ArtifactKind`).
    ///
    /// # Errors
    ///
    /// [`ImageRefusal::KindNotServed`] for a kind the adapter does not serve,
    /// [`ImageRefusal::NotFound`] for a digest whose bytes the place does not hold,
    /// [`ImageRefusal::DigestMismatch`] for bytes of another digest,
    /// [`ImageRefusal::Unavailable`].
    fn prepare(&self, digest: &str, kind: &str) -> Result<RootRef, ImageRefusal>;

    /// Releases the root filesystem `root`.
    ///
    /// # Errors
    ///
    /// [`ImageRefusal::NotFound`] for a root the adapter does not hold,
    /// [`ImageRefusal::Unavailable`].
    fn release(&self, root: &RootRef) -> Result<(), ImageRefusal>;

    /// The root filesystem the adapter holds for `digest`; none before a `prepare` and after its
    /// `release`.
    ///
    /// # Errors
    ///
    /// [`ImageRefusal::Unavailable`].
    fn observe(&self, digest: &str) -> Result<Option<RootRef>, ImageRefusal>;
}
