//! A stand-in for substrate's host-process routes (`/v1/processes`, bundle `substrate-wire/0.30.0`,
//! ADR 0036) on a Unix socket in a directory of its own, removed on drop: the test step starts no
//! `substrate-daemon`. Its answers are the bundle's vectors (`host_process/*.json`, the expected
//! response bodies of `vectors/http/process-start.json`, `process-stop.json`,
//! `process-lease-renew.json`, `process-logs-get.json` and
//! `process-start-unserved-without-delegated-cgroup.json`) with the fields of each record put in.
//!
//! Each started record gets a cgroup directory `substrate-hp_<id>` under [`FakeProcesses::cgroup_root`]
//! with a `cgroup.procs` file listing [`FakeProcesses::pids`], as the daemon's host-process driver
//! names a record's cgroup beneath its delegated root. A record runs until a hook ends it: a
//! program named with [`FakeProcesses::ends_at_once`] ends as it starts, [`FakeProcesses::exit`]
//! ends a record on its own, a stop ends it by the stop, and a lease not renewed in time ends it by
//! `lease-expiry` at the next request. This file is also a module of weft-testkit's test binary
//! (`#[path]`), so it uses only `std` and `serde_json`.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

const START: &str = include_str!("host_process/process-start.json");
const STOP: &str = include_str!("host_process/process-stop.json");
const RENEW: &str = include_str!("host_process/process-lease-renew.json");
const LOGS: &str = include_str!("host_process/process-logs-get.json");
const UNSERVED: &str =
    include_str!("host_process/process-start-unserved-without-delegated-cgroup.json");

/// One request the stand-in received.
#[derive(Debug, Clone)]
pub struct Request {
    pub method: String,
    /// The path with its query.
    pub target: String,
    pub body: Value,
}

/// One record of the stand-in, as a test reads it.
#[derive(Debug, Clone)]
pub struct Record {
    pub id: String,
    /// The `input` of its start.
    pub input: Value,
    /// `starting`, `running`, `stopping` or `ended`.
    pub state: String,
    pub ended_by: Option<String>,
    pub exit: Option<Value>,
    /// The time from its start or its previous renewal to each renewal that was granted.
    pub renewals: Vec<Duration>,
    /// Renewals refused.
    pub refused_renewals: u32,
}

