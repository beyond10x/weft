//! `credential-pool`: the domain `cloud.credentials` of cloudspec's
//! `blocks/8-services/credentials.yaml`, served over HTTP/JSON as the part `pool` of the
//! architecture `model-gateway-host` (contract `credential_pool/1`). State is held in memory;
//! `--members <file>` adds the members of a JSON list of `AddMember` inputs at the start.
//!
//! Paths:
//!
//! - `POST /commands/<Command>` with the command's input as a JSON object: `AddMember`,
//!   `RecordLimit`, `CountSession`, `OpenSession`, `BindSession`, `ReleaseSession`, `EndSession`,
//!   `ExpireSession`. The answer is `200 {"outcome": "<outcome>", "row": <the entity's row>}`; the
//!   outcome is the domain's (`added`, `recorded`, `counted`, `opened`, `held`, `bound`,
//!   `released`, `ended`, `expired`). `EndSession` and `ExpireSession` answer the member's row, the
//!   entity they update.
//! - `GET /views/Members`, `GET /views/Sessions`: `200` and a JSON list of rows, ordered by id. A
//!   row holds the view's fields and, for a session, its lifecycle `state` (`Pending`, `Held`,
//!   `Bound`, `Ended`).
//!
//! Refusals answer `{"error": "<code>"}`: the domain's errors as `409` (`not_pending`,
//! `hold_not_over`, `not_bound`, `not_idle`); a member or session that does not exist as `404`
//! (`unknown_member`, `unknown_session`), an id that does exist on a create as `409` (`exists`),
//! an unknown command or view as `404`, an input that does not read as `400` (`bad_input`).
//!
//! A member names its secret by name; the pool never holds a value. A timestamp is a count of
//! seconds since the Unix epoch, and `now` is the pool's clock.
//!
//! `BindSession` follows the domain: the members of the input's model with room for a live session
//! (`live < cap`) and quota left or a window that has reset (`remaining > 0` or `resets_at <= now`)
//! qualify; the session is bound to the first by fewest live sessions, then most remaining quota,
//! then member id. When none qualifies the session is held until the earliest `resets_at` of a
//! member of the model (ordered by `resets_at`, then member id). Binding records the input's
//! `used_at` on the session, which is optional since cloudspec 74a1185 (absent or `null`: the
//! session has none), and does not count it as live: the caller sends `CountSession`, as the
//! domain has it.
//!
//! A bound session ends (cloudspec 25a0a68, unit session-end). `EndSession {session_id, member_id,
//! tokens_spent, invocations_spent}` is refused `not_bound` unless the session is `Bound` to that
//! member (an unknown session included); otherwise the session moves to `Ended` with what it spent,
//! and the member's `live` falls by 1 and its `remaining` by `tokens_spent` (the domain sets
//! `subject.remaining - input.tokens_spent`, with no floor). `ExpireSession {session_id,
//! member_id}` is refused `not_bound` the same way, then `not_idle` while the session's `used_at`
//! is less than 30 minutes before `now`, or the session has no `used_at` (its bind instant is
//! unknown, cloudspec 74a1185); otherwise the session moves to `Ended` and the member's `live`
//! falls by 1, its `remaining` unchanged.
//!
//! cloudspec 74a1185 gives component `credential-pool` a level step (`PendingSessions` ->
//! `BindSession` every `PT1S`). The pool runs no level step and refuses it by name on its
//! standard error before it listens ([`REFUSED_STEPS`]).

use std::collections::BTreeMap;
use std::io;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};

use crate::http_json::{self, Request, Response};

/// One credential of the pool for one model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Member {
    /// The member's id.
    pub member_id: String,
    /// The secret that holds the credential, by name.
    pub secret: String,
    /// The model the credential serves.
    pub model: String,
    /// The sessions bound to the member now.
    pub live: i64,
    /// The live sessions the member takes at most.
    pub cap: i64,
    /// The tokens left in the current window, as the provider last reported them, less what
    /// sessions ended since spent.
    pub remaining: i64,
    /// When the current window of the quota ends.
    pub resets_at: i64,
}

impl Member {
    fn row(&self) -> Value {
        json!({
            "member_id": self.member_id, "secret": self.secret, "model": self.model,
            "live": self.live, "cap": self.cap, "remaining": self.remaining,
            "resets_at": self.resets_at,
        })
    }

    fn qualifies(&self, model: &str, now: i64) -> bool {
        self.model == model && self.live < self.cap && (self.remaining > 0 || self.resets_at <= now)
    }
}

/// The lifecycle state of a session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionState {
    /// Opened, not bound or held yet.
    Pending,
    /// Held until a reset.
    Held,
    /// Bound to a member.
    Bound,
    /// Ended by its caller, or expired when idle.
    Ended,
}

