//! A client of substrate's host processes (ADR 0036, bundle `substrate-wire/0.30.0`): HTTP/1.1
//! over the `substrate-daemon`'s Unix socket, one connection per request. substrate serves these
//! routes only on its personal socket and only to a peer of its own uid; the processes run as that
//! uid, unconfined (`confinement: none`). The SDK has no host-process client yet; this one sits
//! behind the `workloads` port ([`super::workloads::HostWorkloads`]), so an SDK client can take its
//! place without a change to the port or the agent.
//!
//! Routes: `POST /v1/processes` ([`HostProcessClient::start`]), `GET /v1/processes`
//! ([`HostProcessClient::list`]), `GET /v1/processes/{id}` ([`HostProcessClient::get`]),
//! `GET /v1/processes/{id}/logs` ([`HostProcessClient::logs`]), `POST /v1/processes/{id}/stop`
//! ([`HostProcessClient::stop`]) and `POST /v1/processes/{id}/lease/renew`
//! ([`HostProcessClient::renew`]); and `GET /v1/machine` for the fact `process.host`
//! ([`HostProcessClient::serves_host_processes`]). `GET /v1/processes/{id}/events` is a WebSocket
//! upgrade and is not used: the adapter reads a record's state with `get`.
//!
//! Every refusal the bundle names for these operations is mapped to a weft [`Refusal`] by its code
//! ([`named_refusal`]); a code the bundle does not name is mapped by its class.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use serde_json::{json, Value};

use crate::node::RefusalClass;
use crate::Refusal;

/// The prefix of a record's cgroup beneath the daemon's delegated root: the cgroup of record
/// `<id>` is `substrate-hp_<id>` (substrate's host-process driver). A record that states its
/// `cgroup` is read from that instead.
pub const CGROUP_PREFIX: &str = "substrate-hp_";

/// substrate's stop: `SIGTERM` to every member of the cgroup, this grace, then `cgroup.kill`
/// (`PROCESS_STOP_GRACE_MS`).
pub const STOP_GRACE: Duration = Duration::from_secs(10);

/// The bounds of a lease's TTL (`process-lease`: 1 s to 24 h).
pub const LEASE_BOUNDS: (Duration, Duration) =
    (Duration::from_secs(1), Duration::from_secs(24 * 60 * 60));

/// The most bytes of an answer this client reads.
const ANSWER_LIMIT: u64 = 16 * 1024 * 1024;

/// The owner of a record: a label beneath the subject, never an identity. `name` is unique among
/// the subject's live records of the same `session`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Owner {
    pub session: String,
    pub name: String,
}

/// One host process to start (`process.start`). The profile is always `host`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartRequest {
    /// The program and its arguments, run directly, no shell.
    pub argv: Vec<String>,
    /// An absolute, canonical, existing directory.
    pub cwd: PathBuf,
    /// The complete environment: nothing of the daemon's own is inherited.
    pub env: BTreeMap<String, String>,
    pub owner: Owner,
    /// Why the process exists.
    pub reason: String,
    /// The lease's TTL: a record whose lease is not renewed within it is stopped by the daemon.
    pub lease: Duration,
    /// A wall-clock limit from the start, not renewable.
    pub timeout: Option<Duration>,
}

/// The state of a record.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RecordState {
    Starting,
    Running,
    Stopping,
    Ended,
}

/// How a record's main process ended: a code or the terminating signal (`SIGTERM`, ...).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum RecordExit {
    Code(u8),
    Signal(String),
}

/// What ended a record, the first cause recorded.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EndedBy {
    Exit,
    Stop,
    LeaseExpiry,
    Timeout,
    ExpiresAt,
    Vanished,
}

/// One host-process record as the daemon answers it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessRecord {
    pub id: String,
    pub state: RecordState,
    pub exit: Option<RecordExit>,
    pub ended_by: Option<EndedBy>,
    pub owner: Option<Owner>,
    /// The leader's pid, when the record states it (the bundle `0.30.0` does not).
    pub pid: Option<u32>,
    /// The cgroup's name beneath the delegated root, when the record states it.
    pub cgroup: Option<String>,
}

impl ProcessRecord {
    /// The name of the record's cgroup beneath the daemon's delegated root.
    pub fn cgroup_name(&self) -> String {
        self.cgroup
            .clone()
            .unwrap_or_else(|| format!("{CGROUP_PREFIX}{}", self.id))
    }
}

