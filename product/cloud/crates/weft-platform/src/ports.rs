//! The ports a process workload serves, observed on its node (`story:slot-node-network`): which
//! TCP addresses, unix sockets and FIFOs the processes of one instance hold, read from `/proc`.
//!
//! A process run with isolation `None` binds its own port, makes its own socket and FIFO in the
//! host's namespaces; weft moves no byte and enforces nothing. The node only looks: once the
//! process runs, each planned port ([`PlannedPort`]) is reported observed with its address or
//! path, wider than planned, or not observed ([`PortState`]).

use std::collections::HashSet;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::os::unix::fs::{FileTypeExt, MetadataExt};
use std::path::{Path, PathBuf};

/// The address a TCP port is planned on (`weft.workloads.PortBind`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Bind {
    /// The loopback addresses only.
    Loopback,
    /// Every address of the host.
    All,
}

/// What a planned port is.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum PortKind {
    /// A TCP port the process listens on.
    Tcp { port: u16, bind: Bind },
    /// A unix socket the process listens on, at its path.
    Unix { path: PathBuf },
    /// A FIFO at its path that a process of the instance holds open.
    Fifo { path: PathBuf },
}

/// One port a workload serves (`weft.workloads.ServedPort`), as its instance plans it: paths
/// with the node's deployer written in.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct PlannedPort {
    pub name: String,
    pub kind: PortKind,
}

impl PlannedPort {
    pub fn tcp(name: impl Into<String>, port: u16, bind: Bind) -> Self {
        Self {
            name: name.into(),
            kind: PortKind::Tcp { port, bind },
        }
    }

    pub fn unix(name: impl Into<String>, path: impl Into<PathBuf>) -> Self {
        Self {
            name: name.into(),
            kind: PortKind::Unix { path: path.into() },
        }
    }

    pub fn fifo(name: impl Into<String>, path: impl Into<PathBuf>) -> Self {
        Self {
            name: name.into(),
            kind: PortKind::Fifo { path: path.into() },
        }
    }
}

/// What the node found of one planned port (`weft.workloads.PortObservationOutcome`).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum PortState {
    /// Served as planned: the TCP address (`127.0.0.1:7411`, `[::1]:7411`) or the path.
    Observed { address: String },
    /// A TCP port planned `loopback` that the process listens on at this other address: reported,
    /// the process is not stopped.
    BindWider { address: String },
    /// Nothing of the instance serves it.
    PortNotObserved,
}

/// One planned port and what was found of it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct PortReport {
    pub name: String,
    pub state: PortState,
}

/// `root` and every process descended from it, `root` first, then by depth: the parent of each
/// process is the fourth field of `/proc/<pid>/stat`. A process that ends while the tree is read
/// is left out.
pub fn process_tree(root: u32) -> Vec<u32> {
    let mut parents: Vec<(u32, u32)> = Vec::new();
    if let Ok(entries) = std::fs::read_dir("/proc") {
        for entry in entries.flatten() {
            let Some(pid) = entry
                .file_name()
                .to_str()
                .and_then(|name| name.parse().ok())
            else {
                continue;
            };
            if let Some(parent) = parent_of(pid) {
                parents.push((pid, parent));
            }
        }
    }
    let mut tree = vec![root];
    let mut next = 0;
    while let Some(&parent) = tree.get(next) {
        next += 1;
        let mut children: Vec<u32> = parents
            .iter()
            .filter(|(pid, of)| *of == parent && !tree.contains(pid))
            .map(|(pid, _)| *pid)
            .collect();
        children.sort_unstable();
        tree.extend(children);
    }
    tree
}

/// The parent of `pid`: the field after the command's closing parenthesis and its state.
fn parent_of(pid: u32) -> Option<u32> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let after = &stat[stat.rfind(')')? + 1..];
    after.split_whitespace().nth(1)?.parse().ok()
}

/// Each port of `planned`, in its order, as the processes `pids` serve it now:
///
/// - a TCP port: a socket in state LISTEN of `/proc/<pid>/net/tcp` or `tcp6` (the network
///   namespace of the first process) on that port whose inode a descriptor of one of `pids` holds;
///   observed at its address, or `BindWider` when it is planned `loopback` and one such address
///   is not a loopback address;
/// - a unix port: a socket of `/proc/<pid>/net/unix` flagged `__SO_ACCEPTCON` (listening), bound
///   to the path, whose inode a descriptor of one of `pids` holds;
/// - a FIFO port: the path is a FIFO, and a descriptor of one of `pids` is that FIFO (same device
///   and inode).
///
/// Anything else is `PortNotObserved`; so is every port when `pids` is empty or `/proc` cannot be
/// read.
pub fn observe(pids: &[u32], planned: &[PlannedPort]) -> Vec<PortReport> {
    let held = Held::of(pids);
    let tcp = pids
        .first()
        .map(|pid| tcp_listeners(*pid))
        .unwrap_or_default();
    let unix = pids
        .first()
        .map(|pid| unix_listeners(*pid))
        .unwrap_or_default();
    planned
        .iter()
        .map(|port| PortReport {
            name: port.name.clone(),
            state: match &port.kind {
                PortKind::Tcp { port, bind } => tcp_state(&held, &tcp, *port, *bind),
                PortKind::Unix { path } => unix_state(&held, &unix, path),
                PortKind::Fifo { path } => fifo_state(&held, path),
            },
        })
        .collect()
}

/// What the descriptors of a process tree hold: the inodes of its sockets, and the device and
/// inode of every other file they name.
#[derive(Default)]
struct Held {
    sockets: HashSet<u64>,
    files: HashSet<(u64, u64)>,
}