impl SessionState {
    fn name(self) -> &'static str {
        match self {
            Self::Pending => "Pending",
            Self::Held => "Held",
            Self::Bound => "Bound",
            Self::Ended => "Ended",
        }
    }
}

/// The pool's idle limit: a bound session unused this long expires (`ExpireSession`).
pub const IDLE_LIMIT_SECONDS: i64 = 30 * 60;

/// A caller's session for one model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    /// The session's id.
    pub session_id: String,
    /// The model.
    pub model: String,
    /// The member the session is bound to.
    pub member_id: Option<String>,
    /// The earliest reset of a member of the model, while the session is held.
    pub held_until: Option<i64>,
    /// When the session was bound.
    pub used_at: Option<i64>,
    /// The tokens the session spent, recorded when it ended.
    pub tokens_spent: Option<i64>,
    /// The invocations the session made, recorded when it ended.
    pub invocations_spent: Option<i64>,
    /// The lifecycle state.
    pub state: SessionState,
}

impl Session {
    fn row(&self) -> Value {
        json!({
            "session_id": self.session_id, "model": self.model, "member_id": self.member_id,
            "held_until": self.held_until, "used_at": self.used_at,
            "tokens_spent": self.tokens_spent, "invocations_spent": self.invocations_spent,
            "state": self.state.name(),
        })
    }

    fn bound_to(&self, member_id: &str) -> bool {
        self.state == SessionState::Bound && self.member_id.as_deref() == Some(member_id)
    }
}

/// A refused command: the HTTP status and the code of `{"error": "<code>"}`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refused {
    /// The HTTP status.
    pub status: u16,
    /// The code.
    pub code: &'static str,
}

const NOT_PENDING: Refused = Refused {
    status: 409,
    code: "not_pending",
};
const HOLD_NOT_OVER: Refused = Refused {
    status: 409,
    code: "hold_not_over",
};
const NOT_BOUND: Refused = Refused {
    status: 409,
    code: "not_bound",
};
const NOT_IDLE: Refused = Refused {
    status: 409,
    code: "not_idle",
};
const UNKNOWN_MEMBER: Refused = Refused {
    status: 404,
    code: "unknown_member",
};
const UNKNOWN_SESSION: Refused = Refused {
    status: 404,
    code: "unknown_session",
};
const EXISTS: Refused = Refused {
    status: 409,
    code: "exists",
};
const BAD_INPUT: Refused = Refused {
    status: 400,
    code: "bad_input",
};
const UNKNOWN_COMMAND: Refused = Refused {
    status: 404,
    code: "unknown_command",
};

/// A level step of cloudspec's component `credential-pool` (`blocks/components.yaml`, format
/// `ess/38`) that the pool does not run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RefusedStep {
    /// The step's form.
    pub form: &'static str,
    /// The component that declares it.
    pub component: &'static str,
    /// The view whose rows it acts on.
    pub view: &'static str,
    /// The command it runs once per row.
    pub command: &'static str,
    /// The actor it runs the command as.
    pub actor: &'static str,
    /// The polling period the blocks name.
    pub every: &'static str,
}

impl RefusedStep {
    /// The refusal by name, as the ESS generators of 0.99.18 refuse a step: `step_loop_deferred`,
    /// with its form, component, view, command, actor and period.
    pub fn refusal(&self) -> String {
        format!(
            "refused step_loop_deferred: form {}, component {}, view {}, command {}, actor {}, every {}",
            self.form, self.component, self.view, self.command, self.actor, self.every
        )
    }
}

/// The level steps of `credential-pool` the pool refuses, each printed on its standard error
/// before it listens (cloudspec 74a1185, `story:level-steps`: a runtime runs each step or refuses
/// it by name). The pool runs no step: a `Pending` session stays `Pending` until a caller sends
/// `BindSession`, as the gateway does.
pub const REFUSED_STEPS: &[RefusedStep] = &[RefusedStep {
    form: "level",
    component: "credential-pool",
    view: "weft.credentials.PendingSessions",
    command: "weft.credentials.BindSession",
    actor: "weft.actors.Instance",
    every: "PT1S",
}];

/// The pool's state: its members and sessions by id.
#[derive(Debug, Default)]
pub struct Pool {
    members: BTreeMap<String, Member>,
    sessions: BTreeMap<String, Session>,
}

impl Pool {
    /// Runs the command `name` with `input` at the time `now`: the outcome and the entity's row.
    ///
    /// # Errors
    ///
    /// The refusal of the domain or of the input.
    pub fn command(&mut self, name: &str, input: &Value, now: i64) -> Result<Value, Refused> {
        match name {
            "AddMember" => self.add_member(input),
            "RecordLimit" => {
                let member = self.member_mut(input)?;
                member.remaining = int(input, "remaining")?;
                member.resets_at = int(input, "resets_at")?;
                Ok(answer("recorded", member.row()))
            }
            "CountSession" => {
                let member = self.member_mut(input)?;
                member.live += 1;
                Ok(answer("counted", member.row()))
            }
            "OpenSession" => self.open_session(input),
            "BindSession" => self.bind_session(input, now),
            "ReleaseSession" => self.release_session(input, now),
            "EndSession" => self.end_session(input, now, false),
            "ExpireSession" => self.end_session(input, now, true),
            _ => Err(UNKNOWN_COMMAND),
        }
    }

