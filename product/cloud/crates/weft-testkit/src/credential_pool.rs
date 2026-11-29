//! `credential-pool`: the domain `cloud.credentials` of cloudspec's
//! `blocks/8-services/credentials.yaml`, served over HTTP/JSON as the part `pool` of the
//! architecture `model-gateway-host` (contract `credential_pool/1`). State is held in memory;
//! `--members <file>` adds the members of a JSON list of `AddMember` inputs at the start.
//!
//! Paths:
//!
//! - `POST /commands/<Command>` with the command's input as a JSON object: `AddMember`,
//!   `RecordCredentialRejected`, `ReinstateMember`, `RequireLogin`, `CompleteLogin`,
//!   `RetireMember`, `RecordLimit`, `CountSession`, `OpenSession`, `BindSession`,
//!   `ReleaseSession`, `EndSession`, `ExpireSession`, `QueueRequest`, `StartRequest`,
//!   `RecordRequest`. The answer is `200 {"outcome": "<outcome>", "row": <the entity's row>}`;
//!   the outcome is the domain's (`added`, `rejected`, `reinstated`, `login-required`,
//!   `logged-in`, `retired`, `recorded`, `counted`, `opened`, `held-no-active-member`, `held`,
//!   `bound`, `released`, `ended`, `expired`, `queued`, `started`). `EndSession` and
//!   `ExpireSession` answer the member's row, the entity they update; the request commands answer
//!   the session's row.
//! - `GET /views/Members`, `GET /views/Sessions`, `GET /views/Capacity`: `200` and a JSON list of
//!   rows, ordered by id (`Capacity` by model). A row holds the view's fields with the lifecycle
//!   `state` of a member (`Active`, `LoginRequired`, `Rejected`, `Retired`) or a session (`Pending`, `Held`,
//!   `Bound`, `Ended`); a member's row keeps its `secret`.
//!
//! Refusals answer `{"error": "<code>"}`: the domain's errors as `409` (`not_pending`,
//! `hold_not_over`, `not_bound`, `not_idle`, `member_not_active`, `member_not_rejected`,
//! `member_retired`, `member_has_sessions`, `not_contributed`, `login_not_required`,
//! `session_ended`); a member or session that does not
//! exist as `404` (`unknown_member`, `unknown_session`), and a provider the pool does not hold as
//! `404` (`no_such_provider`); an id that does exist on a create as `409` (`exists`), an unknown
//! command or view as `404`, an input that does not read as `400` (`bad_input`).
//!
//! Member states (cloudspec a910c53, `story:credential-member-state`): a member is added
//! `Active`. `RecordCredentialRejected {member_id, reason, at}` (reason `expired`, `revoked`,
//! `unauthorized` or `other`) moves an `Active` member `Rejected` with `rejected_reason` and
//! `rejected_at`, sets its `live` to 0, and ends every session bound to it (`Ended`,
//! `ended_reason: credential_rejected`, `tokens_spent` and `invocations_spent` 0).
//! `ReinstateMember {member_id}` makes a `Rejected` member `Active` and clears both fields.
//! `RetireMember {member_id}` is refused while a session is bound to the member, then makes an
//! `Active` or `Rejected` member `Retired` (it keeps its `rejected_reason`). `AddMember` takes an
//! optional `provider_id`; the domain refuses it unless that provider is `Ready` and contributes
//! credentials. `weft.providers` is not the pool's domain: the pool serves the providers of
//! `--providers <file>`, the control host's providers file (`story:provider-members-in-pool`,
//! [`crate::providers_file`]: id the entry's `name`, adapter, contributions, endpoint), each taken
//! as `Ready`. A `provider_id` the file does not name is refused `no_such_provider` (`404`; every
//! one without `--providers`), one of a provider that contributes no credentials `not_contributed`
//! (`409`). A member's row carries its `provider_id` (`null` for none), which the gateway routes
//! by and the console shows.
//!
//! `Capacity`: one row per model over its `Active` members, `members_active`, the sums of `live`,
//! `cap` and `remaining`, `free` (the sum of `cap - live`) and `next_reset` (the earliest
//! `resets_at` of an active member whose `remaining` is 0, `null` when none is). A model with no
//! `Active` member has no row.
//!
//! The pool's figures (cloudspec 7cc0c24, `story:credential-pool-kpis`). `AddMember` takes
//! `counted` (whether the member counts in the usable capacity; absent reads as `true`, as
//! cloudspec 6be94bc has it, so a members file written before 7cc0c24 still loads) and an optional
//! `in_flight_cap`. `RecordLimit` takes the report's optional `windows` (each a
//! `LimitWindow`: `name`, `length`, `used_percent`, `resets_at`, optional `limited_until` and
//! `model`), `weekly_used_percent` and `limited_until`, and sets all three, so a report with no
//! `limited_until` lifts the limit. `RequireLogin {member_id, retry_at}` moves an `Active` member
//! `LoginRequired` with `login_retry_at` (`member_not_active` otherwise); `CompleteLogin
//! {member_id}` makes it `Active` and clears the instant (`login_not_required` otherwise). A
//! `LoginRequired` member takes no session and counts in no `Capacity` row. A session opens with
//! `attempts` and `rebinds` 0. `QueueRequest {session_id, model, at}` sets `last_seen`
//! (`session_ended` on an `Ended` session); `StartRequest {session_id, member_id, model,
//! queue_wait_ms}` sets `last_model` and `queue_wait_ms` (`not_bound` unless the session is
//! `Bound` to that member); `RecordRequest {session_id, member_id?, model, outcome, attempts,
//! rebinds, queue_wait_ms, ttfb_ms?, duration_ms, at}` adds the attempts and rebinds to the
//! session's, sets its `last_model`, `queue_wait_ms`, `last_ttfb_ms` and `last_seen`, and the
//! named member's `last_outcome` and `last_model`. `Capacity` adds `usable_now` (the counted
//! members with no `limited_until`), `usable_with_weekly_room` (of them, those whose weekly window
//! is under 100 % or absent), `usable_in_use` (of them, those with `live > 0`) and
//! `weekly_room_percent` (the mean of `100 - weekly_used_percent` over the counted members that
//! reported one, `null` when none did). As the domain's OPEN note has it, `limited_until` is
//! compared with no clock: a member counts as limited until a `RecordLimit` lifts it. The pool
//! keeps no event log, so the contract's KPIs over the request events are not served here.
//!
//! A member names its secret by name; the pool never holds a value. A timestamp is a count of
//! seconds since the Unix epoch, and `now` is the pool's clock.
//!
//! `BindSession` follows the domain: the `Active` members of the input's model with room for a
//! live session (`live < cap`) and quota left or a window that has reset (`remaining > 0` or
//! `resets_at <= now`) qualify; the session is bound to the first by fewest live sessions, then
//! most remaining quota, then member id. When the model has no `Active` member the session is held
//! with no `held_until` (`held-no-active-member`); when none qualifies it is held until the
//! earliest `resets_at` of an `Active` member of the model (ordered by `resets_at`, then member
//! id). Binding records the input's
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
//! falls by 1, its `remaining` unchanged. The session's `ended_reason` is `ended` or `expired`.
//!
//! cloudspec 74a1185 gives component `credential-pool` a level step (`PendingSessions` ->
//! `BindSession` every `PT1S`), and cloudspec 6be94bc two more, which grant and revoke a member's
//! secret (`UngrantedDeliveries` -> `weft.secrets.GrantPlatformSecret` and `RetiredGrants` ->
//! `weft.secrets.RevokePlatformGrant`, as `ControlPlane` every `PT5S`). The pool runs no level
//! step. It writes the record of each refused step (`cloudspec-step-refusal/1`, cloudspec
//! a910c53) as one JSON line on its standard error before it listens ([`REFUSED_STEPS`],
//! [`RefusedStep::record`]); it has no status endpoint or file to write it to as well.