impl Record {
    pub fn argv(&self) -> Vec<String> {
        self.input["argv"]
            .as_array()
            .map(|argv| {
                argv.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default()
    }
}

struct Held {
    record: Record,
    ttl: Duration,
    renewed: Instant,
}

#[derive(Default)]
struct State {
    requests: Vec<Request>,
    records: Vec<Held>,
    ends_at_once: BTreeMap<String, u8>,
    pids: Vec<u32>,
    refuse_renewals: bool,
    unserved: bool,
}

impl State {
    /// Ends every live record whose lease ran out, by `lease-expiry`.
    fn sweep(&mut self) {
        let now = Instant::now();
        for held in &mut self.records {
            if held.record.state != "ended" && now.duration_since(held.renewed) > held.ttl {
                end(
                    &mut held.record,
                    "lease-expiry",
                    json!({"signal": "SIGTERM"}),
                );
            }
        }
    }
}

fn end(record: &mut Record, by: &str, exit: Value) {
    record.state = "ended".to_owned();
    record.ended_by = Some(by.to_owned());
    record.exit = Some(exit);
}

/// The stand-in: its socket, its cgroup root and what it holds.
pub struct FakeProcesses {
    dir: PathBuf,
    socket: PathBuf,
    cgroup_root: PathBuf,
    state: Arc<Mutex<State>>,
}

impl Drop for FakeProcesses {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// A new directory with a short unique name under the runtime directory (`XDG_RUNTIME_DIR`), else
/// the temporary directory: a Unix socket path holds at most 107 bytes.
fn short_dir() -> PathBuf {
    use std::os::unix::fs::DirBuilderExt;
    use std::sync::atomic::{AtomicU32, Ordering};

    static COUNTER: AtomicU32 = AtomicU32::new(0);
    let base = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|dir| dir.is_absolute() && dir.is_dir())
        .unwrap_or_else(std::env::temp_dir);
    loop {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.subsec_nanos())
            .unwrap_or(0);
        let dir = base.join(format!(
            "hp-{}-{}-{nanos:x}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::SeqCst)
        ));
        match std::fs::DirBuilder::new().mode(0o700).create(&dir) {
            Ok(()) => return dir,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => panic!("cannot create {}: {error}", dir.display()),
        }
    }
}

fn vector(text: &str) -> Value {
    serde_json::from_str(text).expect("a vector body is JSON")
}

impl FakeProcesses {
    /// Binds the socket and serves it on a thread of its own. Every record's cgroup lists no
    /// process until [`FakeProcesses::pids`] says otherwise: a stop signals the processes of the
    /// cgroup, and a test names only processes it started for that.
    pub fn start() -> Self {
        let dir = short_dir();
        let socket = dir.join("s.sock");
        let cgroup_root = dir.join("cg");
        std::fs::create_dir_all(&cgroup_root).expect("the cgroup root is made");
        let state = Arc::new(Mutex::new(State::default()));
        let listener = UnixListener::bind(&socket)
            .unwrap_or_else(|error| panic!("the stand-in binds {}: {error}", socket.display()));
        let shared = Arc::clone(&state);
        let root = cgroup_root.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else { continue };
                serve(stream, &shared, &root);
            }
        });
        Self {
            dir,
            socket,
            cgroup_root,
            state,
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn socket(&self) -> &Path {
        &self.socket
    }

    /// The delegated cgroup root the records' cgroups are made under.
    pub fn cgroup_root(&self) -> &Path {
        &self.cgroup_root
    }

    /// Hook: a record whose program (`argv[0]`) is `program` ends as it starts, with `code`.
    pub fn ends_at_once(&self, program: &str, code: u8) {
        self.lock().ends_at_once.insert(program.to_owned(), code);
    }

    /// Hook: the `cgroup.procs` of every record started from now on lists `pids`, in this order.
    pub fn pids(&self, pids: &[u32]) {
        self.lock().pids = pids.to_vec();
    }

    /// Hook: record `index` (from 0, in start order) ends on its own with `code`.
    ///
    /// # Panics
    ///
    /// When there is no such record or it ended.
    pub fn exit(&self, index: usize, code: u8) {
        let mut state = self.lock();
        let held = state
            .records
            .get_mut(index)
            .unwrap_or_else(|| panic!("the stand-in holds no record {index}"));
        assert_ne!(held.record.state, "ended", "{:?}", held.record);
        end(&mut held.record, "exit", json!({"code": code}));
    }

    /// Hook: record `index` (from 0, in start order) ends on its own when `child` ends, with its
    /// code or its signal, unless the record ended before (by a stop). The handle answers how the
    /// child ended.
    pub fn ends_with(
        &self,
        index: usize,
        mut child: std::process::Child,
    ) -> std::thread::JoinHandle<std::process::ExitStatus> {
        use std::os::unix::process::ExitStatusExt;

        let state = Arc::clone(&self.state);
        std::thread::spawn(move || {
            let status = child.wait().expect("the child is waited for");
            let mut state = state.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(held) = state.records.get_mut(index) {
                if held.record.state != "ended" {
                    let exit = match (status.code(), status.signal()) {
                        (Some(code), _) => json!({"code": code}),
                        (None, Some(15)) => json!({"signal": "SIGTERM"}),
                        (None, signal) => json!({"signal": format!("{signal:?}")}),
                    };
                    end(&mut held.record, "exit", exit);
                }
            }
            status
        })
    }

    /// Hook: every renewal from now on is refused (`lease.expired`) and ends its record by
    /// `lease-expiry`, as the daemon ends a record whose lease ran out.
    pub fn refuse_renewals(&self) {
        self.lock().refuse_renewals = true;
    }

    /// Hook: the daemon serves no host process: `process.host` is withheld from its machine facts
    /// and every start is refused `process.host-unserved` (the bundle's vector).
    pub fn unserved(&self) {
        self.lock().unserved = true;
    }

    /// Every request, in order.
    pub fn requests(&self) -> Vec<Request> {
        self.lock().requests.clone()
    }

    /// Every record, in start order.
    pub fn records(&self) -> Vec<Record> {
        let mut state = self.lock();
        state.sweep();
        state
            .records
            .iter()
            .map(|held| held.record.clone())
            .collect()
    }

    /// The programs and arguments of the records, in start order.
    pub fn started(&self) -> Vec<Vec<String>> {
        self.records().iter().map(Record::argv).collect()
    }
}