    /// The rows of the view `name`, ordered by id; `None` for a view the domain does not have.
    pub fn view(&self, name: &str) -> Option<Value> {
        match name {
            "Members" => Some(self.members.values().map(Member::row).collect()),
            "Sessions" => Some(self.sessions.values().map(Session::row).collect()),
            _ => None,
        }
    }

    fn add_member(&mut self, input: &Value) -> Result<Value, Refused> {
        let member = Member {
            member_id: text(input, "member_id")?,
            secret: text(input, "secret")?,
            model: text(input, "model")?,
            live: 0,
            cap: int(input, "cap")?,
            remaining: int(input, "remaining")?,
            resets_at: int(input, "resets_at")?,
        };
        if self.members.contains_key(&member.member_id) {
            return Err(EXISTS);
        }
        let row = member.row();
        self.members.insert(member.member_id.clone(), member);
        Ok(answer("added", row))
    }

    fn member_mut(&mut self, input: &Value) -> Result<&mut Member, Refused> {
        let member_id = text(input, "member_id")?;
        self.members.get_mut(&member_id).ok_or(UNKNOWN_MEMBER)
    }

    fn open_session(&mut self, input: &Value) -> Result<Value, Refused> {
        let session = Session {
            session_id: text(input, "session_id")?,
            model: text(input, "model")?,
            member_id: None,
            held_until: None,
            used_at: None,
            tokens_spent: None,
            invocations_spent: None,
            state: SessionState::Pending,
        };
        if self.sessions.contains_key(&session.session_id) {
            return Err(EXISTS);
        }
        let row = session.row();
        self.sessions.insert(session.session_id.clone(), session);
        Ok(answer("opened", row))
    }

    fn bind_session(&mut self, input: &Value, now: i64) -> Result<Value, Refused> {
        let session_id = text(input, "session_id")?;
        let model = text(input, "model")?;
        let used_at = optional_int(input, "used_at")?;
        let session = self.sessions.get_mut(&session_id).ok_or(UNKNOWN_SESSION)?;
        if session.state != SessionState::Pending {
            return Err(NOT_PENDING);
        }
        let chosen = self
            .members
            .values()
            .filter(|member| member.qualifies(&model, now))
            .min_by(|left, right| {
                (left.live, -left.remaining, &left.member_id).cmp(&(
                    right.live,
                    -right.remaining,
                    &right.member_id,
                ))
            });
        match chosen {
            Some(member) => {
                session.state = SessionState::Bound;
                session.member_id = Some(member.member_id.clone());
                session.used_at = used_at;
                Ok(answer("bound", session.row()))
            }
            None => {
                session.state = SessionState::Held;
                session.held_until = self
                    .members
                    .values()
                    .filter(|member| member.model == model)
                    .min_by(|left, right| {
                        (left.resets_at, &left.member_id).cmp(&(right.resets_at, &right.member_id))
                    })
                    .map(|member| member.resets_at);
                Ok(answer("held", session.row()))
            }
        }
    }

    fn release_session(&mut self, input: &Value, now: i64) -> Result<Value, Refused> {
        let session_id = text(input, "session_id")?;
        let session = self.sessions.get_mut(&session_id).ok_or(UNKNOWN_SESSION)?;
        if session.held_until.is_some_and(|until| until > now) {
            return Err(HOLD_NOT_OVER);
        }
        if session.state != SessionState::Held {
            return Err(NOT_PENDING);
        }
        session.state = SessionState::Pending;
        Ok(answer("released", session.row()))
    }

    /// `EndSession` (`expire` false) and `ExpireSession` (`expire` true): the outcomes in the
    /// domain's order, `not-bound`, then for an expiry `not-idle`, then the member's update with
    /// the session moved to `Ended`.
    fn end_session(&mut self, input: &Value, now: i64, expire: bool) -> Result<Value, Refused> {
        let session_id = text(input, "session_id")?;
        let member_id = text(input, "member_id")?;
        let spent = if expire {
            None
        } else {
            Some((
                int(input, "tokens_spent")?,
                int(input, "invocations_spent")?,
            ))
        };
        let session = self
            .sessions
            .get_mut(&session_id)
            .filter(|session| session.bound_to(&member_id))
            .ok_or(NOT_BOUND)?;
        if expire
            && session
                .used_at
                .is_none_or(|used_at| used_at > now - IDLE_LIMIT_SECONDS)
        {
            return Err(NOT_IDLE);
        }
        let member = self.members.get_mut(&member_id).ok_or(UNKNOWN_MEMBER)?;
        session.state = SessionState::Ended;
        member.live -= 1;
        if let Some((tokens_spent, invocations_spent)) = spent {
            session.tokens_spent = Some(tokens_spent);
            session.invocations_spent = Some(invocations_spent);
            member.remaining -= tokens_spent;
        }
        let outcome = if expire { "expired" } else { "ended" };
        Ok(answer(outcome, member.row()))
    }
}