use std::collections::BTreeMap;
use std::io;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};

use crate::http_json::{self, Request, Response};
use crate::providers_file::{self, Provider};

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
    /// The lifecycle state.
    pub state: MemberState,
    /// Why the provider refused the credential, while rejected (kept when retired).
    pub rejected_reason: Option<RejectionReason>,
    /// When the provider refused the credential.
    pub rejected_at: Option<i64>,
    /// The provider that contributed the credential, when one did.
    pub provider_id: Option<String>,
    /// Whether the member counts in the usable capacity of its model (`false` for a member shared
    /// with callers outside the pool).
    pub counted: bool,
    /// The requests in flight the member takes at most, when a cap is set.
    pub in_flight_cap: Option<i64>,
    /// The member's limit windows as the provider last reported them, each read as a
    /// `weft.credentials.LimitWindow`.
    pub windows: Option<Value>,
    /// The used percent of the member's weekly window, when the provider reported one.
    pub weekly_used_percent: Option<i64>,
    /// The instant a window limits the member until, while one does.
    pub limited_until: Option<i64>,
    /// When the login of a member whose login is required is tried again.
    pub login_retry_at: Option<i64>,
    /// How the last request the member took ended.
    pub last_outcome: Option<RequestOutcome>,
    /// The model of the last request the member took.
    pub last_model: Option<String>,
}