impl Held {
    fn of(pids: &[u32]) -> Self {
        let mut held = Self::default();
        for pid in pids {
            let Ok(descriptors) = std::fs::read_dir(format!("/proc/{pid}/fd")) else {
                continue;
            };
            for descriptor in descriptors.flatten() {
                let path = descriptor.path();
                let Ok(target) = std::fs::read_link(&path) else {
                    continue;
                };
                let socket = target
                    .to_str()
                    .and_then(|text| text.strip_prefix("socket:["))
                    .and_then(|rest| rest.strip_suffix(']'))
                    .and_then(|inode| inode.parse().ok());
                if let Some(inode) = socket {
                    held.sockets.insert(inode);
                } else if let Ok(found) = std::fs::metadata(&path) {
                    held.files.insert((found.dev(), found.ino()));
                }
            }
        }
        held
    }
}

/// A listening TCP socket: its address and port and its inode.
struct TcpListener {
    ip: IpAddr,
    port: u16,
    inode: u64,
}

/// The state code of a listening TCP socket in `/proc/net/tcp`.
const LISTEN: &str = "0A";

/// The listening TCP sockets of the network namespace of `pid`.
fn tcp_listeners(pid: u32) -> Vec<TcpListener> {
    let mut found = Vec::new();
    for table in ["tcp", "tcp6"] {
        let Ok(text) = std::fs::read_to_string(format!("/proc/{pid}/net/{table}")) else {
            continue;
        };
        for line in text.lines().skip(1) {
            let fields: Vec<&str> = line.split_whitespace().collect();
            if fields.get(3) != Some(&LISTEN) {
                continue;
            }
            let (Some(local), Some(inode)) = (fields.get(1), fields.get(9)) else {
                continue;
            };
            let Some((address, port)) = local.split_once(':') else {
                continue;
            };
            let (Some(ip), Ok(port), Ok(inode)) =
                (ip_of(address), u16::from_str_radix(port, 16), inode.parse())
            else {
                continue;
            };
            found.push(TcpListener { ip, port, inode });
        }
    }
    found
}

/// The address of `/proc/net/tcp` (8 hex digits) or `tcp6` (32): each group of 4 bytes in the
/// host's byte order.
fn ip_of(hex: &str) -> Option<IpAddr> {
    let mut bytes = Vec::with_capacity(16);
    for group in 0..hex.len() / 8 {
        let word = u32::from_str_radix(hex.get(group * 8..group * 8 + 8)?, 16).ok()?;
        bytes.extend_from_slice(&word.to_ne_bytes());
    }
    match bytes.len() {
        4 => Some(IpAddr::V4(Ipv4Addr::new(
            bytes[0], bytes[1], bytes[2], bytes[3],
        ))),
        16 => <[u8; 16]>::try_from(bytes)
            .ok()
            .map(|octets| IpAddr::V6(Ipv6Addr::from(octets))),
        _ => None,
    }
}

/// Whether `ip` is a loopback address, an IPv4 one mapped into IPv6 included.
fn loopback(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => ip.is_loopback(),
        IpAddr::V6(ip) => {
            ip.is_loopback() || ip.to_ipv4_mapped().is_some_and(|ip| ip.is_loopback())
        }
    }
}

fn tcp_state(held: &Held, listeners: &[TcpListener], port: u16, bind: Bind) -> PortState {
    let mut addresses: Vec<IpAddr> = listeners
        .iter()
        .filter(|listener| listener.port == port && held.sockets.contains(&listener.inode))
        .map(|listener| listener.ip)
        .collect();
    addresses.sort();
    addresses.dedup();
    let text = |ip: IpAddr| SocketAddr::new(ip, port).to_string();
    if bind == Bind::Loopback {
        if let Some(wider) = addresses.iter().find(|ip| !loopback(**ip)) {
            return PortState::BindWider {
                address: text(*wider),
            };
        }
    }
    addresses
        .first()
        .map_or(PortState::PortNotObserved, |ip| PortState::Observed {
            address: text(*ip),
        })
}

/// The flag of a listening unix socket in `/proc/net/unix` (`__SO_ACCEPTCON`).
const ACCEPTING: u32 = 0x0001_0000;

/// The listening unix sockets bound to a path in the network namespace of `pid`: path and inode.
fn unix_listeners(pid: u32) -> Vec<(PathBuf, u64)> {
    let Ok(text) = std::fs::read_to_string(format!("/proc/{pid}/net/unix")) else {
        return Vec::new();
    };
    text.lines()
        .skip(1)
        .filter_map(|line| {
            let fields: Vec<&str> = line.split_whitespace().collect();
            let flags = u32::from_str_radix(fields.get(3)?, 16).ok()?;
            let inode = fields.get(6)?.parse().ok()?;
            let path = fields.get(7)?;
            (flags & ACCEPTING != 0 && path.starts_with('/')).then(|| (PathBuf::from(path), inode))
        })
        .collect()
}

fn unix_state(held: &Held, listeners: &[(PathBuf, u64)], path: &Path) -> PortState {
    if listeners
        .iter()
        .any(|(bound, inode)| bound == path && held.sockets.contains(inode))
    {
        PortState::Observed {
            address: path.display().to_string(),
        }
    } else {
        PortState::PortNotObserved
    }
}

fn fifo_state(held: &Held, path: &Path) -> PortState {
    match std::fs::metadata(path) {
        Ok(found)
            if found.file_type().is_fifo() && held.files.contains(&(found.dev(), found.ino())) =>
        {
            PortState::Observed {
                address: path.display().to_string(),
            }
        }
        _ => PortState::PortNotObserved,
    }
}