/// One retained line of a record's log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogLine {
    /// `stdout` or `stderr`.
    pub stream: String,
    pub text: String,
}

/// A bounded tail of a record's log, oldest line first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogTail {
    pub lines: Vec<LogLine>,
    /// What the log's bound discarded since the log was made.
    pub discarded_bytes: u64,
}

/// What a call of the client did not get.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostProcessError {
    /// The daemon answered a refusal with its code.
    Refused {
        status: u16,
        class: RefusalClass,
        code: String,
        message: String,
        retriable: bool,
    },
    /// The client refused the call before sending it: a record id that is not one.
    Invalid { field: String, reason: String },
    /// No answer, or an answer outside the contract.
    Unavailable(String),
}

impl HostProcessError {
    /// The daemon's code, when it answered a refusal.
    pub fn code(&self) -> Option<&str> {
        match self {
            Self::Refused { code, .. } => Some(code),
            _ => None,
        }
    }

    /// The refusal every port shares: by the code when the bundle names it ([`named_refusal`]),
    /// else by the class: `unserved` is `NotServed` with the code, `refused` is `Invalid` with
    /// the code, every other class `Unavailable`.
    pub fn refusal(&self) -> Refusal {
        match self {
            Self::Refused {
                class,
                code,
                message,
                ..
            } => named_refusal(code, message).unwrap_or_else(|| match class {
                RefusalClass::Unserved => Refusal::NotServed {
                    operation: code.clone(),
                },
                RefusalClass::Refused => Refusal::Invalid {
                    field: code.clone(),
                    reason: message.clone(),
                },
                _ => Refusal::Unavailable {
                    detail: format!("{code}: {message}"),
                },
            }),
            Self::Invalid { field, reason } => Refusal::Invalid {
                field: field.clone(),
                reason: reason.clone(),
            },
            Self::Unavailable(detail) => Refusal::Unavailable {
                detail: detail.clone(),
            },
        }
    }
}

impl std::fmt::Display for HostProcessError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Refused {
                status,
                code,
                message,
                ..
            } => write!(f, "refused {code} ({status}): {message}"),
            Self::Invalid { field, reason } => write!(f, "invalid {field}: {reason}"),
            Self::Unavailable(detail) => write!(f, "unavailable: {detail}"),
        }
    }
}

impl std::error::Error for HostProcessError {}