fn answer(outcome: &str, row: Value) -> Value {
    json!({"outcome": outcome, "row": row})
}

fn text(input: &Value, field: &str) -> Result<String, Refused> {
    input[field].as_str().map(str::to_string).ok_or(BAD_INPUT)
}

fn int(input: &Value, field: &str) -> Result<i64, Refused> {
    input[field].as_i64().ok_or(BAD_INPUT)
}

/// An optional count: absent or `null` is `None`; any other value that is not an integer does
/// not read.
fn optional_int(input: &Value, field: &str) -> Result<Option<i64>, Refused> {
    match &input[field] {
        Value::Null => Ok(None),
        value => value.as_i64().map(Some).ok_or(BAD_INPUT),
    }
}

/// The pool's clock: seconds since the Unix epoch.
pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| i64::try_from(elapsed.as_secs()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

/// Answers one request against `pool` (the paths of the module documentation).
pub fn route(pool: &Mutex<Pool>, request: &Request) -> Response {
    let refused =
        |refused: Refused| Response::json(refused.status, &json!({"error": refused.code}));
    let Ok(mut pool) = pool.lock() else {
        return Response::json(500, &json!({"error": "poisoned"}));
    };
    if let Some(name) = request.path.strip_prefix("/commands/") {
        if request.method != "POST" {
            return Response::json(405, &json!({"error": "method_not_allowed"}));
        }
        let Ok(input) = serde_json::from_slice::<Value>(&request.body) else {
            return refused(BAD_INPUT);
        };
        return match pool.command(name, &input, now()) {
            Ok(answer) => Response::json(200, &answer),
            Err(error) => refused(error),
        };
    }
    if let Some(name) = request.path.strip_prefix("/views/") {
        if request.method != "GET" {
            return Response::json(405, &json!({"error": "method_not_allowed"}));
        }
        return match pool.view(name) {
            Some(rows) => Response::json(200, &rows),
            None => Response::json(404, &json!({"error": "unknown_view"})),
        };
    }
    Response::json(404, &json!({"error": "not_found"}))
}

/// Runs the program: `credential-pool --listen <address> [--members <file>]`. The members file is
/// a JSON list of `AddMember` inputs (`member_id`, `secret`, `model`, `cap`, `remaining`,
/// `resets_at`), each added before the pool listens. Prints `listening <address>` once it listens
/// and serves until it is ended.
///
/// # Errors
///
/// Arguments that do not read, a members file that does not read or whose member is refused, or
/// an address that does not bind.
pub fn run(args: &[String]) -> io::Result<()> {
    let mut listen = None;
    let mut members = None;
    let mut words = args.iter();
    while let Some(word) = words.next() {
        match (word.as_str(), words.next()) {
            ("--listen", Some(value)) => listen = Some(value.clone()),
            ("--members", Some(value)) => members = Some(value.clone()),
            _ => return Err(usage(&format!("unknown argument or missing value {word}"))),
        }
    }
    let listen = listen.ok_or_else(|| usage("--listen <address> is required"))?;
    let mut state = Pool::default();
    if let Some(path) = members {
        load_members(&mut state, &path)?;
    }
    for step in REFUSED_STEPS {
        eprintln!("credential-pool: {}", step.refusal());
    }
    let pool = Mutex::new(state);
    let address = http_json::serve(&listen, move |request| route(&pool, request))?;
    println!("listening {address}");
    loop {
        std::thread::park();
    }
}

/// Adds every member of the JSON list in the file at `path` to `pool`.
fn load_members(pool: &mut Pool, path: &str) -> io::Result<()> {
    let invalid = |message: String| io::Error::new(io::ErrorKind::InvalidData, message);
    let text = std::fs::read_to_string(path)?;
    let members: Vec<Value> = serde_json::from_str(&text)
        .map_err(|error| invalid(format!("{path} is not a JSON list: {error}")))?;
    for member in &members {
        pool.command("AddMember", member, now())
            .map_err(|refused| {
                invalid(format!(
                    "{path}: member {} refused: {}",
                    member["member_id"], refused.code
                ))
            })?;
    }
    Ok(())
}

fn usage(message: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        format!("{message}; usage: credential-pool --listen <address> [--members <file>]"),
    )
}