impl Member {
    fn row(&self) -> Value {
        json!({
            "member_id": self.member_id, "secret": self.secret, "model": self.model,
            "state": self.state.name(), "live": self.live, "cap": self.cap,
            "remaining": self.remaining, "resets_at": self.resets_at,
            "rejected_reason": self.rejected_reason.map(RejectionReason::name),
            "rejected_at": self.rejected_at, "provider_id": self.provider_id,
            "counted": self.counted, "in_flight_cap": self.in_flight_cap, "windows": self.windows,
            "weekly_used_percent": self.weekly_used_percent, "limited_until": self.limited_until,
            "login_retry_at": self.login_retry_at,
            "last_outcome": self.last_outcome.map(RequestOutcome::name),
            "last_model": self.last_model,
        })
    }

    fn active_for(&self, model: &str) -> bool {
        self.state == MemberState::Active && self.model == model
    }

    fn qualifies(&self, model: &str, now: i64) -> bool {
        self.active_for(model)
            && self.live < self.cap
            && (self.remaining > 0 || self.resets_at <= now)
    }
}

/// The lifecycle state of a member.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemberState {
    /// Takes sessions.
    Active,
    /// The provider asks for a new login of its credential; takes no session until the login is
    /// renewed.
    LoginRequired,
    /// The provider refused its credential; takes no session until reinstated.
    Rejected,
    /// Gone for good.
    Retired,
}

impl MemberState {
    fn name(self) -> &'static str {
        match self {
            Self::Active => "Active",
            Self::LoginRequired => "LoginRequired",
            Self::Rejected => "Rejected",
            Self::Retired => "Retired",
        }
    }
}

/// Why the provider refused a member's credential (`weft.credentials.RejectionReason`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RejectionReason {
    /// The credential expired.
    Expired,
    /// The credential was revoked.
    Revoked,
    /// The credential is not authorized.
    Unauthorized,
    /// Another reason.
    Other,
}

impl RejectionReason {
    /// The reason's name on the wire.
    pub fn name(self) -> &'static str {
        match self {
            Self::Expired => "expired",
            Self::Revoked => "revoked",
            Self::Unauthorized => "unauthorized",
            Self::Other => "other",
        }
    }

    /// The reason named `name`.
    pub fn parse(name: &str) -> Option<Self> {
        [
            Self::Expired,
            Self::Revoked,
            Self::Unauthorized,
            Self::Other,
        ]
        .into_iter()
        .find(|reason| reason.name() == name)
    }
}

/// How a session ended (`weft.credentials.SessionEndReason`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionEndReason {
    /// Its caller ended it.
    Ended,
    /// It expired idle.
    Expired,
    /// Its member's credential was refused.
    CredentialRejected,
}

impl SessionEndReason {
    fn name(self) -> &'static str {
        match self {
            Self::Ended => "ended",
            Self::Expired => "expired",
            Self::CredentialRejected => "credential_rejected",
        }
    }
}