/// What a code of the bundle means to weft.
#[derive(Clone, Copy)]
enum Meaning {
    /// The daemon does not serve host processes to this agent.
    NotServed(&'static str),
    /// An input broke a bound of the daemon; the field is weft's name for it.
    Invalid(&'static str),
    /// Try again later: a bound of the daemon is reached, or the record or cursor moved on.
    Unavailable,
}

/// Every refusal code of the bundle's host-process operations, with its meaning.
const REFUSALS: &[(&str, Meaning)] = &[
    ("process.host-unserved", Meaning::NotServed("process.host")),
    (
        "process.host-posture-refused",
        Meaning::NotServed("process.host"),
    ),
    (
        "process.host-subject-mismatch",
        Meaning::NotServed("process.host"),
    ),
    ("process.profile-required", Meaning::Invalid("profile")),
    ("process.profile-unknown", Meaning::Invalid("profile")),
    ("process.argv-invalid", Meaning::Invalid("argv")),
    ("process.cwd-invalid", Meaning::Invalid("working_dir")),
    ("process.env-invalid", Meaning::Invalid("env")),
    ("process.owner-invalid", Meaning::Invalid("owner")),
    ("process.reason-required", Meaning::Invalid("reason")),
    ("process.lease-invalid", Meaning::Invalid("lease")),
    ("process.keep-reason-required", Meaning::Invalid("lease")),
    ("process.timeout-invalid", Meaning::Invalid("timeout")),
    ("process.expires-at-invalid", Meaning::Invalid("expires_at")),
    ("process.not-found", Meaning::Invalid("id")),
    ("lease.expired", Meaning::Invalid("lease")),
    ("event.cursor-invalid", Meaning::Invalid("cursor")),
    ("event.retention-gap", Meaning::Invalid("cursor")),
    ("event.source-mismatch", Meaning::Invalid("cursor")),
    ("process.name-conflict", Meaning::Unavailable),
    ("process.limit-exceeded", Meaning::Unavailable),
    ("process.events-readers-exceeded", Meaning::Unavailable),
    ("operation.result-limit", Meaning::Unavailable),
];

/// The weft refusal of a code the bundle names for the host-process operations, with the
/// daemon's message; `None` for a code it does not name.
pub fn named_refusal(code: &str, message: &str) -> Option<Refusal> {
    let (_, meaning) = REFUSALS.iter().find(|(named, _)| *named == code)?;
    Some(match meaning {
        Meaning::NotServed(operation) => Refusal::NotServed {
            operation: (*operation).to_owned(),
        },
        Meaning::Invalid(field) => Refusal::Invalid {
            field: (*field).to_owned(),
            reason: format!("{code}: {message}"),
        },
        Meaning::Unavailable => Refusal::Unavailable {
            detail: format!("{code}: {message}"),
        },
    })
}

/// A client of one daemon's host-process routes.
#[derive(Debug, Clone)]
pub struct HostProcessClient {
    socket: PathBuf,
    timeout: Duration,
}

impl HostProcessClient {
    /// A client of the daemon at `socket`; each request waits at most 10 s for its answer.
    pub fn new(socket: impl Into<PathBuf>) -> Self {
        Self {
            socket: socket.into(),
            timeout: Duration::from_secs(10),
        }
    }

    /// The same client with another bound on each request.
    #[must_use]
    pub const fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    pub fn socket(&self) -> &Path {
        &self.socket
    }

    /// Whether the daemon publishes the fact `process.host` (`GET /v1/machine`): it proved its
    /// delegated cgroup usable for process cgroups and serves host processes.
    ///
    /// # Errors
    ///
    /// [`HostProcessError`].
    pub fn serves_host_processes(&self) -> Result<bool, HostProcessError> {
        let machine = self.call("GET", "/v1/machine", None)?;
        Ok(machine["facts"]["process.host"] == true)
    }

    /// `process.start`: starts one host process.
    ///
    /// # Errors
    ///
    /// [`HostProcessError`].
    pub fn start(&self, request: &StartRequest) -> Result<ProcessRecord, HostProcessError> {
        let cwd = request
            .cwd
            .to_str()
            .ok_or_else(|| HostProcessError::Invalid {
                field: "working_dir".to_owned(),
                reason: "not UTF-8".to_owned(),
            })?;
        let mut input = json!({
            "argv": request.argv,
            "cwd": cwd,
            "env": request.env,
            "owner": {"session": request.owner.session, "name": request.owner.name},
            "reason": request.reason,
            "lease": {"ttl_ms": millis(request.lease)},
            "profile": "host",
        });
        if let Some(timeout) = request.timeout {
            input["timeout_ms"] = json!(millis(timeout).max(1));
        }
        record(&self.mutation("/v1/processes", input)?)
    }

    /// `process.list`: the records of the subject, of one owner session when it is named.
    ///
    /// # Errors
    ///
    /// [`HostProcessError`].
    pub fn list(
        &self,
        owner_session: Option<&str>,
    ) -> Result<Vec<ProcessRecord>, HostProcessError> {
        let path = match owner_session {
            Some(session) => format!("/v1/processes?owner_session={}", encode(session)),
            None => "/v1/processes".to_owned(),
        };
        let listed = self.call("GET", &path, None)?;
        listed["items"]
            .as_array()
            .ok_or_else(|| outside("a list without items"))?
            .iter()
            .map(record)
            .collect()
    }

    /// `process.get`: one record as it is now.
    ///
    /// # Errors
    ///
    /// [`HostProcessError`].
    pub fn get(&self, id: &str) -> Result<ProcessRecord, HostProcessError> {
        record(&self.call("GET", &format!("/v1/processes/{}", checked(id)?), None)?)
    }

    /// `process.logs.get`: the tail of a record's log, both streams.
    ///
    /// # Errors
    ///
    /// [`HostProcessError`].
    pub fn logs(&self, id: &str) -> Result<LogTail, HostProcessError> {
        let tail = self.call("GET", &format!("/v1/processes/{}/logs", checked(id)?), None)?;
        let lines = tail["lines"]
            .as_array()
            .ok_or_else(|| outside("a log tail without lines"))?
            .iter()
            .map(|line| LogLine {
                stream: line["stream"].as_str().unwrap_or_default().to_owned(),
                text: line["text"].as_str().unwrap_or_default().to_owned(),
            })
            .collect();
        Ok(LogTail {
            lines,
            discarded_bytes: tail["discarded_bytes"].as_u64().unwrap_or(0),
        })
    }

    /// `process.stop`: `SIGTERM` to every member of the record's cgroup, [`STOP_GRACE`], then
    /// `cgroup.kill`. Answers the record as the stop found it (`stopping`, or ended).
    ///
    /// # Errors
    ///
    /// [`HostProcessError`].
    pub fn stop(&self, id: &str) -> Result<ProcessRecord, HostProcessError> {
        record(&self.mutation(&format!("/v1/processes/{}/stop", checked(id)?), json!({}))?)
    }

    /// `process.lease.renew`: the record's lease runs `ttl` from now.
    ///
    /// # Errors
    ///
    /// [`HostProcessError`]; `lease.expired` when the lease ran out before.
    pub fn renew(&self, id: &str, ttl: Duration) -> Result<ProcessRecord, HostProcessError> {
        record(&self.mutation(
            &format!("/v1/processes/{}/lease/renew", checked(id)?),
            json!({"ttl_ms": millis(ttl)}),
        )?)
    }

    /// A mutation: `{op, input}` under a fresh operation id.
    fn mutation(&self, path: &str, input: Value) -> Result<Value, HostProcessError> {
        let body = json!({"op": operation_id(), "input": input});
        self.call("POST", path, Some(&body))
    }

    /// One request and the `result` of its answer.
    fn call(
        &self,
        method: &str,
        path: &str,
        body: Option<&Value>,
    ) -> Result<Value, HostProcessError> {
        let unavailable = |what: &str, error: &dyn std::fmt::Display| {
            HostProcessError::Unavailable(format!(
                "{method} {path} on {}: {what}: {error}",
                self.socket.display()
            ))
        };
        let mut stream =
            UnixStream::connect(&self.socket).map_err(|error| unavailable("connect", &error))?;
        stream
            .set_read_timeout(Some(self.timeout))
            .and_then(|()| stream.set_write_timeout(Some(self.timeout)))
            .map_err(|error| unavailable("socket", &error))?;
        let mut request = format!(
            "{method} {path} HTTP/1.1\r\nHost: localhost\r\nAccept: application/json\r\nConnection: close\r\n"
        );
        let text = body.map(Value::to_string);
        if let Some(text) = &text {
            request.push_str(&format!(
                "Content-Type: application/json\r\nContent-Length: {}\r\n",
                text.len()
            ));
        }
        request.push_str("\r\n");
        if let Some(text) = &text {
            request.push_str(text);
        }
        stream
            .write_all(request.as_bytes())
            .map_err(|error| unavailable("write", &error))?;
        let mut raw = Vec::new();
        stream
            .take(ANSWER_LIMIT)
            .read_to_end(&mut raw)
            .map_err(|error| unavailable("read", &error))?;
        let (status, answer) = parse(&raw).map_err(|error| unavailable("answer", &error))?;
        if (200..300).contains(&status) {
            return Ok(answer["result"].clone());
        }
        let error = &answer["error"];
        let code = error["code"]
            .as_str()
            .ok_or_else(|| unavailable("answer", &format!("status {status} without a refusal")))?;
        Err(HostProcessError::Refused {
            status,
            class: match error["class"].as_str() {
                Some("conflict") => RefusalClass::Conflict,
                Some("unserved") => RefusalClass::Unserved,
                Some("exhausted") => RefusalClass::Exhausted,
                Some("failed") => RefusalClass::Failed,
                _ => RefusalClass::Refused,
            },
            code: code.to_owned(),
            message: error["message"].as_str().unwrap_or_default().to_owned(),
            retriable: error["retriable"] == true,
        })
    }
}

fn millis(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

/// A fresh operation id: `weft-`, this process's id, the clock and a counter, in the bundle's
/// alphabet (`[A-Za-z0-9_-]`, 16 to 128 characters).
fn operation_id() -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos());
    format!(
        "weft-{:x}-{nanos:x}-{:x}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )
}

/// `id` when it is a record id (`proc_` and letters and digits, at most 32 characters), so it
/// cannot name another route.
fn checked(id: &str) -> Result<&str, HostProcessError> {
    let well_formed = id.len() <= 32
        && id.strip_prefix("proc_").is_some_and(|rest| {
            !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_alphanumeric())
        });
    if well_formed {
        Ok(id)
    } else {
        Err(HostProcessError::Invalid {
            field: "id".to_owned(),
            reason: format!("{id:?} is not a host-process record id"),
        })
    }
}

/// A query value, percent-encoded but for the unreserved characters.
fn encode(value: &str) -> String {
    value
        .bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                char::from(byte).to_string()
            }
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

fn outside(what: &str) -> HostProcessError {
    HostProcessError::Unavailable(format!("an answer outside the contract: {what}"))
}

/// The status and JSON body of an HTTP/1.1 answer, its body in one piece or chunked.
fn parse(raw: &[u8]) -> Result<(u16, Value), String> {
    let end = raw
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .ok_or("no end of the head")?;
    let head = std::str::from_utf8(&raw[..end]).map_err(|_| "a head not in UTF-8")?;
    let mut lines = head.split("\r\n");
    let status = lines
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse::<u16>().ok())
        .ok_or("no status")?;
    let mut chunked = false;
    let mut length = None;
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim();
        if name.eq_ignore_ascii_case("transfer-encoding") && value.eq_ignore_ascii_case("chunked") {
            chunked = true;
        } else if name.eq_ignore_ascii_case("content-length") {
            length = value.parse::<usize>().ok();
        }
    }
    let rest = &raw[end + 4..];
    let body = if chunked {
        dechunk(rest)?
    } else {
        match length {
            Some(length) if length <= rest.len() => rest[..length].to_vec(),
            Some(_) => return Err("a body shorter than its length".to_owned()),
            None => rest.to_vec(),
        }
    };
    let body =
        serde_json::from_slice(&body).map_err(|error| format!("a body not JSON: {error}"))?;
    Ok((status, body))
}

