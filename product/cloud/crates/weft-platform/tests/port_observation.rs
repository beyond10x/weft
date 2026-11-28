//! The ports of a process tree, read from `/proc` (`story:slot-node-network`, acceptance 2): the
//! test's own process is the tree. Its listeners bind `127.0.0.1` (and `0.0.0.0` for the wider
//! bind) at a free port, its socket and FIFO are made in a directory of this test run under
//! `CARGO_TARGET_TMPDIR`, kept short so a socket path stays within the 108 bytes of `sun_path`.
//! Nothing connects anywhere.

use std::net::TcpListener;
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};

use weft_platform::ports::{observe, process_tree, Bind, PlannedPort, PortReport, PortState};

/// A new, empty directory of this test process, under `CARGO_TARGET_TMPDIR`.
fn dir() -> PathBuf {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "p{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::SeqCst)
    ));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).expect("the directory is made");
    path
}

/// A FIFO made at `path` with the host's `mkfifo`.
fn mkfifo(path: &Path) {
    let status = Command::new("mkfifo")
        .arg(path)
        .status()
        .expect("mkfifo runs");
    assert!(status.success(), "mkfifo {}: {status}", path.display());
}

fn text(path: &Path) -> String {
    path.to_str().expect("a UTF-8 path").to_owned()
}

fn report(name: &str, state: PortState) -> PortReport {
    PortReport {
        name: name.to_owned(),
        state,
    }
}

/// A TCP listener on `127.0.0.1` at a free port, a unix listener and a FIFO opened for reading
/// (and writing, so the open does not wait for a writer), all held by this process: each planned
/// port is reported observed, the TCP port with its address, the socket and the FIFO with their
/// paths.
#[test]
fn a_tcp_listener_a_unix_listener_and_an_open_fifo_of_this_process_are_observed() {
    let dir = dir();
    let tcp = TcpListener::bind("127.0.0.1:0").expect("a loopback listener binds");
    let port = tcp.local_addr().expect("an address").port();
    let socket = dir.join("s.sock");
    let _unix = UnixListener::bind(&socket).expect("a unix listener binds");
    let fifo = dir.join("j.fifo");
    mkfifo(&fifo);
    let _held = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&fifo)
        .expect("the FIFO opens");

    let reports = observe(
        &process_tree(std::process::id()),
        &[
            PlannedPort::tcp("web", port, Bind::Loopback),
            PlannedPort::unix("jobs", &socket),
            PlannedPort::fifo("jobserver", &fifo),
        ],
    );

    assert_eq!(
        reports,
        vec![
            report(
                "web",
                PortState::Observed {
                    address: format!("127.0.0.1:{port}")
                }
            ),
            report(
                "jobs",
                PortState::Observed {
                    address: text(&socket)
                }
            ),
            report(
                "jobserver",
                PortState::Observed {
                    address: text(&fifo)
                }
            ),
        ]
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// The same kind of TCP port, planned `loopback` but bound on `0.0.0.0`, is reported `BindWider`
/// with the address it listens on.
#[test]
fn a_loopback_port_bound_on_every_address_is_reported_bind_wider() {
    let tcp = TcpListener::bind("0.0.0.0:0").expect("a listener binds");
    let port = tcp.local_addr().expect("an address").port();

    let reports = observe(
        &process_tree(std::process::id()),
        &[PlannedPort::tcp("web", port, Bind::Loopback)],
    );

    assert_eq!(
        reports,
        vec![report(
            "web",
            PortState::BindWider {
                address: format!("0.0.0.0:{port}")
            }
        )]
    );
}

/// Planned ports nobody serves are each reported `PortNotObserved`: a socket path nobody listens
/// on, a FIFO no process holds open, and a TCP port this process does not listen on (one it bound
/// and closed again).
#[test]
fn planned_ports_nobody_serves_are_reported_not_observed() {
    let dir = dir();
    let fifo = dir.join("j.fifo");
    mkfifo(&fifo);
    let port = TcpListener::bind("127.0.0.1:0")
        .and_then(|listener| listener.local_addr())
        .expect("a free port")
        .port();

    let reports = observe(
        &process_tree(std::process::id()),
        &[
            PlannedPort::unix("jobs", dir.join("nobody.sock")),
            PlannedPort::fifo("jobserver", &fifo),
            PlannedPort::tcp("web", port, Bind::All),
        ],
    );

    assert_eq!(
        reports,
        vec![
            report("jobs", PortState::PortNotObserved),
            report("jobserver", PortState::PortNotObserved),
            report("web", PortState::PortNotObserved),
        ]
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// The tree of a process holds its children: a child this test starts is in the tree of the
/// test's process, after the root.
#[test]
fn the_process_tree_of_a_process_holds_its_children() {
    let mut child = Command::new("sleep")
        .arg("30")
        .spawn()
        .expect("sleep starts");
    let tree = process_tree(std::process::id());
    let _ = child.kill();
    let _ = child.wait();
    assert_eq!(tree.first(), Some(&std::process::id()), "{tree:?}");
    assert!(tree.contains(&child.id()), "{} not in {tree:?}", child.id());
}