/// How a request ended (`weft.credentials.RequestOutcome`, cloudspec 7cc0c24).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RequestOutcome {
    /// Answered.
    Ok,
    /// Refused by the pool before a member took it.
    Refused,
    /// Throttled by the provider.
    Throttled,
    /// Not authorized by the provider.
    Unauthorized,
    /// Failed otherwise.
    Failed,
}

impl RequestOutcome {
    /// The outcome's name on the wire.
    pub fn name(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Refused => "refused",
            Self::Throttled => "throttled",
            Self::Unauthorized => "unauthorized",
            Self::Failed => "failed",
        }
    }

    /// The outcome named `name`.
    pub fn parse(name: &str) -> Option<Self> {
        [
            Self::Ok,
            Self::Refused,
            Self::Throttled,
            Self::Unauthorized,
            Self::Failed,
        ]
        .into_iter()
        .find(|outcome| outcome.name() == name)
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
    /// How the session ended, recorded when it ended.
    pub ended_reason: Option<SessionEndReason>,
    /// The attempts the session's requests made, summed.
    pub attempts: i64,
    /// The times a request of the session moved to another member, summed.
    pub rebinds: i64,
    /// How long the last request waited for a member, in milliseconds.
    pub queue_wait_ms: Option<i64>,
    /// The model of the session's last request.
    pub last_model: Option<String>,
    /// The time to the first byte of the session's last answered request, in milliseconds.
    pub last_ttfb_ms: Option<i64>,
    /// When a request of the session was last queued or recorded.
    pub last_seen: Option<i64>,
    /// The lifecycle state.
    pub state: SessionState,
}