fn dechunk(mut rest: &[u8]) -> Result<Vec<u8>, String> {
    let mut body = Vec::new();
    loop {
        let end = rest
            .windows(2)
            .position(|window| window == b"\r\n")
            .ok_or("a chunk without its size")?;
        let size = std::str::from_utf8(&rest[..end])
            .ok()
            .and_then(|line| usize::from_str_radix(line.split(';').next()?.trim(), 16).ok())
            .ok_or("a chunk size that is not one")?;
        rest = &rest[end + 2..];
        if size == 0 {
            return Ok(body);
        }
        if rest.len() < size + 2 {
            return Err("a chunk shorter than its size".to_owned());
        }
        body.extend_from_slice(&rest[..size]);
        rest = &rest[size + 2..];
    }
}

/// A record of the answer, or an answer outside the contract.
fn record(value: &Value) -> Result<ProcessRecord, HostProcessError> {
    let id = value["id"]
        .as_str()
        .ok_or_else(|| outside("a record without an id"))?
        .to_owned();
    let state = match value["state"].as_str() {
        Some("starting") => RecordState::Starting,
        Some("running") => RecordState::Running,
        Some("stopping") => RecordState::Stopping,
        Some("ended") => RecordState::Ended,
        other => return Err(outside(&format!("a record in state {other:?}"))),
    };
    let exit = match (
        value["exit"]["code"].as_u64(),
        value["exit"]["signal"].as_str(),
    ) {
        (Some(code), _) => Some(RecordExit::Code(u8::try_from(code).unwrap_or(u8::MAX))),
        (None, Some(signal)) => Some(RecordExit::Signal(signal.to_owned())),
        (None, None) => None,
    };
    let ended_by = match value["ended_by"].as_str() {
        None => None,
        Some("exit") => Some(EndedBy::Exit),
        Some("stop") => Some(EndedBy::Stop),
        Some("lease-expiry") => Some(EndedBy::LeaseExpiry),
        Some("timeout") => Some(EndedBy::Timeout),
        Some("expires-at") => Some(EndedBy::ExpiresAt),
        Some("vanished") => Some(EndedBy::Vanished),
        Some(other) => return Err(outside(&format!("a record ended by {other:?}"))),
    };
    let owner = match (
        value["owner"]["session"].as_str(),
        value["owner"]["name"].as_str(),
    ) {
        (Some(session), Some(name)) => Some(Owner {
            session: session.to_owned(),
            name: name.to_owned(),
        }),
        _ => None,
    };
    Ok(ProcessRecord {
        id,
        state,
        exit,
        ended_by,
        owner,
        pid: value["pid"]
            .as_u64()
            .and_then(|pid| u32::try_from(pid).ok()),
        cgroup: value["cgroup"].as_str().map(str::to_owned),
    })
}