/// Reads one request from `stream` and answers it.
fn serve(stream: UnixStream, state: &Mutex<State>, cgroup_root: &Path) {
    let mut reader = BufReader::new(stream);
    let mut first = String::new();
    let mut length = 0;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
            break;
        }
        if first.is_empty() {
            first = line.clone();
        }
        if let Some((name, value)) = line.split_once(':') {
            if name.eq_ignore_ascii_case("content-length") {
                length = value.trim().parse().unwrap_or(0);
            }
        }
    }
    let mut body = vec![0; length];
    let _ = reader.read_exact(&mut body);
    let mut words = first.split_whitespace();
    let method = words.next().unwrap_or("").to_owned();
    let target = words.next().unwrap_or("").to_owned();
    let body: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    let (status, answer) = {
        let mut state = state.lock().unwrap_or_else(PoisonError::into_inner);
        state.requests.push(Request {
            method: method.clone(),
            target: target.clone(),
            body: body.clone(),
        });
        state.sweep();
        answer(&mut state, cgroup_root, &method, &target, &body)
    };
    let text = answer.to_string();
    let mut stream = reader.into_inner();
    let _ = write!(
        stream,
        "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{text}",
        text.len()
    );
}

fn ok(result: Value) -> (u16, Value) {
    (
        200,
        json!({"api_version": "v1", "request_id": "req_fake", "result": result}),
    )
}

fn refused(status: u16, class: &str, code: &str) -> (u16, Value) {
    (
        status,
        json!({"api_version": "v1", "request_id": "req_fake", "error": {
            "class": class, "code": code, "message": format!("{code} (stand-in)"), "retriable": false}}),
    )
}

/// The record as the routes answer it: the vector's record with this record's fields.
fn resource(held: &Held, template: &Value) -> Value {
    let record = &held.record;
    let mut resource = template.clone();
    let input = &record.input;
    let mut names: Vec<&String> = input["env"]
        .as_object()
        .map(|env| env.keys().collect())
        .unwrap_or_default();
    names.sort();
    resource["id"] = json!(record.id);
    resource["argv"] = input["argv"].clone();
    resource["cwd"] = input["cwd"].clone();
    resource["env_names"] = json!(names);
    resource["owner"] = input["owner"].clone();
    resource["reason"] = input["reason"].clone();
    resource["lease"]["ttl_ms"] = input["lease"]["ttl_ms"].clone();
    resource["state"] = json!(record.state);
    if let Some(by) = &record.ended_by {
        resource["ended_by"] = json!(by);
        resource["lease"]["state"] = json!("expired");
    }
    if let Some(exit) = &record.exit {
        resource["exit"] = exit.clone();
    }
    resource
}