impl Session {
    fn row(&self) -> Value {
        json!({
            "session_id": self.session_id, "model": self.model, "member_id": self.member_id,
            "held_until": self.held_until, "used_at": self.used_at,
            "tokens_spent": self.tokens_spent, "invocations_spent": self.invocations_spent,
            "ended_reason": self.ended_reason.map(SessionEndReason::name),
            "attempts": self.attempts, "rebinds": self.rebinds,
            "queue_wait_ms": self.queue_wait_ms, "last_model": self.last_model,
            "last_ttfb_ms": self.last_ttfb_ms, "last_seen": self.last_seen,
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
const MEMBER_NOT_ACTIVE: Refused = Refused {
    status: 409,
    code: "member_not_active",
};
const MEMBER_NOT_REJECTED: Refused = Refused {
    status: 409,
    code: "member_not_rejected",
};
const MEMBER_RETIRED: Refused = Refused {
    status: 409,
    code: "member_retired",
};
const MEMBER_HAS_SESSIONS: Refused = Refused {
    status: 409,
    code: "member_has_sessions",
};
const NO_SUCH_PROVIDER: Refused = Refused {
    status: 404,
    code: "no_such_provider",
};
const NOT_CONTRIBUTED: Refused = Refused {
    status: 409,
    code: "not_contributed",
};
const LOGIN_NOT_REQUIRED: Refused = Refused {
    status: 409,
    code: "login_not_required",
};
const SESSION_ENDED: Refused = Refused {
    status: 409,
    code: "session_ended",
};

/// A level step of cloudspec's component `credential-pool` (`blocks/components.yaml`, format
/// `ess/38`) that the pool does not run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RefusedStep {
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
    /// Why the pool does not run it, a snake_case name.
    pub reason: &'static str,
}

impl RefusedStep {
    /// The record of the refused step (`cloudspec-step-refusal/1`, cloudspec a910c53,
    /// `docs/layers/runtime-ports.md` § Level steps): one JSON line with the keys `format`,
    /// `component`, `view`, `command`, `actor`, `every` and `reason`, in that order, and no other.
    pub fn record(&self) -> String {
        let text = |value: &str| Value::String(value.to_string()).to_string();
        format!(
            "{{\"format\":\"cloudspec-step-refusal/1\",\"component\":{},\"view\":{},\"command\":{},\"actor\":{},\"every\":{},\"reason\":{}}}",
            text(self.component),
            text(self.view),
            text(self.command),
            text(self.actor),
            text(self.every),
            text(self.reason)
        )
    }
}

/// The level steps of `credential-pool` the pool does not run, each written as its record on the
/// pool's standard error before it listens (cloudspec a910c53, `story:step-refusal-record`: a
/// runtime runs each step or writes its record). Reason `step_loop_deferred`: the ESS generators
/// of 0.99.21 refuse the step under that name, and the pool follows them. A `Pending` session stays
/// `Pending` until a caller sends `BindSession`, as the gateway does. Reason
/// `member_deliveries_not_served` (cloudspec 6be94bc, `story:member-secret-grants`): the two grant
/// steps read the member deliveries `weft.credentials.DeliverMemberSecret` writes, and no component
/// of weft accepts that command or serves those views, so there is no row to grant or revoke.
pub const REFUSED_STEPS: &[RefusedStep] = &[
    RefusedStep {
        component: "credential-pool",
        view: "weft.credentials.PendingSessions",
        command: "weft.credentials.BindSession",
        actor: "weft.actors.Instance",
        every: "PT1S",
        reason: "step_loop_deferred",
    },
    RefusedStep {
        component: "credential-pool",
        view: "weft.credentials.UngrantedDeliveries",
        command: "weft.secrets.GrantPlatformSecret",
        actor: "weft.actors.ControlPlane",
        every: "PT5S",
        reason: "member_deliveries_not_served",
    },
    RefusedStep {
        component: "credential-pool",
        view: "weft.credentials.RetiredGrants",
        command: "weft.secrets.RevokePlatformGrant",
        actor: "weft.actors.ControlPlane",
        every: "PT5S",
        reason: "member_deliveries_not_served",
    },
];

/// The pool's state: its members and sessions by id, and the providers it serves by id.
#[derive(Debug, Default)]
pub struct Pool {
    members: BTreeMap<String, Member>,
    sessions: BTreeMap<String, Session>,
    providers: BTreeMap<String, Provider>,
}

impl Pool {
    /// A pool that serves `providers` (`--providers`): a member with a `provider_id` names one of
    /// them.
    pub fn with_providers(providers: Vec<Provider>) -> Self {
        Self {
            providers: providers
                .into_iter()
                .map(|provider| (provider.provider_id.clone(), provider))
                .collect(),
            ..Self::default()
        }
    }

    /// Runs the command `name` with `input` at the time `now`: the outcome and the entity's row.
    ///
    /// # Errors
    ///
    /// The refusal of the domain or of the input.
    pub fn command(&mut self, name: &str, input: &Value, now: i64) -> Result<Value, Refused> {
        match name {
            "AddMember" => self.add_member(input),
            "RecordCredentialRejected" => self.record_credential_rejected(input),
            "ReinstateMember" => {
                let member = self.member_mut(input)?;
                if member.state != MemberState::Rejected {
                    return Err(MEMBER_NOT_REJECTED);
                }
                member.state = MemberState::Active;
                member.rejected_reason = None;
                member.rejected_at = None;
                Ok(answer("reinstated", member.row()))
            }
            "RetireMember" => self.retire_member(input),
            "RecordLimit" => {
                let remaining = int(input, "remaining")?;
                let resets_at = int(input, "resets_at")?;
                let windows = limit_windows(&input["windows"])?;
                let weekly_used_percent = optional_int(input, "weekly_used_percent")?;
                let limited_until = optional_int(input, "limited_until")?;
                let member = self.member_mut(input)?;
                member.remaining = remaining;
                member.resets_at = resets_at;
                member.windows = windows;
                member.weekly_used_percent = weekly_used_percent;
                member.limited_until = limited_until;
                Ok(answer("recorded", member.row()))
            }
            "RequireLogin" => {
                let retry_at = int(input, "retry_at")?;
                let member = self.member_mut(input)?;
                if member.state != MemberState::Active {
                    return Err(MEMBER_NOT_ACTIVE);
                }
                member.state = MemberState::LoginRequired;
                member.login_retry_at = Some(retry_at);
                Ok(answer("login-required", member.row()))
            }
            "CompleteLogin" => {
                let member = self.member_mut(input)?;
                if member.state != MemberState::LoginRequired {
                    return Err(LOGIN_NOT_REQUIRED);
                }
                member.state = MemberState::Active;
                member.login_retry_at = None;
                Ok(answer("logged-in", member.row()))
            }
            "QueueRequest" => {
                text(input, "model")?;
                let at = int(input, "at")?;
                let session = self.session_mut(input)?;
                if session.state == SessionState::Ended {
                    return Err(SESSION_ENDED);
                }
                session.last_seen = Some(at);
                Ok(answer("queued", session.row()))
            }
            "StartRequest" => {
                let member_id = text(input, "member_id")?;
                let model = text(input, "model")?;
                let queue_wait_ms = int(input, "queue_wait_ms")?;
                let session = self
                    .session_mut(input)
                    .ok()
                    .filter(|session| session.bound_to(&member_id))
                    .ok_or(NOT_BOUND)?;
                session.last_model = Some(model);
                session.queue_wait_ms = Some(queue_wait_ms);
                Ok(answer("started", session.row()))
            }
            "RecordRequest" => self.record_request(input),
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
            "Capacity" => Some(self.capacity()),
            _ => None,
        }
    }

    /// The view `Capacity`: one row per model over its `Active` members, ordered by model.
    fn capacity(&self) -> Value {
        let mut models: BTreeMap<&str, Vec<&Member>> = BTreeMap::new();
        for member in self.members.values() {
            if member.state == MemberState::Active {
                models.entry(&member.model).or_default().push(member);
            }
        }
        models
            .into_iter()
            .map(|(model, members)| {
                let usable: Vec<&&Member> = members
                    .iter()
                    .filter(|member| member.counted && member.limited_until.is_none())
                    .collect();
                json!({
                    "model": model,
                    "members_active": members.len(),
                    "live": members.iter().map(|member| member.live).sum::<i64>(),
                    "cap": members.iter().map(|member| member.cap).sum::<i64>(),
                    "free": members.iter().map(|member| member.cap - member.live).sum::<i64>(),
                    "remaining": members.iter().map(|member| member.remaining).sum::<i64>(),
                    "next_reset": members
                        .iter()
                        .filter(|member| member.remaining == 0)
                        .map(|member| member.resets_at)
                        .min(),
                    "usable_now": usable.len(),
                    "usable_with_weekly_room": usable
                        .iter()
                        .filter(|member| member.weekly_used_percent.is_none_or(|used| used < 100))
                        .count(),
                    "usable_in_use": usable.iter().filter(|member| member.live > 0).count(),
                    "weekly_room_percent": mean(
                        members
                            .iter()
                            .filter(|member| member.counted)
                            .filter_map(|member| member.weekly_used_percent)
                            .map(|used| 100 - used)
                    ),
                })
            })
            .collect()
    }

    /// `RecordCredentialRejected`: the member `Rejected` with the reason and the time, its `live`
    /// 0, and every session bound to it `Ended` with `credential_rejected` and nothing spent.
    fn record_credential_rejected(&mut self, input: &Value) -> Result<Value, Refused> {
        let reason = RejectionReason::parse(&text(input, "reason")?).ok_or(BAD_INPUT)?;
        let at = int(input, "at")?;
        let member = self.member_mut(input)?;
        if member.state != MemberState::Active {
            return Err(MEMBER_NOT_ACTIVE);
        }
        member.state = MemberState::Rejected;
        member.rejected_reason = Some(reason);
        member.rejected_at = Some(at);
        member.live = 0;
        let row = member.row();
        let member_id = member.member_id.clone();
        for session in self.sessions.values_mut() {
            if session.bound_to(&member_id) {
                session.state = SessionState::Ended;
                session.ended_reason = Some(SessionEndReason::CredentialRejected);
                session.tokens_spent = Some(0);
                session.invocations_spent = Some(0);
            }
        }
        Ok(answer("rejected", row))
    }

    /// `RetireMember`, in the domain's order: `has-sessions` while a session is bound to the
    /// member, then `retired` for an `Active` or `Rejected` member, else `retired-already`.
    fn retire_member(&mut self, input: &Value) -> Result<Value, Refused> {
        let member_id = text(input, "member_id")?;
        if self
            .sessions
            .values()
            .any(|session| session.bound_to(&member_id))
        {
            return Err(MEMBER_HAS_SESSIONS);
        }
        let member = self.members.get_mut(&member_id).ok_or(UNKNOWN_MEMBER)?;
        if member.state == MemberState::Retired {
            return Err(MEMBER_RETIRED);
        }
        member.state = MemberState::Retired;
        Ok(answer("retired", member.row()))
    }

    /// `AddMember`, in the domain's order: for a member with a `provider_id`, `no-such-provider`
    /// unless the pool serves that provider, then `provider-not-credentials` unless it contributes
    /// credentials (a provider of the file counts as `Ready`); then `added`, `Active`.
    fn add_member(&mut self, input: &Value) -> Result<Value, Refused> {
        let member = Member {
            member_id: text(input, "member_id")?,
            secret: text(input, "secret")?,
            model: text(input, "model")?,
            live: 0,
            cap: int(input, "cap")?,
            remaining: int(input, "remaining")?,
            resets_at: int(input, "resets_at")?,
            state: MemberState::Active,
            rejected_reason: None,
            rejected_at: None,
            provider_id: optional_text(input, "provider_id")?,
            counted: optional_bool(input, "counted")?.unwrap_or(true),
            in_flight_cap: optional_int(input, "in_flight_cap")?,
            windows: None,
            weekly_used_percent: None,
            limited_until: None,
            login_retry_at: None,
            last_outcome: None,
            last_model: None,
        };
        if let Some(provider_id) = &member.provider_id {
            let provider = self.providers.get(provider_id).ok_or(NO_SUCH_PROVIDER)?;
            if !provider.contributes_credentials() {
                return Err(NOT_CONTRIBUTED);
            }
        }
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

    fn session_mut(&mut self, input: &Value) -> Result<&mut Session, Refused> {
        let session_id = text(input, "session_id")?;
        self.sessions.get_mut(&session_id).ok_or(UNKNOWN_SESSION)
    }

    /// `RecordRequest`: the session's `attempts` and `rebinds` grow by the input's, its
    /// `last_model`, `queue_wait_ms`, `last_ttfb_ms` and `last_seen` are the input's, and the
    /// member the input names (none for a request the pool refused) takes the outcome and model.
    fn record_request(&mut self, input: &Value) -> Result<Value, Refused> {
        let member_id = optional_text(input, "member_id")?;
        let model = text(input, "model")?;
        let outcome = RequestOutcome::parse(&text(input, "outcome")?).ok_or(BAD_INPUT)?;
        let attempts = int(input, "attempts")?;
        let rebinds = int(input, "rebinds")?;
        let queue_wait_ms = int(input, "queue_wait_ms")?;
        let ttfb_ms = optional_int(input, "ttfb_ms")?;
        int(input, "duration_ms")?;
        let at = int(input, "at")?;
        let session = self.session_mut(input)?;
        session.attempts += attempts;
        session.rebinds += rebinds;
        session.last_model = Some(model.clone());
        session.queue_wait_ms = Some(queue_wait_ms);
        session.last_ttfb_ms = ttfb_ms;
        session.last_seen = Some(at);
        let row = session.row();
        if let Some(member) = member_id.and_then(|id| self.members.get_mut(&id)) {
            member.last_outcome = Some(outcome);
            member.last_model = Some(model);
        }
        Ok(answer("recorded", row))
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
            ended_reason: None,
            attempts: 0,
            rebinds: 0,
            queue_wait_ms: None,
            last_model: None,
            last_ttfb_ms: None,
            last_seen: None,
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
        if !self
            .members
            .values()
            .any(|member| member.active_for(&model))
        {
            session.state = SessionState::Held;
            session.held_until = None;
            return Ok(answer("held-no-active-member", session.row()));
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
                    .filter(|member| member.active_for(&model))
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
        session.ended_reason = Some(if expire {
            SessionEndReason::Expired
        } else {
            SessionEndReason::Ended
        });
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

/// The mean of `values` as a JSON number, `null` for none (an ESS `avg` with `skip_absent`).
fn mean(values: impl Iterator<Item = i64>) -> Value {
    let (sum, count) = values.fold((0_i64, 0_i64), |(sum, count), value| {
        (sum + value, count + 1)
    });
    if count == 0 {
        return Value::Null;
    }
    #[expect(clippy::cast_precision_loss, reason = "percent sums are small")]
    let mean = sum as f64 / count as f64;
    json!(mean)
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

/// An optional flag: absent or `null` is `None`; any other value that is not a boolean does not
/// read.
fn optional_bool(input: &Value, field: &str) -> Result<Option<bool>, Refused> {
    match &input[field] {
        Value::Null => Ok(None),
        value => value.as_bool().map(Some).ok_or(BAD_INPUT),
    }
}

/// The limit windows of a `RecordLimit` (`Optional<List<weft.credentials.LimitWindow>>`): absent
/// or `null` is `None`; otherwise a list whose every element reads as a window (`name`, `length`
/// and optional `model` texts, `used_percent` and `resets_at` integers, optional
/// `limited_until`), each kept with exactly those fields.
fn limit_windows(value: &Value) -> Result<Option<Value>, Refused> {
    if value.is_null() {
        return Ok(None);
    }
    let windows = value.as_array().ok_or(BAD_INPUT)?;
    windows
        .iter()
        .map(|window| {
            Ok(json!({
                "name": text(window, "name")?,
                "length": text(window, "length")?,
                "used_percent": int(window, "used_percent")?,
                "resets_at": int(window, "resets_at")?,
                "limited_until": optional_int(window, "limited_until")?,
                "model": optional_text(window, "model")?,
            }))
        })
        .collect::<Result<Vec<_>, _>>()
        .map(|windows| Some(Value::Array(windows)))
}

/// An optional text: absent or `null` is `None`; any other value that is not a string does not
/// read.
fn optional_text(input: &Value, field: &str) -> Result<Option<String>, Refused> {
    match &input[field] {
        Value::Null => Ok(None),
        value => value
            .as_str()
            .map(|text| Some(text.to_string()))
            .ok_or(BAD_INPUT),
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

/// Runs the program: `credential-pool --listen <address> [--members <file>] [--providers <file>]`.
/// The providers file is the control host's ([`crate::providers_file`]), read first: the providers
/// the pool serves. The members file is a JSON list of `AddMember` inputs (`member_id`, `secret`,
/// `model`, `cap`, `remaining`, `resets_at`, optional `provider_id`), each added before the pool
/// listens. Prints `listening <address>` once it listens and serves until it is ended.
///
/// # Errors
///
/// Arguments that do not read, a providers file that does not read, a members file that does not
/// read or whose member is refused, or an address that does not bind.
pub fn run(args: &[String]) -> io::Result<()> {
    let mut listen = None;
    let mut members = None;
    let mut providers = None;
    let mut words = args.iter();
    while let Some(word) = words.next() {
        match (word.as_str(), words.next()) {
            ("--listen", Some(value)) => listen = Some(value.clone()),
            ("--members", Some(value)) => members = Some(value.clone()),
            ("--providers", Some(value)) => providers = Some(value.clone()),
            _ => return Err(usage(&format!("unknown argument or missing value {word}"))),
        }
    }
    let listen = listen.ok_or_else(|| usage("--listen <address> is required"))?;
    let mut state = match providers {
        Some(path) => Pool::with_providers(providers_file::read(&path)?),
        None => Pool::default(),
    };
    if let Some(path) = members {
        load_members(&mut state, &path)?;
    }
    for step in REFUSED_STEPS {
        eprintln!("{}", step.record());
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
        format!("{message}; usage: credential-pool --listen <address> [--members <file>] [--providers <file>]"),
    )
}