fn answer(
    state: &mut State,
    cgroup_root: &Path,
    method: &str,
    target: &str,
    body: &Value,
) -> (u16, Value) {
    let (path, _query) = target.split_once('?').unwrap_or((target, ""));
    let parts: Vec<&str> = path.trim_start_matches('/').split('/').collect();
    let template = vector(START)["result"].clone();
    match (method, parts.as_slice()) {
        ("GET", ["v1", "machine"]) => ok(json!({"driver": "host", "facts": {
            "process.host": !state.unserved, "exec.no-egress": true}})),
        ("POST", ["v1", "processes"]) => {
            if state.unserved {
                return (501, vector(UNSERVED));
            }
            let input = body["input"].clone();
            if body["op"].as_str().is_none_or(|op| op.len() < 16) {
                return refused(400, "refused", "request.schema-invalid");
            }
            if input["profile"] != "host" {
                return refused(422, "refused", "process.profile-required");
            }
            let ttl = input["lease"]["ttl_ms"].as_u64().unwrap_or(0);
            if !(1000..=86_400_000).contains(&ttl) {
                return refused(422, "refused", "process.lease-invalid");
            }
            let id = format!("proc_FAKE{:06}", state.records.len() + 1);
            let cgroup = cgroup_root.join(format!("substrate-hp_{id}"));
            std::fs::create_dir_all(&cgroup).expect("the record's cgroup is made");
            let procs: String = state.pids.iter().map(|pid| format!("{pid}\n")).collect();
            std::fs::write(cgroup.join("cgroup.procs"), procs).expect("cgroup.procs is written");
            let program = input["argv"][0].as_str().unwrap_or("").to_owned();
            let mut record = Record {
                id,
                input,
                state: "running".to_owned(),
                ended_by: None,
                exit: None,
                renewals: Vec::new(),
                refused_renewals: 0,
            };
            if let Some(code) = state.ends_at_once.get(&program) {
                end(&mut record, "exit", json!({"code": code}));
            }
            let held = Held {
                record,
                ttl: Duration::from_millis(ttl),
                renewed: Instant::now(),
            };
            // A start answers the record as it began: running.
            let mut answered = resource(&held, &template);
            answered["state"] = json!("running");
            if let Some(object) = answered.as_object_mut() {
                object.remove("exit");
                object.remove("ended_by");
            }
            answered["lease"]["state"] = json!("active");
            state.records.push(held);
            ok(answered)
        }
        ("GET", ["v1", "processes"]) => {
            let items: Vec<Value> = state
                .records
                .iter()
                .map(|held| resource(held, &template))
                .collect();
            ok(json!({"items": items, "observed_at": "2026-08-13T12:00:00Z"}))
        }
        (_, ["v1", "processes", id, rest @ ..]) => {
            let refuse = state.refuse_renewals;
            let Some(held) = state.records.iter_mut().find(|held| held.record.id == *id) else {
                return refused(404, "refused", "process.not-found");
            };
            match (method, rest) {
                ("GET", []) => ok(resource(held, &template)),
                ("GET", ["logs"]) => {
                    let mut logs = vector(LOGS)["result"].clone();
                    logs["process"] = json!(held.record.id);
                    ok(logs)
                }
                ("POST", ["stop"]) => {
                    let mut answered = resource(held, &vector(STOP)["result"]);
                    if held.record.state != "ended" {
                        answered["state"] = json!("stopping");
                        end(&mut held.record, "stop", json!({"signal": "SIGTERM"}));
                    }
                    ok(answered)
                }
                ("POST", ["lease", "renew"]) => {
                    if held.record.state == "ended" {
                        held.record.refused_renewals += 1;
                        return refused(409, "conflict", "lease.expired");
                    }
                    if refuse {
                        held.record.refused_renewals += 1;
                        end(
                            &mut held.record,
                            "lease-expiry",
                            json!({"signal": "SIGTERM"}),
                        );
                        return refused(409, "conflict", "lease.expired");
                    }
                    let now = Instant::now();
                    held.record.renewals.push(now.duration_since(held.renewed));
                    held.renewed = now;
                    if let Some(ttl) = body["input"]["ttl_ms"].as_u64() {
                        held.ttl = Duration::from_millis(ttl);
                    }
                    ok(resource(held, &vector(RENEW)["result"]))
                }
                _ => refused(404, "refused", "request.route-unknown"),
            }
        }
        _ => refused(404, "refused", "request.route-unknown"),
    }
}
