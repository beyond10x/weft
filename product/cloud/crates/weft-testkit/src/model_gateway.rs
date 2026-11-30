//! `model-gateway`: the contract `model_endpoint/1` served over HTTP/JSON as the part `gateway` of
//! the architecture `model-gateway-host`, over a [`crate::credential_pool`], its providers and,
//! with `--local`, the local model runtime (the part `local-models`, cloudspec 25a0a68).
//!
//! Routes: cloudspec's target model (`architectures/model-gateway.yaml`) gives the gateway routes,
//! each a model name, an upstream (`hosted` or `local`) and the name the upstream knows the model
//! by; on the host the routes are the gateway program's configuration. `--local-models` names the
//! local routes as a comma list of `<name>@<version>[=<runtime model>]` (the runtime model defaults
//! to `<name>`); every other model goes to the hosted provider through the pool. A local route
//! wins over a pool member of the same model.
//!
//! Paths:
//!
//! - `GET /models` (list_models): `200 {"models": [{"name": .., "version": .., "upstream": ..}]}`,
//!   ordered. The models are those of the pool's members (view `Members`; a member's `model` is
//!   `<name>@<version>`, split at its last `@`; a model without `@`, a provider's model id such as
//!   `claude-sonnet-5-5`, is listed and invoked as version `latest`, [`listed_model`]) and the
//!   local routes; `upstream` is `local` for a local route (which wins over a member of the same
//!   model) and `hosted` for the others, the route the console's model gateway page shows.
//! - `POST /invoke` (invoke) with `{"model": .., "version": .., "input": "<text>"}` or, passed
//!   through to the provider, `{"model": .., "version": .., "messages": [..], "max_tokens": ..}`
//!   (`max_tokens` optional, default 1024): `200 {"output": .., "input_tokens": ..,
//!   "output_tokens": .., "session_id": .., "member_id": ..}`; for a local model `session_id` and
//!   `member_id` are `null`.
//! - `POST /invoke_streaming` (invoke_streaming), the same input: `200`, `application/x-ndjson`,
//!   lines `{"chunk": ..}` and last the token counts with the session and member. The provider is
//!   called with a request and response, so the whole output is one chunk.
//!
//! The contract's refusals answer `{"refusal": "<code>"}`: `model_unknown` (`404`, no member of
//! the pool serves `<name>@<version>` and no local route names it), `input_too_large` (`413`, an
//! `input` text, or the JSON of `messages`, over `--max-input-bytes`), `limit_exceeded` (`429`, the
//! pool held the session or the provider answered `429` twice; the answer adds `session_id` and
//! `held_until`, and after a provider's `429` the header `Retry-After`), `timeout` (`504`, the
//! provider or the local runtime did not answer within `--timeout-ms`). Other failures answer
//! `{"error": "<code>"}`: `bad_request` (`400`), `pool_failed` (`502`), `provider_failed` (`502`),
//! `local_failed` (`502`), `pod_failed` (`502`), `pod_starting` (`503`), `credential_missing`
//! (`500`, naming the secret and its variable, never a value).
//!
//! A pod route (`story:runpod-idle-scale-down`): each pod of a runpod provider's `settings.pods`
//! in `--providers` routes its model `<name>@<version>` to the pod's OpenAI-compatible endpoint
//! (its `base_url`, else `https://<pod id>-8000.proxy.runpod.net/v1`): `POST
//! <endpoint>/chat/completions` with `<name>` as the model, as a local invocation, with no pool
//! session; a failure answers `pod_failed`. A pod whose entry names `key_secret`
//! (`story:runpod-pod-command`: the API key its vLLM server takes) is called, and asked whether it
//! answers, with `Authorization: Bearer <key>` from the gateway's variable of that secret
//! ([`variable_of`]); while that variable is unset or empty a request answers `500`
//! `credential_missing` with the secret and the variable, without calling the pod. A pod without
//! it gets no `Authorization` header. A local route wins over a pod
//! route, and a pod route over a pool member of the same model. `/models` lists the model as
//! `hosted`, and `/stats` counts it under the route `hosted` with no member. With the provider's
//! `scale_down` enabled, one thread checks every pod each [`POD_TICK`]: a pod no request called for
//! `idle_seconds` is stopped (`podStop`, never terminated; its volume stays), and the next request
//! for it resumes it (`podResume`, sent once for all requests that wait) and waits until
//! `GET <endpoint>/models` answers `200`, at most `resume_seconds` from its arrival; past that it
//! answers `503` `pod_starting`. The gateway does not take a pod to run: when it starts, and when
//! the file adds a pod, that thread reads the pod's `desiredStatus` once (`pod(input: {podId})`,
//! read-only, one line `pod_status`), and a pod that reads `EXITED` is resumed by its first
//! request. A request whose call finds the pod down (no connection, or `502`, `503` or `404`,
//! Runpod's proxy's answers for a pod that does not run) while the pod does not answer
//! `GET <endpoint>/models` takes the same resume path (one line `pod_down`) and calls the pod once
//! more, instead of answering `pod_failed`. Each stop and resume is one line on standard error,
//! `pod_stopped` or `pod_resumed`, with the pod, the model, the reason and the idle seconds;
//! `pod_resumed` also names `providers_digest`, the digest of the providers file the request was
//! routed by. The Runpod key is the gateway's variable of the provider's `secret`
//! ([`variable_of`]). Without `scale_down`, or with `enabled: false`, the gateway never calls
//! Runpod. It never creates or removes a pod. A build with debug assertions, the one the tests
//! run, takes a shorter second for `idle_seconds` and `resume_seconds` and a shorter
//! [`POD_TICK`] from its environment when they are set ([`Pacing`],
//! `story:test-step-timer-waits`); a release build never reads them.
//!
//! The gateway follows `--providers` while it runs (`story:gateway-reloads-pods`, [`Followed`]):
//! it reads the file again before each request and every [`POD_TICK`], and changed bytes take
//! effect for the next request without a restart. The pod routes and the claude providers' CLIs
//! are built again; a pod whose route did not change keeps its stop-and-resume state, a changed
//! one starts over as at the gateway's start, and a pod the file no longer names is dropped (one
//! line `pod_route_dropped`): the gateway never calls, stops or resumes it again. At start one line
//! `providers_read digest=<sha256>` names the SHA-256 of the file's bytes, in lower-case hex; each
//! change taken is one line `providers_reloaded digest=<sha256>`. A changed file that does not read
//! (`providers_unreadable error=…`) or that the parser refuses (`providers_refused digest=<sha256>
//! error=…`) keeps the routes of the last file taken; each is logged once for the same bytes.
//!
//! A local invocation: no credential and no pool session. The local runtime is called at its
//! OpenAI-compatible chat endpoint, the one Ollama serves beside its native API (and other local
//! runtimes with it): `POST <local>/v1/chat/completions` with `{"model": <runtime model>,
//! "messages", "max_tokens", "stream": false}` and no `Authorization` header (a message's list of
//! `text` blocks becomes its text); the output is the content of the first choice's message, the
//! token counts the answer's `usage.prompt_tokens` and `usage.completion_tokens`.
//!
//! A remote invocation: `OpenSession` and `BindSession` (with `used_at`, the gateway's clock) at
//! the pool. Held: `limit_exceeded`, and the session stays held (the domain's `ReleaseSession`
//! refuses until its reset). Bound: the member's credential is the gateway's environment variable
//! [`variable_of`] the member's secret, the secret's name in upper snake case (`model-credential-a`
//! is `MODEL_CREDENTIAL_A`; the node reads `credentials.env` into the environment, and weft writes
//! a granted secret there at the start, `story:local-weft-secret-delivery`). A variable that is
//! unset or empty is no credential: the invocation answers `credential_missing` with the secret
//! and the variable, before `CountSession` and without calling the provider;
//! `CountSession` counts the bound session; the provider is called (a member of a claude provider
//! through the Claude Code CLI, below; a member without a provider at `--provider`) as the
//! Anthropic Messages API, `POST <provider>/v1/messages` with `Authorization: Bearer
//! <credential>`, `anthropic-version: 2023-06-01`, `anthropic-beta: oauth-2025-04-20` and
//! `{"model": <name>, "max_tokens", "messages"}` (an `input` text becomes one user message); the
//! output is the text of the answer's `text` blocks, the token counts its `usage.input_tokens` and
//! `usage.output_tokens`. After the
//! provider's answer the gateway ends the session (`EndSession` with the invocation's tokens and
//! one invocation), which lowers the member's `live` by one and its `remaining` by those tokens; a
//! provider call that failed or timed out ends the session too, with no tokens, so the member's
//! `live` does not stay raised. `cap` therefore bounds a member's sessions at one time, not its
//! invocations.
//!
//! The provider called (`story:provider-members-in-pool`, `story:claude-provider-via-cli`): a
//! member whose row names a `provider_id` of a claude provider of `--providers <file>`, the
//! control host's providers file, is called by running that provider's Claude Code CLI
//! (`settings.cli`, default `claude` on the gateway's `PATH`) headless, as [`call_cli`] has it:
//! `claude -p --output-format json --model <name> --no-session-persistence --tools ""
//! --strict-mcp-config --setting-sources "" --disable-slash-commands`, the member's credential in
//! `CLAUDE_CODE_OAUTH_TOKEN`, the prompt on standard input, in an empty directory of its own, with
//! no system prompt of weft's own; the output is the JSON result's `result`, the token counts its
//! `usage.input_tokens` and `usage.output_tokens`. A member without a `provider_id` is called at
//! `--provider`. A `provider_id` the file gives no claude CLI answers `provider_failed`, before the
//! credential is read and the session counted. The CLI's error after the API refused the
//! credential (`401`, `403`) counts as the provider's `401`, after a limit (`429`) as its `429`
//! without `Retry-After` ([`cli_outcome`]).
//!
//! A provider that answers `401` or `403` refused the member's credential (cloudspec a910c53,
//! `story:credential-member-state`): the gateway sends `RecordCredentialRejected {member_id,
//! reason, at}` (reason `expired` or `revoked` when the provider's error message says so, else
//! `unauthorized`; `at` the gateway's clock), which moves the member `Rejected` and ends its
//! session with nothing spent, so the gateway sends no `EndSession` for it. The invocation then
//! opens a new session, which the pool binds to another `Active` member or holds; held, it
//! answers `limit_exceeded` (with no `held_until` when no member of the model is `Active`). A
//! line `credential_rejected` with the session, member, model and reason goes to standard error.
//! A provider that answers `429` rate limited the member: the gateway sends `RecordLimit
//! {member_id, remaining: 0, resets_at}` (`resets_at` the gateway's clock plus the seconds of the
//! provider's `Retry-After` header, 60 when it is absent or not a number), so the pool binds no
//! session to the member before then, and ends the session with nothing spent. The invocation then
//! opens a new session once more, which the pool binds to another member or holds. Held, or limited
//! by the provider a second time, it answers `429` `limit_exceeded` with the session, `held_until`
//! (the pool's: the hold's, or after a second `429` the earliest `next_reset` of the model's
//! `Capacity` row) and the header `Retry-After` with the seconds of the provider's last `429`; it
//! retries at most once after a `429`. A line `provider_limited` with the session, member, model and
//! those seconds goes to standard error, and one with the status and the error's `type` (never its
//! message, the body or the credential). `/stats` counts the request once, by the status the client
//! got; each provider call is one of its `attempts`.
//! Standard error gets one line per invocation with its route or its session and member, the model
//! and the token counts, never the input, the output or a credential.
//!
//! The probe and the counters (`story:gateway-probe-and-counters`):
//!
//! - `POST /probe` with `{"model": .., "version": ..}`: one invocation of the model with the fixed
//!   short input [`PROBE_INPUT`], through its route as `POST /invoke` takes it, answered with that
//!   invocation's status and `{"model", "route", "status", "ttfb_ms", "member", "attempts",
//!   "duration_ms"}`, the token counts when it answered `200`, and its `refusal` or `error`
//!   otherwise. `route` (`local` or `hosted`) is absent when the invocation took no route (an
//!   unknown model, a pool that failed before the route was known), `member` when no session was
//!   bound to a member (local, held before any provider call; after a provider's `429` it is the
//!   member last called). A body without `model` and `version` answers
//!   `400` `bad_request`.
//! - `GET /stats`: the counters of [`Stats`], kept in memory, under the names of
//!   [`stats_fields`]: the KPI ids of the contract `model_endpoint` (cloudspec 7cc0c24) without
//!   their prefix (`requests`, `success`, `client_error`, `throttled`, `server_error`, `timeouts`,
//!   `in_flight`, `time_to_first_byte_p50` and `_p95`, `duration_p50` and `_p95`, `latency_p99`,
//!   `first_token_latency_p99`), `queued` (`credential_pool.queued`), the counts per minute and
//!   per route by status class, and the recent requests. `POST /invoke`, `POST /invoke_streaming` and `POST /probe` are counted;
//!   `GET /models` and `GET /stats` are not. A request is in flight from its arrival to its answer.
//!   The gateway answers each request on a thread of its own and queues none, so `queued` is 0.
//!   The time to first byte is the gateway's view: from a request's arrival to the first byte of
//!   the last answer of the provider or the local runtime, which answer whole (a request and its
//!   response), or to the gateway's own answer when it called neither.

use std::collections::{BTreeMap, VecDeque};
use std::fmt;
use std::io;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use weft_platform::providers::{claude, runpod, PlainHttp, Secret};

use crate::http_json::{self, Answer, Request, Response};
use crate::providers_file;

/// How long a call to the pool may take.
const POOL_LIMIT: Duration = Duration::from_secs(10);

/// What the gateway was started with.
#[derive(Debug, Clone)]
pub struct Config {
    /// The pool's base URL.
    pub pool: String,
    /// The provider's base URL, for a member without a provider.
    pub provider: String,
    /// The routes of `--providers`, followed while the gateway runs ([`Followed`]).
    pub routes: Arc<Followed>,
    /// The local model runtime's base URL.
    pub local: Option<String>,
    /// The local routes: `<name>@<version>` to the name the local runtime knows the model by.
    pub local_models: BTreeMap<String, String>,
    /// The largest input taken, in bytes.
    pub max_input_bytes: usize,
    /// How long the provider may take to answer.
    pub timeout: Duration,
}

/// The routes of one read of the providers file.
#[derive(Debug, Default)]
pub struct Routes {
    /// The Claude Code CLI the gateway runs for a member of each provider of `--providers` that it
    /// calls, by provider id: the claude providers' `settings.cli` ([`provider_routes`]).
    pub providers: BTreeMap<String, String>,
    /// The pod routes: `<name>@<version>` to the Runpod pod that serves it ([`pod_routes`]).
    pub pods: BTreeMap<String, Arc<PodRoute>>,
    /// The SHA-256 of the file's bytes, in lower-case hex ([`digest_of`]); `-` without a file.
    pub digest: String,
}

/// The providers file the gateway follows (`story:gateway-reloads-pods`): the routes of the last
/// bytes it took, and what the last read gave.
#[derive(Debug)]
pub struct Followed {
    /// The file; none without `--providers`.
    path: Option<String>,
    /// The last read: its bytes, taken or refused, or why it did not read. A read that gives the
    /// same is not looked at again.
    last: Mutex<Option<Result<Vec<u8>, String>>>,
    /// The routes of the last bytes taken.
    routes: Mutex<Arc<Routes>>,
    /// The clock of the pods' scale-down and of the following thread.
    pacing: Pacing,
}

/// The SHA-256 of `bytes`, in lower-case hex.
pub fn digest_of(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Followed {
    /// No providers file: no claude provider, no pod route, nothing to follow.
    pub fn none() -> Self {
        Self {
            path: None,
            last: Mutex::new(None),
            routes: Mutex::new(Arc::new(Routes {
                digest: "-".to_owned(),
                ..Routes::default()
            })),
            pacing: Pacing::default(),
        }
    }

    /// The providers file at `path`, read now (one log line `providers_read`), its pods paced by
    /// `pacing`.
    ///
    /// # Errors
    ///
    /// A file that does not read, or one the control host's parser refuses
    /// ([`providers_file::parse`]).
    pub fn open(path: &str, pacing: Pacing) -> io::Result<Self> {
        let bytes = std::fs::read(path)
            .map_err(|error| io::Error::new(error.kind(), format!("{path}: {error}")))?;
        let read = providers_file::parse(path, &bytes)?;
        let digest = digest_of(&bytes);
        eprintln!("providers_read digest={digest}");
        let routes = Routes {
            providers: provider_routes(&read),
            pods: pod_routes(&read, &BTreeMap::new(), pacing),
            digest,
        };
        Ok(Self {
            path: Some(path.to_owned()),
            last: Mutex::new(Some(Ok(bytes))),
            routes: Mutex::new(Arc::new(routes)),
            pacing,
        })
    }

    /// The routes of the file as it is now: the file is read again first ([`Followed::follow`]).
    pub fn current(&self) -> Arc<Routes> {
        self.follow();
        Arc::clone(&locked(&self.routes))
    }

    /// Reads the file again. Bytes unlike the last read that the parser takes replace the routes
    /// (one line `providers_reloaded`, and one line `pod_route_dropped` per pod the new file no
    /// longer names); a route that did not change is kept with its state ([`pod_routes`]). Bytes
    /// it refuses, or a read that fails, keep the routes, with one log line.
    fn follow(&self) {
        let Some(path) = &self.path else {
            return;
        };
        let read = std::fs::read(path).map_err(|error| format!("{path}: {error}"));
        let mut last = locked(&self.last);
        if last.as_ref() == Some(&read) {
            return;
        }
        *last = Some(read.clone());
        let bytes = match read {
            Ok(bytes) => bytes,
            Err(error) => {
                eprintln!("providers_unreadable error={error}");
                return;
            }
        };
        let digest = digest_of(&bytes);
        let read = match providers_file::parse(path, &bytes) {
            Ok(read) => read,
            Err(error) => {
                eprintln!("providers_refused digest={digest} error={error}");
                return;
            }
        };
        let mut routes = locked(&self.routes);
        let pods = pod_routes(&read, &routes.pods, self.pacing);
        for (model, route) in &routes.pods {
            if !pods.values().any(|kept| kept.pod.id == route.pod.id) {
                eprintln!("pod_route_dropped pod={} model={model}", route.pod.id);
            }
        }
        *routes = Arc::new(Routes {
            providers: provider_routes(&read),
            pods,
            digest: digest.clone(),
        });
        drop(routes);
        drop(last);
        eprintln!("providers_reloaded digest={digest}");
    }
}

/// The defaults of `--max-input-bytes` and `--timeout-ms`, and of `max_tokens` of an invocation.
const DEFAULT_MAX_INPUT_BYTES: usize = 1024 * 1024;
const DEFAULT_TIMEOUT_MS: u64 = 60_000;
const DEFAULT_MAX_TOKENS: i64 = 1024;

/// The headers of the Messages API the provider is called with.
const ANTHROPIC_VERSION: &str = "2023-06-01";
const ANTHROPIC_BETA: &str = "oauth-2025-04-20";
/// The seconds a member stays limited after a provider's `429` without a `Retry-After` header in
/// seconds.
const DEFAULT_RETRY_AFTER_SECONDS: u64 = 60;

/// A finished invocation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invoked {
    /// The provider's output.
    pub output: String,
    /// The input tokens the provider counted.
    pub input_tokens: i64,
    /// The output tokens the provider counted.
    pub output_tokens: i64,
    /// The pool's session; none for a local model.
    pub session_id: Option<String>,
    /// The member the session was bound to; none for a local model.
    pub member_id: Option<String>,
}

fn refusal(status: u16, code: &str) -> Response {
    Response::json(status, &json!({"refusal": code}))
}

fn error(status: u16, code: &str) -> Response {
    Response::json(status, &json!({"error": code}))
}

/// Answers one request (the paths of the module documentation), counting the invocations and
/// probes in `stats`.
pub fn route(config: &Config, stats: &Stats, request: &Request) -> Response {
    match (request.method.as_str(), request.path.as_str()) {
        ("GET", "/models") => match list_models(config) {
            Ok(models) => Response::json(200, &json!({ "models": models })),
            Err(response) => response,
        },
        ("GET", "/stats") => Response::json(200, &stats.snapshot(now())),
        ("POST", "/invoke") => counted(stats, false, |trace| {
            match invoke(config, &request.body, trace) {
                Ok(done) => Response::json(
                    200,
                    &json!({
                        "output": done.output, "input_tokens": done.input_tokens,
                        "output_tokens": done.output_tokens, "session_id": done.session_id,
                        "member_id": done.member_id,
                    }),
                ),
                Err(response) => response,
            }
        }),
        ("POST", "/invoke_streaming") => counted(stats, true, |trace| {
            match invoke(config, &request.body, trace) {
                Ok(done) => {
                    let chunk = json!({ "chunk": done.output });
                    let end = json!({
                        "input_tokens": done.input_tokens, "output_tokens": done.output_tokens,
                        "session_id": done.session_id, "member_id": done.member_id,
                    });
                    Response {
                        status: 200,
                        content_type: "application/x-ndjson",
                        headers: Vec::new(),
                        body: format!("{chunk}\n{end}\n").into_bytes(),
                    }
                }
                Err(response) => response,
            }
        }),
        ("POST", "/probe") => counted(stats, false, |trace| probe(config, &request.body, trace)),
        _ => error(404, "not_found"),
    }
}

/// What the counters keep of one request besides its answer, filled in as it is answered.
#[derive(Debug)]
struct Trace {
    started: Instant,
    route: Option<Route>,
    model: Option<String>,
    member: Option<String>,
    attempts: u32,
    /// From `started` to the first byte of the last upstream answer.
    first_byte: Option<Duration>,
}

impl Trace {
    fn new() -> Self {
        Self {
            started: Instant::now(),
            route: None,
            model: None,
            member: None,
            attempts: 0,
            first_byte: None,
        }
    }

    /// An upstream call starts: one more attempt.
    fn attempt(&mut self) {
        self.attempts += 1;
    }

    /// The upstream answered, or failed to: its first byte is here.
    fn answered(&mut self) {
        self.first_byte = Some(self.started.elapsed());
    }

    /// The time to first byte and the duration so far, in milliseconds.
    fn times(&self) -> (u64, u64) {
        let duration = self.started.elapsed();
        (
            millis(self.first_byte.unwrap_or(duration)),
            millis(duration),
        )
    }
}

fn millis(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

/// Answers a counted request with `answer`: in flight while it runs, then recorded in `stats`
/// with its route, member, model, status, attempts and times; `streaming` for `POST /invoke_streaming`.
fn counted(
    stats: &Stats,
    streaming: bool,
    answer: impl FnOnce(&mut Trace) -> Response,
) -> Response {
    let _in_flight = stats.enter();
    let at = now();
    let mut trace = Trace::new();
    let response = answer(&mut trace);
    let (ttfb_ms, duration_ms) = trace.times();
    stats.record(Done {
        at,
        route: trace.route,
        member: trace.member,
        model: trace.model,
        status: response.status,
        attempts: trace.attempts,
        ttfb_ms,
        duration_ms,
        streaming,
    });
    response
}

/// `POST /probe` (the module documentation): one invocation with [`PROBE_INPUT`], answered with
/// its status, route, times, member and attempts.
fn probe(config: &Config, body: &[u8], trace: &mut Trace) -> Response {
    let input: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
    let (Some(name), Some(version)) = (input["model"].as_str(), input["version"].as_str()) else {
        return error(400, "bad_request");
    };
    let model = format!("{name}@{version}");
    let invocation = json!({
        "model": name, "version": version, "input": PROBE_INPUT, "max_tokens": PROBE_MAX_TOKENS,
    });
    let result = invoke(config, invocation.to_string().as_bytes(), trace);
    let (ttfb_ms, duration_ms) = trace.times();
    let mut answer = json!({"model": model, "attempts": trace.attempts, "ttfb_ms": ttfb_ms, "duration_ms": duration_ms});
    if let Some(route) = trace.route {
        answer["route"] = json!(route.as_str());
    }
    if let Some(member) = &trace.member {
        answer["member"] = json!(member);
    }
    let mut headers = Vec::new();
    let status = match result {
        Ok(done) => {
            answer["input_tokens"] = json!(done.input_tokens);
            answer["output_tokens"] = json!(done.output_tokens);
            200
        }
        Err(response) => {
            let refused: Value = serde_json::from_slice(&response.body).unwrap_or(Value::Null);
            for field in ["refusal", "error"] {
                if let Some(code) = refused[field].as_str() {
                    answer[field] = json!(code);
                }
            }
            headers = response.headers;
            response.status
        }
    };
    answer["status"] = json!(status);
    let mut response = Response::json(status, &answer);
    response.headers = headers;
    response
}

fn pool_call(config: &Config, method: &str, path: &str, body: &Value) -> Result<Answer, Response> {
    let bytes = if method == "GET" {
        Vec::new()
    } else {
        body.to_string().into_bytes()
    };
    http_json::request(&config.pool, method, path, &[], &bytes, POOL_LIMIT).map_err(|failure| {
        eprintln!("pool_failed path={path} error={failure}");
        error(502, "pool_failed")
    })
}

fn pool_json(config: &Config, method: &str, path: &str, body: &Value) -> Result<Value, Response> {
    let answer = pool_call(config, method, path, body)?;
    if answer.status != 200 {
        eprintln!("pool_failed path={path} status={}", answer.status);
        return Err(error(502, "pool_failed"));
    }
    serde_json::from_slice(&answer.body).map_err(|_| error(502, "pool_failed"))
}

fn members(config: &Config) -> Result<Vec<Value>, Response> {
    let rows = pool_json(config, "GET", "/views/Members", &Value::Null)?;
    Ok(rows.as_array().cloned().unwrap_or_default())
}

fn list_models(config: &Config) -> Result<Vec<Value>, Response> {
    let rows = members(config)?;
    let split = |model: &str| match listed_model(model).rsplit_once('@') {
        Some((name, version)) => (name.to_string(), version.to_string()),
        None => (model.to_string(), String::new()),
    };
    // Members first, then the local routes over them: a local route wins over a member.
    let mut models: BTreeMap<(String, String), &str> = BTreeMap::new();
    for model in rows.iter().filter_map(|row| row["model"].as_str()) {
        models.insert(split(model), "hosted");
    }
    for model in config.routes.current().pods.keys() {
        models.insert(split(model), "hosted");
    }
    for model in config.local_models.keys() {
        models.insert(split(model), "local");
    }
    Ok(models
        .into_iter()
        .map(|((name, version), upstream)| {
            json!({"name": name, "version": version, "upstream": upstream})
        })
        .collect())
}

fn next_session_id() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_nanos())
        .unwrap_or(0);
    format!(
        "gw-{}-{nanos:x}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::SeqCst)
    )
}

/// One invocation (the steps of the module documentation), its route, model, member and upstream
/// calls written into `trace` as it goes.
///
/// # Errors
///
/// The answer of a refusal or failure.
fn invoke(config: &Config, body: &[u8], trace: &mut Trace) -> Result<Invoked, Response> {
    let input: Value = serde_json::from_slice(body).map_err(|_| error(400, "bad_request"))?;
    let (Some(name), Some(version)) = (input["model"].as_str(), input["version"].as_str()) else {
        return Err(error(400, "bad_request"));
    };
    trace.model = Some(format!("{name}@{version}"));
    let messages = match (&input["messages"], input["input"].as_str()) {
        (Value::Array(messages), _) => Value::Array(messages.clone()),
        (Value::Null, Some(text)) => json!([{"role": "user", "content": text}]),
        _ => return Err(error(400, "bad_request")),
    };
    let size = match input["input"].as_str() {
        Some(text) if input["messages"].is_null() => text.len(),
        _ => messages.to_string().len(),
    };
    if size > config.max_input_bytes {
        return Err(refusal(413, "input_too_large"));
    }
    let max_tokens = input["max_tokens"].as_i64().unwrap_or(DEFAULT_MAX_TOKENS);
    let model = format!("{name}@{version}");
    if let (Some(local), Some(runtime_model)) = (&config.local, config.local_models.get(&model)) {
        trace.route = Some(Route::Local);
        trace.attempt();
        let invoked = invoke_local(config, local, &model, runtime_model, &messages, max_tokens);
        trace.answered();
        return invoked;
    }
    // The routes of the providers file as it is now: a pod it no longer names is not called.
    let routes = config.routes.current();
    if let Some(pod) = routes.pods.get(&model) {
        trace.route = Some(Route::Hosted);
        return invoke_pod_route(
            config,
            pod,
            &routes.digest,
            &model,
            &messages,
            max_tokens,
            trace,
        );
    }
    let provider_body = json!({"model": name, "max_tokens": max_tokens, "messages": messages});
    let rows = members(config)?;
    // The pool's name of the model: the member's `model` that is listed as `<name>@<version>`.
    let Some(model) = rows
        .iter()
        .filter_map(|row| row["model"].as_str())
        .find(|pool_model| listed_model(pool_model) == model)
        .map(str::to_string)
    else {
        return Err(refusal(404, "model_unknown"));
    };
    trace.route = Some(Route::Hosted);

    // Each member the provider refuses is rejected and leaves the model's Active members, so the
    // loop ends within one round per member: bound to a member that answers, or held. A member
    // the provider limits is not bound again before its reset, and the second limit ends the loop.
    // `limited` is the `Retry-After` seconds of this invocation's provider `429`.
    let mut limited: Option<u64> = None;
    for _ in 0..=rows.len() {
        let session_id = next_session_id();
        let session = json!({"session_id": session_id, "model": model});
        pool_json(config, "POST", "/commands/OpenSession", &session)?;
        let bind = json!({"session_id": session_id, "model": model, "used_at": now()});
        let bound = pool_json(config, "POST", "/commands/BindSession", &bind)?;
        if bound["outcome"] != "bound" {
            if limited.is_none() {
                // Held before any provider call: no member served the request. After a `429` the
                // member the provider limited stays the request's member.
                trace.member = None;
            }
            let held_until = bound["row"]["held_until"].clone();
            eprintln!("refused session={session_id} model={model} refusal=limit_exceeded");
            let refused = Response::json(
                429,
                &json!({"refusal": "limit_exceeded", "session_id": session_id, "held_until": held_until}),
            );
            return Err(match limited {
                Some(seconds) => refused.with_header("Retry-After", &seconds.to_string()),
                None => refused,
            });
        }
        let member_id = bound["row"]["member_id"]
            .as_str()
            .ok_or_else(|| error(502, "pool_failed"))?
            .to_string();
        trace.member = Some(member_id.clone());
        let row = rows
            .iter()
            .find(|row| row["member_id"] == member_id.as_str())
            .ok_or_else(|| error(502, "pool_failed"))?;
        let secret = row["secret"]
            .as_str()
            .ok_or_else(|| error(502, "pool_failed"))?
            .to_string();
        let upstream = upstream_of(config, &routes, row, &session_id, &member_id)?;
        let variable = variable_of(&secret);
        let Some(credential) = std::env::var_os(&variable)
            .and_then(|value| value.into_string().ok())
            .filter(|value| !value.is_empty())
        else {
            eprintln!(
                "credential_missing session={session_id} member={member_id} secret={secret} variable={variable}"
            );
            return Err(Response::json(
                500,
                &json!({"error": "credential_missing", "secret": secret, "variable": variable}),
            ));
        };
        pool_json(
            config,
            "POST",
            "/commands/CountSession",
            &json!({ "member_id": member_id }),
        )?;

        trace.attempt();
        let provider_answer = match upstream {
            Upstream::Http(endpoint) => {
                call_provider(config, endpoint, &credential, &provider_body)
            }
            Upstream::Cli(program) => call_cli(config, program, &credential, name, &messages),
        };
        trace.answered();
        let called = match provider_answer {
            Err(Failed::Rejected(reason)) => {
                record_rejected(config, &member_id, reason)?;
                eprintln!(
                    "credential_rejected session={session_id} member={member_id} model={model} reason={reason}"
                );
                continue;
            }
            Err(Failed::Limited(seconds)) => {
                let resets_at = now().saturating_add(i64::try_from(seconds).unwrap_or(i64::MAX));
                record_limit(config, &member_id, resets_at)?;
                end_session(config, &session_id, &member_id, 0)?;
                eprintln!(
                    "provider_limited session={session_id} member={member_id} model={model} retry_after={seconds}"
                );
                if limited.replace(seconds).is_none() {
                    continue;
                }
                let held_until = next_reset(config, &model)?;
                return Err(Response::json(
                    429,
                    &json!({"refusal": "limit_exceeded", "session_id": session_id, "held_until": held_until}),
                )
                .with_header("Retry-After", &seconds.to_string()));
            }
            Err(Failed::Answer(response)) => Err(response),
            Ok(answer) => Ok(answer),
        };
        let tokens = called
            .as_ref()
            .map_or(0, |(_, input_tokens, output_tokens)| {
                input_tokens + output_tokens
            });
        let ended = end_session(config, &session_id, &member_id, tokens);
        let (output, input_tokens, output_tokens) = called?;
        ended?;
        eprintln!(
            "invoke session={session_id} member={member_id} model={model} input_tokens={input_tokens} output_tokens={output_tokens}"
        );
        return Ok(Invoked {
            output,
            input_tokens,
            output_tokens,
            session_id: Some(session_id),
            member_id: Some(member_id),
        });
    }
    eprintln!("provider_failed model={model} error=every_member_rejected");
    Err(error(502, "provider_failed"))
}

/// Records at the pool that the provider limited `member_id` until `resets_at` (`RecordLimit`
/// with `remaining` 0), so the pool binds no session to it before then.
fn record_limit(config: &Config, member_id: &str, resets_at: i64) -> Result<(), Response> {
    let input = json!({"member_id": member_id, "remaining": 0, "resets_at": resets_at});
    pool_json(config, "POST", "/commands/RecordLimit", &input)?;
    Ok(())
}

/// The pool's earliest reset of a limited member of `model` (`next_reset` of its `Capacity`
/// row), `null` when it names none.
fn next_reset(config: &Config, model: &str) -> Result<Value, Response> {
    let rows = pool_json(config, "GET", "/views/Capacity", &Value::Null)?;
    Ok(rows
        .as_array()
        .and_then(|rows| rows.iter().find(|row| row["model"] == model))
        .map_or(Value::Null, |row| row["next_reset"].clone()))
}

/// Records at the pool that the provider refused `member_id`'s credential
/// (`RecordCredentialRejected`, at the gateway's clock): the member is `Rejected` and the session
/// bound to it ends with nothing spent. A member another call rejected first (`member_not_active`)
/// is rejected already.
fn record_rejected(config: &Config, member_id: &str, reason: &str) -> Result<(), Response> {
    let input = json!({"member_id": member_id, "reason": reason, "at": now()});
    let path = "/commands/RecordCredentialRejected";
    let answer = pool_call(config, "POST", path, &input)?;
    let not_active = || {
        serde_json::from_slice::<Value>(&answer.body)
            .is_ok_and(|body| body["error"] == "member_not_active")
    };
    if answer.status == 200 || (answer.status == 409 && not_active()) {
        Ok(())
    } else {
        eprintln!("pool_failed path={path} status={}", answer.status);
        Err(error(502, "pool_failed"))
    }
}

/// The environment variable that holds the credential of a member whose secret is `secret`: the
/// secret's name in upper snake case, each ASCII letter upper case and each `-` an `_`
/// (`model-credential-a` is `MODEL_CREDENTIAL_A`). A name that is upper snake case already is its
/// own variable. `tools/local-weft.sh` grants each member's secret to the gateway under this name.
pub fn variable_of(secret: &str) -> String {
    secret
        .chars()
        .map(|c| {
            if c == '-' {
                '_'
            } else {
                c.to_ascii_uppercase()
            }
        })
        .collect()
}

/// The `<name>@<version>` a member's `model` is listed and invoked as: the model itself when it
/// names a version (`stub-model@1`), else `<model>@latest` (a provider's model id as the providers
/// file names it, such as `claude-sonnet-5-5`).
pub fn listed_model(model: &str) -> String {
    if model.contains('@') {
        model.to_string()
    } else {
        format!("{model}@latest")
    }
}

/// What the gateway calls for a member.
#[derive(Debug, Clone, Copy)]
enum Upstream<'a> {
    /// The Messages API at this base URL (`--provider`, for a member without a provider).
    Http(&'a str),
    /// The Claude Code CLI at this path ([`call_cli`], for a member of a claude provider).
    Cli(&'a str),
}

/// What the gateway calls for the member of `row`: its provider's CLI when it names a provider,
/// else the Messages API at `--provider`.
///
/// # Errors
///
/// `provider_failed` for a provider `--providers` gives no CLI of, before any credential is read
/// or the session counted.
fn upstream_of<'a>(
    config: &'a Config,
    routes: &'a Routes,
    row: &Value,
    session_id: &str,
    member_id: &str,
) -> Result<Upstream<'a>, Response> {
    let Some(provider_id) = row["provider_id"].as_str() else {
        return Ok(Upstream::Http(&config.provider));
    };
    routes
        .providers
        .get(provider_id)
        .map(|program| Upstream::Cli(program))
        .ok_or_else(|| {
            eprintln!(
                "provider_unknown session={session_id} member={member_id} provider={provider_id}"
            );
            error(502, "provider_failed")
        })
}

/// The routes of the providers of a providers file ([`crate::providers_file`]): the Claude Code
/// CLI of each provider whose adapter is `claude` (its `settings.cli`), by provider id. A provider
/// of another adapter gets none: the gateway does not speak its API.
pub fn provider_routes(providers: &[providers_file::Provider]) -> BTreeMap<String, String> {
    providers
        .iter()
        .filter(|provider| provider.adapter == claude::ADAPTER)
        .map(|provider| {
            let cli = provider
                .cli
                .clone()
                .unwrap_or_else(|| claude::DEFAULT_CLI.to_string());
            (provider.provider_id.clone(), cli)
        })
        .collect()
}

/// A local invocation (the module documentation): no credential, no pool session.
fn invoke_local(
    config: &Config,
    local: &str,
    model: &str,
    runtime_model: &str,
    messages: &Value,
    max_tokens: i64,
) -> Result<Invoked, Response> {
    let (output, input_tokens, output_tokens) = chat_completion(
        config,
        local,
        "/v1/chat/completions",
        runtime_model,
        messages,
        max_tokens,
        None,
    )
    .map_err(|failure| match failure {
        ChatFailure::Timeout => refusal(504, "timeout"),
        ChatFailure::Failed(detail) => {
            if let Some(detail) = detail {
                eprintln!("local_failed model={model} {detail}");
            }
            error(502, "local_failed")
        }
        ChatFailure::Down(detail) => {
            eprintln!("local_failed model={model} {detail}");
            error(502, "local_failed")
        }
    })?;
    eprintln!(
        "invoke route=local model={model} input_tokens={input_tokens} output_tokens={output_tokens}"
    );
    Ok(Invoked {
        output,
        input_tokens,
        output_tokens,
        session_id: None,
        member_id: None,
    })
}

/// A pod invocation (`story:runpod-idle-scale-down`) through `pod`'s route. With `scale_down`
/// enabled, a call that finds the pod down ([`ChatFailure::Down`]) while the pod does not answer
/// `GET <endpoint>/models` takes the resume path once ([`PodRoute::taken_down`], then
/// [`PodRoute::acquire`] again) and calls the pod a second time. A failure answers `502`
/// `pod_failed`. `digest` is the digest of the providers file the route is of.
fn invoke_pod_route(
    config: &Config,
    pod: &PodRoute,
    digest: &str,
    model: &str,
    messages: &Value,
    max_tokens: i64,
    trace: &mut Trace,
) -> Result<Invoked, Response> {
    let bearer = pod.bearer()?;
    let bearer = bearer.as_deref();
    let in_use = pod.acquire(digest)?;
    trace.attempt();
    let mut called = invoke_pod(config, pod, model, messages, max_tokens, bearer);
    drop(in_use);
    if matches!(called, Err(ChatFailure::Down(_))) && pod.taken_down() {
        let in_use = pod.acquire(digest)?;
        trace.attempt();
        called = invoke_pod(config, pod, model, messages, max_tokens, bearer);
        drop(in_use);
    }
    trace.answered();
    let id = &pod.pod.id;
    called.map_err(|failure| match failure {
        ChatFailure::Timeout => refusal(504, "timeout"),
        ChatFailure::Failed(detail) => {
            let detail = detail.unwrap_or_else(|| "error=answer".to_owned());
            eprintln!("pod_failed pod={id} model={model} {detail}");
            error(502, "pod_failed")
        }
        ChatFailure::Down(detail) => {
            eprintln!("pod_failed pod={id} model={model} {detail}");
            error(502, "pod_failed")
        }
    })
}

/// One call of the pod's OpenAI-compatible chat endpoint, `POST <endpoint>/chat/completions`
/// with the model's `<name>`, as a local invocation calls the local runtime, with the pod's
/// `Authorization` header `bearer` when its entry names `key_secret`; no pool session.
fn invoke_pod(
    config: &Config,
    pod: &PodRoute,
    model: &str,
    messages: &Value,
    max_tokens: i64,
    bearer: Option<&str>,
) -> Result<Invoked, ChatFailure> {
    let id = &pod.pod.id;
    let (output, input_tokens, output_tokens) = chat_completion(
        config,
        &pod.endpoint,
        "/chat/completions",
        pod.pod.name(),
        messages,
        max_tokens,
        bearer,
    )?;
    eprintln!(
        "invoke pod={id} model={model} input_tokens={input_tokens} output_tokens={output_tokens}"
    );
    Ok(Invoked {
        output,
        input_tokens,
        output_tokens,
        session_id: None,
        member_id: None,
    })
}

/// Why an OpenAI-compatible chat call gave no answer.
enum ChatFailure {
    /// No answer within `--timeout-ms`.
    Timeout,
    /// Any other failure, with what may be logged of it (`error=…` or `status=…`), when anything.
    Failed(Option<String>),
    /// No connection, or an answer `502`, `503` or `404` (what Runpod's proxy answers for a pod
    /// that does not run), with what may be logged of it.
    Down(String),
}

/// One call of an OpenAI-compatible chat endpoint at `base` and `path`: `{"model": runtime_model,
/// "messages", "max_tokens", "stream": false}`, with the `Authorization` header `bearer` when
/// given and none otherwise; the output is the first choice's message, the token counts
/// `usage.prompt_tokens` and `usage.completion_tokens`.
fn chat_completion(
    config: &Config,
    base: &str,
    path: &str,
    runtime_model: &str,
    messages: &Value,
    max_tokens: i64,
    bearer: Option<&str>,
) -> Result<(String, i64, i64), ChatFailure> {
    let messages: Vec<Value> = messages
        .as_array()
        .map(|messages| {
            messages
                .iter()
                .map(|message| json!({"role": message["role"], "content": text_of(&message["content"])}))
                .collect()
        })
        .unwrap_or_default();
    let body = json!({
        "model": runtime_model, "messages": messages, "max_tokens": max_tokens, "stream": false,
    });
    let headers: Vec<(&str, &str)> = bearer
        .map(|bearer| ("Authorization", bearer))
        .into_iter()
        .collect();
    let answer = http_json::request(
        base,
        "POST",
        path,
        &headers,
        body.to_string().as_bytes(),
        config.timeout,
    )
    .map_err(|failure| match failure.kind() {
        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock => ChatFailure::Timeout,
        _ => ChatFailure::Down(format!("error={failure}")),
    })?;
    if matches!(answer.status, 404 | 502 | 503) {
        return Err(ChatFailure::Down(format!("status={}", answer.status)));
    }
    if answer.status != 200 {
        return Err(ChatFailure::Failed(Some(format!(
            "status={}",
            answer.status
        ))));
    }
    let answer: Value =
        serde_json::from_slice(&answer.body).map_err(|_| ChatFailure::Failed(None))?;
    let output = answer["choices"][0]["message"]["content"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let (Some(input_tokens), Some(output_tokens)) = (
        answer["usage"]["prompt_tokens"].as_i64(),
        answer["usage"]["completion_tokens"].as_i64(),
    ) else {
        return Err(ChatFailure::Failed(None));
    };
    Ok((output, input_tokens, output_tokens))
}

/// How often the gateway checks its pods for idle time.
const POD_TICK: Duration = Duration::from_millis(200);

/// The variable a test build of the gateway reads the length of one of `idle_seconds` and
/// `resume_seconds` from, in whole milliseconds ([`Pacing::test_timers`]); a release build never
/// reads it.
pub const SECOND_VARIABLE: &str = "WEFT_GATEWAY_TEST_SECOND_MS";

/// The variable a test build of the gateway reads its [`POD_TICK`] from, in whole milliseconds
/// ([`Pacing::test_timers`]); a release build never reads it.
pub const POD_TICK_VARIABLE: &str = "WEFT_GATEWAY_TEST_POD_TICK_MS";

/// The gateway's clock of scale-down (`story:test-step-timer-waits`): how long one of a
/// provider's `idle_seconds` and `resume_seconds` lasts, and how often the one following thread
/// reads the providers file again and checks the pods ([`start_following`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pacing {
    /// One of `idle_seconds` and `resume_seconds`: a second.
    pub second: Duration,
    /// The pause between two runs of the following thread: [`POD_TICK`].
    pub tick: Duration,
}

impl Default for Pacing {
    fn default() -> Self {
        Self {
            second: Duration::from_secs(1),
            tick: POD_TICK,
        }
    }
}

impl Pacing {
    /// This pacing with the test timers `lookup` names: the second from [`SECOND_VARIABLE`] and
    /// the tick from [`POD_TICK_VARIABLE`], each in whole milliseconds above 0; a timer `lookup`
    /// does not name keeps its value. [`run`] calls it with its environment only in a build with
    /// debug assertions, the build of the tests, so a release build keeps the product's.
    ///
    /// # Errors
    ///
    /// A named value that is not a positive whole number of milliseconds.
    pub fn test_timers(mut self, lookup: impl Fn(&str) -> Option<String>) -> io::Result<Self> {
        let millis = |name: &str| -> io::Result<Option<Duration>> {
            lookup(name)
                .map(|value| {
                    value
                        .parse::<u64>()
                        .ok()
                        .filter(|ms| *ms > 0)
                        .map(Duration::from_millis)
                        .ok_or_else(|| {
                            usage(&format!(
                                "{name}={value:?} is not a positive whole number of milliseconds"
                            ))
                        })
                })
                .transpose()
        };
        if let Some(second) = millis(SECOND_VARIABLE)? {
            self.second = second;
        }
        if let Some(tick) = millis(POD_TICK_VARIABLE)? {
            self.tick = tick;
        }
        Ok(self)
    }

    /// `count` of [`Pacing::second`]: `count` seconds at the product's pacing.
    fn seconds(&self, count: u64) -> Duration {
        if self.second == Duration::from_secs(1) {
            return Duration::from_secs(count);
        }
        u32::try_from(count)
            .ok()
            .and_then(|count| self.second.checked_mul(count))
            .unwrap_or_else(|| Duration::from_secs(count))
    }

    /// `elapsed` in whole [`Pacing::second`]s: its whole seconds at the product's pacing.
    fn whole(&self, elapsed: Duration) -> u128 {
        elapsed.as_millis() / self.second.as_millis().max(1)
    }
}
/// How long one call of Runpod's API may take.
const RUNPOD_LIMIT: Duration = Duration::from_secs(30);
/// The pause between two checks whether a resumed pod answers.
const READY_PAUSE: Duration = Duration::from_millis(100);
/// How long one check whether a resumed pod answers waits at most.
const READY_LIMIT: Duration = Duration::from_secs(5);

/// Where a pod is in its stop-and-resume cycle, as the gateway knows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// Taken to answer: a request calls it at once. A pod starts so until its status read
    /// ([`PodRoute::read_status`]) or a call that finds it down ([`PodRoute::taken_down`]) says
    /// otherwise.
    Running,
    /// Its `podStop` is on its way; a request waits for it to end.
    Stopping,
    /// Stopped by the gateway; the next request resumes it.
    Stopped,
    /// Its `podResume` was sent; requests wait until it answers.
    Starting,
}

#[derive(Debug)]
struct PodState {
    phase: Phase,
    /// The end of its last request, or the gateway's start.
    last_used: Instant,
    /// The requests calling it now.
    in_flight: u32,
    /// The requests waiting for it to answer after a resume.
    waiting: u32,
}

/// One pod route (`story:runpod-idle-scale-down`): a model a Runpod pod serves, the pod's
/// endpoint, and, with `scale_down` enabled, its stop-and-resume state. Built by [`pod_routes`].
pub struct PodRoute {
    pod: runpod::PodRoute,
    endpoint: String,
    /// Where the provider's queries of Runpod go: its endpoint.
    runpod_url: String,
    runpod: runpod::Runpod,
    /// The gateway's variable of the provider's Runpod key ([`variable_of`] its secret).
    variable: Option<String>,
    /// The pod's `key_secret` and the gateway's variable of it ([`variable_of`]): the API key of
    /// the pod's vLLM server, sent as `Authorization: Bearer <key>`; none when the entry names
    /// none.
    key: Option<(String, String)>,
    /// The idle time and the resume wait; `None` when the pod is never stopped or resumed.
    scale_down: Option<(Duration, Duration)>,
    /// The clock its idle seconds are counted and logged in.
    pacing: Pacing,
    /// Whether the scale-down thread read the pod's status ([`PodRoute::read_status`]) yet.
    status_read: AtomicBool,
    state: Mutex<PodState>,
    changed: Condvar,
}

impl fmt::Debug for PodRoute {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PodRoute")
            .field("pod", &self.pod)
            .field("endpoint", &self.endpoint)
            .field("runpod_url", &self.runpod_url)
            .field("variable", &self.variable)
            .field("key", &self.key)
            .field("scale_down", &self.scale_down)
            .finish_non_exhaustive()
    }
}

/// The pod routes of the providers of a providers file: each pod of a runpod provider's
/// `settings.pods`, by its model, with the provider's `scale_down` when it is enabled. A model a
/// pod of an earlier provider serves keeps that pod. A route of `previous` (the routes of the last
/// read) for the same model whose pod, endpoint, Runpod endpoint, keys and `scale_down` are the
/// same is kept, with its state; any other route starts as at the gateway's start. `idle_seconds`
/// and `resume_seconds` count [`Pacing::second`]s of `pacing`.
pub fn pod_routes(
    providers: &[providers_file::Provider],
    previous: &BTreeMap<String, Arc<PodRoute>>,
    pacing: Pacing,
) -> BTreeMap<String, Arc<PodRoute>> {
    let mut routes = BTreeMap::new();
    for provider in providers
        .iter()
        .filter(|provider| provider.adapter == runpod::ADAPTER)
    {
        let scale_down = provider
            .scale_down
            .active()
            .map(|(idle, resume)| (pacing.seconds(idle), pacing.seconds(resume)));
        for pod in &provider.pods {
            if routes.contains_key(&pod.model) {
                continue;
            }
            let settings = runpod::Settings {
                base_url: provider.endpoint.clone(),
                ..runpod::Settings::default()
            };
            let route = PodRoute {
                pod: pod.clone(),
                endpoint: pod.endpoint(),
                runpod_url: provider.endpoint.clone(),
                runpod: runpod::Runpod::new(settings, Arc::new(PlainHttp::new(RUNPOD_LIMIT))),
                variable: provider.secret.as_deref().map(variable_of),
                key: pod
                    .key_secret
                    .as_deref()
                    .map(|secret| (secret.to_owned(), variable_of(secret))),
                scale_down,
                pacing,
                status_read: AtomicBool::new(false),
                state: Mutex::new(PodState {
                    phase: Phase::Running,
                    last_used: Instant::now(),
                    in_flight: 0,
                    waiting: 0,
                }),
                changed: Condvar::new(),
            };
            let route = match previous.get(&pod.model) {
                Some(kept) if kept.same_route(&route) => Arc::clone(kept),
                _ => Arc::new(route),
            };
            routes.insert(pod.model.clone(), route);
        }
    }
    routes
}

/// Starts the one thread that follows the providers file and stops idle pods: every [`POD_TICK`]
/// it reads the file again ([`Followed::current`]) and checks each route of it with `scale_down`
/// enabled: its status once when the route is new ([`PodRoute::read_status`]), then its idle
/// time ([`PodRoute::tick`]). A route the file no longer names is not checked again. Starts none
/// without a providers file.
pub fn start_following(followed: Arc<Followed>) {
    if followed.path.is_none() {
        return;
    }
    std::thread::spawn(move || loop {
        let routes = followed.current();
        for route in routes
            .pods
            .values()
            .filter(|route| route.scale_down.is_some())
        {
            if route.status_read.swap(true, Ordering::SeqCst) {
                route.tick();
            } else {
                route.read_status();
            }
        }
        drop(routes);
        std::thread::sleep(followed.pacing.tick);
    });
}

/// A request that calls a pod: counted in its `in_flight` until dropped, which also makes its end
/// the pod's last use. Counts nothing for a pod without `scale_down`.
struct InUse<'a>(Option<&'a PodRoute>);

impl Drop for InUse<'_> {
    fn drop(&mut self) {
        if let Some(route) = self.0 {
            let mut state = route.lock();
            state.in_flight = state.in_flight.saturating_sub(1);
            state.last_used = Instant::now();
        }
    }
}

impl PodRoute {
    fn lock(&self) -> MutexGuard<'_, PodState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether `other` routes to the same pod in the same way: the same entry of the pod, endpoint,
    /// Runpod endpoint, keys and `scale_down` ([`pod_routes`] keeps such a route with its state).
    fn same_route(&self, other: &Self) -> bool {
        self.pod == other.pod
            && self.endpoint == other.endpoint
            && self.runpod_url == other.runpod_url
            && self.variable == other.variable
            && self.key == other.key
            && self.scale_down == other.scale_down
    }

    /// The provider's Runpod key from the gateway's environment.
    ///
    /// # Errors
    ///
    /// What may be logged of a key that is not there: its variable, never a value.
    fn secret(&self) -> Result<Secret, String> {
        let Some(variable) = &self.variable else {
            return Err("credential_missing variable=-".to_owned());
        };
        std::env::var(variable)
            .ok()
            .filter(|value| !value.is_empty())
            .map(Secret::new)
            .ok_or_else(|| format!("credential_missing variable={variable}"))
    }

    /// The status read when the route is new (at start, or when the file adds or changes the pod):
    /// the pod's `desiredStatus` from Runpod ([`runpod::Runpod::pod_status`], unverified), once,
    /// with one log line `pod_status`. A pod that reads `EXITED` is stopped
    /// for the gateway, so the first request resumes it, unless a request took it already (that
    /// request falls back to the resume when the pod does not answer). Any other status, or a
    /// read that fails (`pod_status_failed`), leaves the pod taken to run.
    fn read_status(&self) {
        let (id, model) = (&self.pod.id, &self.pod.model);
        let read = self.secret().and_then(|secret| {
            self.runpod
                .pod_status(id, &secret)
                .map_err(|failure| format!("error={}", failure.reason()))
        });
        match read {
            Ok(pod) => {
                let desired = pod
                    .desired_status
                    .and_then(|status| identifier(&Value::String(status)))
                    .unwrap_or_else(|| "-".to_owned());
                let mut state = self.lock();
                if desired == "EXITED"
                    && state.phase == Phase::Running
                    && state.in_flight == 0
                    && state.waiting == 0
                {
                    state.phase = Phase::Stopped;
                }
                drop(state);
                self.changed.notify_all();
                eprintln!("pod_status pod={id} model={model} desired_status={desired}");
            }
            Err(detail) => eprintln!("pod_status_failed pod={id} model={model} {detail}"),
        }
    }

    /// After a call that found the pod down: whether the request calls the pod once more through
    /// [`PodRoute::acquire`]. Never without `scale_down`. A pod that answers `GET
    /// <endpoint>/models` now (another request resumed it meanwhile) is called again as it is.
    /// Otherwise a pod taken to run is stopped for the gateway (one log line `pod_down`), so
    /// `acquire` resumes it; a pod another request is stopping or resuming already is waited for.
    fn taken_down(&self) -> bool {
        if self.scale_down.is_none() {
            return false;
        }
        if self.answers(READY_LIMIT) {
            return true;
        }
        let mut state = self.lock();
        if state.phase == Phase::Running {
            state.phase = Phase::Stopped;
            drop(state);
            eprintln!(
                "pod_down pod={} model={} reason=unreachable",
                self.pod.id, self.pod.model
            );
        }
        true
    }

    /// The `Authorization` header of a call of the pod: `Bearer <key>` from the variable of its
    /// `key_secret`, `None` for a pod whose entry names none.
    ///
    /// # Errors
    ///
    /// `500` `credential_missing` naming the secret and its variable, never a value, when the
    /// variable is unset or empty; one log line `credential_missing` with the pod and the model.
    fn bearer(&self) -> Result<Option<String>, Response> {
        let Some((secret, variable)) = &self.key else {
            return Ok(None);
        };
        match std::env::var(variable) {
            Ok(value) if !value.is_empty() => Ok(Some(format!("Bearer {value}"))),
            _ => {
                eprintln!(
                    "credential_missing pod={} model={} secret={secret} variable={variable}",
                    self.pod.id, self.pod.model
                );
                Err(Response::json(
                    500,
                    &json!({"error": "credential_missing", "secret": secret, "variable": variable}),
                ))
            }
        }
    }

    /// Whether the pod answers `GET <endpoint>/models` with `200` within `limit`, asked with its
    /// key ([`PodRoute::bearer`]) when its entry names one: a vLLM server with a key answers `401`
    /// without it.
    fn answers(&self, limit: Duration) -> bool {
        let bearer = self.bearer().ok().flatten();
        let headers: Vec<(&str, &str)> = bearer
            .as_deref()
            .map(|bearer| ("Authorization", bearer))
            .into_iter()
            .collect();
        http_json::request(&self.endpoint, "GET", "/models", &headers, &[], limit)
            .is_ok_and(|answer| answer.status == 200)
    }

    /// One idle check: a pod with `scale_down` enabled that is taken to run (or was resumed and
    /// is waited for by no request), with no request calling it, and whose last use is
    /// `idle_seconds` ago is stopped (`podStop`, never terminated), with one log line
    /// `pod_stopped`. A stop that fails leaves the phase as it was, logs `pod_stop_failed`, and
    /// is tried again after another idle time.
    fn tick(&self) {
        let Some((idle_limit, _)) = self.scale_down else {
            return;
        };
        let mut state = self.lock();
        let idle = state.last_used.elapsed();
        let before = state.phase;
        if !matches!(before, Phase::Running | Phase::Starting)
            || state.in_flight > 0
            || state.waiting > 0
            || idle < idle_limit
        {
            return;
        }
        state.phase = Phase::Stopping;
        drop(state);
        let stopped = self.secret().and_then(|secret| {
            self.runpod
                .stop_pod(&self.pod.id, &secret)
                .map_err(|failure| format!("error={}", failure.reason()))
        });
        let mut state = self.lock();
        let (id, model) = (&self.pod.id, &self.pod.model);
        match stopped {
            Ok(_) => {
                state.phase = Phase::Stopped;
                eprintln!(
                    "pod_stopped pod={id} model={model} reason=idle idle_seconds={}",
                    self.pacing.whole(idle)
                );
            }
            Err(detail) => {
                state.phase = before;
                state.last_used = Instant::now();
                eprintln!("pod_stop_failed pod={id} model={model} reason=idle {detail}");
            }
        }
        drop(state);
        self.changed.notify_all();
    }

    /// Takes the pod for one request. Without `scale_down` it is called as it is. With it: a
    /// running pod is taken at once; a stopping one is waited for; a stopped one is resumed
    /// (`podResume`, one log line `pod_resumed`) by the first request, and every request waits
    /// until the pod answers at `<endpoint>/models`, at most `resume_seconds` from its arrival.
    /// `digest` is the digest of the providers file that routed the request, named by `pod_resumed`.
    ///
    /// # Errors
    ///
    /// `503` `pod_starting` when the pod did not answer in time; `502` `pod_failed` when the
    /// resume failed (the pod stays stopped, the next request resumes it).
    fn acquire(&self, digest: &str) -> Result<InUse<'_>, Response> {
        let Some((_, resume_limit)) = self.scale_down else {
            return Ok(InUse(None));
        };
        let arrived = Instant::now();
        let (id, model) = (&self.pod.id, &self.pod.model);
        let mut state = self.lock();
        loop {
            match state.phase {
                Phase::Running => {
                    state.in_flight += 1;
                    state.last_used = Instant::now();
                    return Ok(InUse(Some(self)));
                }
                Phase::Stopping => {
                    state = self
                        .changed
                        .wait(state)
                        .unwrap_or_else(PoisonError::into_inner);
                }
                Phase::Stopped => {
                    let idle = state.last_used.elapsed();
                    state.phase = Phase::Starting;
                    state.waiting += 1;
                    drop(state);
                    let resumed = self.secret().and_then(|secret| {
                        self.runpod
                            .resume_pod(id, self.pod.gpu_count, &secret)
                            .map_err(|failure| format!("error={}", failure.reason()))
                    });
                    if let Err(detail) = resumed {
                        let mut state = self.lock();
                        state.phase = Phase::Stopped;
                        state.waiting -= 1;
                        drop(state);
                        self.changed.notify_all();
                        eprintln!(
                            "pod_resume_failed pod={id} model={model} reason=request {detail}"
                        );
                        return Err(error(502, "pod_failed"));
                    }
                    eprintln!(
                        "pod_resumed pod={id} model={model} reason=request idle_seconds={} providers_digest={digest}",
                        self.pacing.whole(idle)
                    );
                    break;
                }
                Phase::Starting => {
                    state.waiting += 1;
                    drop(state);
                    break;
                }
            }
        }
        let ready = self.wait_ready(arrived + resume_limit);
        let mut state = self.lock();
        state.waiting -= 1;
        state.last_used = Instant::now();
        if ready {
            if state.phase == Phase::Starting {
                state.phase = Phase::Running;
            }
            state.in_flight += 1;
            return Ok(InUse(Some(self)));
        }
        drop(state);
        eprintln!(
            "pod_starting pod={id} model={model} waited_seconds={}",
            arrived.elapsed().as_secs()
        );
        Err(error(503, "pod_starting"))
    }

    /// Whether the pod answers `GET <endpoint>/models` with `200` (or another request saw it
    /// answer) before `deadline`.
    fn wait_ready(&self, deadline: Instant) -> bool {
        loop {
            if self.lock().phase == Phase::Running {
                return true;
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return false;
            }
            if self.answers(left.min(READY_LIMIT)) {
                return true;
            }
            std::thread::sleep(READY_PAUSE.min(deadline.saturating_duration_since(Instant::now())));
        }
    }
}

/// The text of a message's `content`: the string, or its `text` blocks joined.
fn text_of(content: &Value) -> String {
    match content {
        Value::String(text) => text.clone(),
        Value::Array(blocks) => blocks
            .iter()
            .filter(|block| block["type"] == "text")
            .filter_map(|block| block["text"].as_str())
            .collect(),
        _ => String::new(),
    }
}

/// The gateway's clock: seconds since the Unix epoch, the pool's unit of time.
fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| i64::try_from(elapsed.as_secs()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

/// A provider call that gave no answer.
#[derive(Debug)]
enum Failed {
    /// The provider refused the member's credential (`401` or `403`), with the
    /// `weft.credentials.RejectionReason` the pool records.
    Rejected(&'static str),
    /// The provider rate limited the member's credential (`429`), for the seconds of its
    /// `Retry-After` header ([`retry_after_seconds`]).
    Limited(u64),
    /// Any other failure, with the gateway's answer.
    Answer(Response),
}

/// The rejection reason of a provider's `401` or `403` answer: `expired` or `revoked` when the
/// message of its error (the Messages API's `{"error": {"message"}}`) says so, else
/// `unauthorized`. The message is read, never logged.
fn rejection_reason(body: &[u8]) -> &'static str {
    let message = serde_json::from_slice::<Value>(body)
        .ok()
        .and_then(|body| body["error"]["message"].as_str().map(str::to_owned))
        .unwrap_or_default();
    reason_of(&message)
}

/// The rejection reason a refusal's message says: `expired` or `revoked` when it says so, else
/// `unauthorized`. The message is read, never logged.
fn reason_of(message: &str) -> &'static str {
    let message = message.to_lowercase();
    if message.contains("expired") {
        "expired"
    } else if message.contains("revoked") {
        "revoked"
    } else {
        "unauthorized"
    }
}

/// The `type` of a provider's error answer (the Messages API's `{"error": {"type"}}`, such as
/// `rate_limit_error`), `-` when the body has none. Only this word is logged: never the message,
/// the body or the credential.
fn error_type(body: &[u8]) -> String {
    serde_json::from_slice::<Value>(body)
        .ok()
        .and_then(|body| identifier(&body["error"]["type"]))
        .unwrap_or_else(|| "-".to_owned())
}

/// `value` when it is a word that may be logged (at most 64 ASCII letters, digits and `_`).
fn identifier(value: &Value) -> Option<String> {
    value
        .as_str()
        .filter(|kind| {
            !kind.is_empty()
                && kind.len() <= 64
                && kind.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        })
        .map(str::to_owned)
}

/// The seconds of a provider answer's `Retry-After` header; [`DEFAULT_RETRY_AFTER_SECONDS`] when
/// it is absent or not a number of seconds (an HTTP date among them).
fn retry_after_seconds(answer: &Answer) -> u64 {
    answer
        .header("retry-after")
        .and_then(|value| value.trim().parse::<u64>().ok())
        .unwrap_or(DEFAULT_RETRY_AFTER_SECONDS)
}

fn call_provider(
    config: &Config,
    endpoint: &str,
    credential: &str,
    body: &Value,
) -> Result<(String, i64, i64), Failed> {
    let failed = |status, code| Failed::Answer(error(status, code));
    let authorization = format!("Bearer {credential}");
    let answer = http_json::request(
        endpoint,
        "POST",
        "/v1/messages",
        &[
            ("Authorization", &authorization),
            ("anthropic-version", ANTHROPIC_VERSION),
            ("anthropic-beta", ANTHROPIC_BETA),
        ],
        body.to_string().as_bytes(),
        config.timeout,
    )
    .map_err(|failure| match failure.kind() {
        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock => {
            Failed::Answer(refusal(504, "timeout"))
        }
        _ => failed(502, "provider_failed"),
    })?;
    if matches!(answer.status, 401 | 403) {
        return Err(Failed::Rejected(rejection_reason(&answer.body)));
    }
    if answer.status == 429 {
        eprintln!(
            "provider_limited status=429 error_type={}",
            error_type(&answer.body)
        );
        return Err(Failed::Limited(retry_after_seconds(&answer)));
    }
    if answer.status != 200 {
        eprintln!(
            "provider_failed status={} error_type={}",
            answer.status,
            error_type(&answer.body)
        );
        return Err(failed(502, "provider_failed"));
    }
    let answer: Value =
        serde_json::from_slice(&answer.body).map_err(|_| failed(502, "provider_failed"))?;
    let output: String = answer["content"]
        .as_array()
        .map(|blocks| {
            blocks
                .iter()
                .filter(|block| block["type"] == "text")
                .filter_map(|block| block["text"].as_str())
                .collect()
        })
        .unwrap_or_default();
    match (
        answer["usage"]["input_tokens"].as_i64(),
        answer["usage"]["output_tokens"].as_i64(),
    ) {
        (Some(input_tokens), Some(output_tokens)) => Ok((output, input_tokens, output_tokens)),
        _ => Err(failed(502, "provider_failed")),
    }
}

/// The CLI's variable for an OAuth token, the one a subscription's setup-token goes in.
const CLI_TOKEN_VARIABLE: &str = "CLAUDE_CODE_OAUTH_TOKEN";

/// The gateway's environment variables the CLI is given as they are: the program lookup, the
/// locale, the time zone, and a proxy with its certificates. No other variable of the gateway
/// reaches it: no `ANTHROPIC_API_KEY`, no other member's credential, no `HOME` of the gateway's
/// user.
const CLI_KEPT_VARIABLES: [&str; 13] = [
    "PATH",
    "LANG",
    "LC_ALL",
    "TZ",
    "HTTPS_PROXY",
    "https_proxy",
    "HTTP_PROXY",
    "http_proxy",
    "NO_PROXY",
    "no_proxy",
    "SSL_CERT_FILE",
    "SSL_CERT_DIR",
    "NODE_EXTRA_CA_CERTS",
];

/// The arguments the CLI runs with for `model`: headless (`-p`), one JSON result, the model, no
/// session written to disk, no built-in tool (`--tools ""`), no MCP server (`--strict-mcp-config`
/// without `--mcp-config`), no settings file of the user, the project or the directory
/// (`--setting-sources ""`), no skill or command. No system prompt of weft's own.
pub fn cli_args(model: &str) -> [&str; 12] {
    [
        "-p",
        "--output-format",
        "json",
        "--model",
        model,
        "--no-session-persistence",
        "--tools",
        "",
        "--strict-mcp-config",
        "--setting-sources",
        "",
        "--disable-slash-commands",
    ]
}

/// The prompt of `messages`: the text of each message ([`text_of`]), those that have any joined
/// by a blank line. An `input` text is one message, so it is the prompt as it is.
fn prompt_of(messages: &Value) -> String {
    messages
        .as_array()
        .map(|messages| {
            messages
                .iter()
                .map(|message| text_of(&message["content"]))
                .filter(|text| !text.is_empty())
                .collect::<Vec<_>>()
                .join("\n\n")
        })
        .unwrap_or_default()
}

/// The empty working directory of one run of the CLI, mode 0700 under the gateway's temporary
/// directory, also its `HOME`; removed with what the CLI wrote into it when dropped.
struct CliDir(std::path::PathBuf);

impl CliDir {
    fn new() -> io::Result<Self> {
        use std::os::unix::fs::DirBuilderExt;
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "weft-gateway-cli-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::SeqCst)
        ));
        // A directory left by an earlier gateway of the same process id is not this run's.
        let _ = std::fs::remove_dir_all(&path);
        std::fs::DirBuilder::new().mode(0o700).create(&path)?;
        Ok(Self(path))
    }
}

impl Drop for CliDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Calls `model` for a member of a claude provider by running the Claude Code CLI `program`
/// (`story:claude-provider-via-cli`): [`cli_args`], the member's `credential` in
/// [`CLI_TOKEN_VARIABLE`], the prompt ([`prompt_of`]) on standard input, the variables of
/// [`CLI_KEPT_VARIABLES`] and no other of the gateway's, in an empty directory of its own
/// ([`CliDir`]). The CLI's standard error is not read; its output is never logged. The CLI has no
/// output token bound, so an invocation's `max_tokens` does not reach it.
///
/// The answer is the JSON result the CLI prints ([`cli_outcome`]). A CLI that does not start or
/// prints no JSON object fails `provider_failed`; one that has not ended within `--timeout-ms` is
/// killed and answers `504` `timeout`.
fn call_cli(
    config: &Config,
    program: &str,
    credential: &str,
    model: &str,
    messages: &Value,
) -> Result<(String, i64, i64), Failed> {
    use std::io::{Read, Write};
    use std::process::{Command, Stdio};

    let failed = || Failed::Answer(error(502, "provider_failed"));
    let dir = CliDir::new().map_err(|failure| {
        eprintln!(
            "provider_failed error=cli_directory kind={:?}",
            failure.kind()
        );
        failed()
    })?;
    let mut command = Command::new(program);
    command
        .args(cli_args(model))
        .current_dir(&dir.0)
        .env_clear();
    for name in CLI_KEPT_VARIABLES {
        if let Some(value) = std::env::var_os(name) {
            command.env(name, value);
        }
    }
    command
        .env("HOME", &dir.0)
        .env(CLI_TOKEN_VARIABLE, credential)
        .env("DISABLE_AUTOUPDATER", "1")
        .env("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let deadline = Instant::now() + config.timeout;
    let mut child = command.spawn().map_err(|failure| {
        eprintln!(
            "provider_failed error=cli_not_started kind={:?}",
            failure.kind()
        );
        failed()
    })?;
    if let Some(mut stdin) = child.stdin.take() {
        let prompt = prompt_of(messages).into_bytes();
        std::thread::spawn(move || {
            let _ = stdin.write_all(&prompt);
        });
    }
    let (send, received) = std::sync::mpsc::channel();
    if let Some(mut stdout) = child.stdout.take() {
        std::thread::spawn(move || {
            let mut out = Vec::new();
            let _ = stdout.read_to_end(&mut out);
            let _ = send.send(out);
        });
    }
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(5)),
            waited => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(match waited {
                    Ok(_) => {
                        eprintln!("provider_timeout error=cli_timeout");
                        Failed::Answer(refusal(504, "timeout"))
                    }
                    Err(failure) => {
                        eprintln!("provider_failed error=cli_wait kind={:?}", failure.kind());
                        failed()
                    }
                });
            }
        }
    };
    let exit = status
        .code()
        .map_or_else(|| "signal".to_owned(), |code| code.to_string());
    // A process the CLI started may hold its output open after it ended: wait for the rest of the
    // timeout at most.
    let wait = deadline
        .saturating_duration_since(Instant::now())
        .max(Duration::from_millis(100));
    let out = received.recv_timeout(wait).unwrap_or_default();
    let text = String::from_utf8_lossy(&out);
    let answer = serde_json::from_str::<Value>(text.trim())
        .ok()
        .or_else(|| {
            text.lines()
                .rev()
                .find(|line| !line.trim().is_empty())
                .and_then(|line| serde_json::from_str::<Value>(line).ok())
        })
        .filter(Value::is_object);
    let Some(answer) = answer else {
        eprintln!("provider_failed exit={exit} error_type=-");
        return Err(failed());
    };
    cli_outcome(&answer, &exit)
}

/// The outcome of the CLI's JSON result (`claude -p --output-format json`: `type` `result`,
/// `subtype`, `is_error`, `result`, `usage`, and after an API error `api_error_status` and
/// `api_error_type`).
///
/// - `is_error` false and `subtype` `success`: the `result` text and `usage.input_tokens` and
///   `usage.output_tokens`.
/// - An error with `api_error_status` `401` or `403`, or `api_error_type` `authentication_error`
///   or `permission_error`, or with no status a `result` that says the credential is not taken
///   (`invalid api key`, `please run /login`, `not logged in`): [`Failed::Rejected`], the reason
///   from the `result` text ([`reason_of`]).
/// - An error with `api_error_status` `429`, `api_error_type` `rate_limit_error`, or a `result`
///   that says `usage limit reached`: [`Failed::Limited`] for
///   [`DEFAULT_RETRY_AFTER_SECONDS`] (the CLI gives no `Retry-After`), logged `provider_limited`
///   with the error's type.
/// - Anything else fails `provider_failed`, logged with the exit, the status and the error's type
///   (`api_error_type`, else `subtype`), never the `result` text.
fn cli_outcome(answer: &Value, exit: &str) -> Result<(String, i64, i64), Failed> {
    let failed = || Failed::Answer(error(502, "provider_failed"));
    let is_error = answer["is_error"].as_bool() != Some(false) || answer["subtype"] != "success";
    if !is_error {
        if let (Some(output), Some(input_tokens), Some(output_tokens)) = (
            answer["result"].as_str(),
            answer["usage"]["input_tokens"].as_i64(),
            answer["usage"]["output_tokens"].as_i64(),
        ) {
            return Ok((output.to_owned(), input_tokens, output_tokens));
        }
        eprintln!("provider_failed exit={exit} error_type=no_result");
        return Err(failed());
    }
    let status = answer["api_error_status"].as_u64();
    let kind = identifier(&answer["api_error_type"])
        .or_else(|| identifier(&answer["subtype"]))
        .unwrap_or_else(|| "-".to_owned());
    let text = answer["result"].as_str().unwrap_or_default().to_lowercase();
    let refused_text = status.is_none()
        && ["invalid api key", "please run /login", "not logged in"]
            .iter()
            .any(|words| text.contains(words));
    if matches!(status, Some(401 | 403))
        || matches!(kind.as_str(), "authentication_error" | "permission_error")
        || refused_text
    {
        return Err(Failed::Rejected(reason_of(&text)));
    }
    if status == Some(429) || kind == "rate_limit_error" || text.contains("usage limit reached") {
        eprintln!("provider_limited status=429 error_type={kind}");
        return Err(Failed::Limited(DEFAULT_RETRY_AFTER_SECONDS));
    }
    let status = status.map_or_else(|| "-".to_owned(), |status| status.to_string());
    eprintln!("provider_failed exit={exit} status={status} error_type={kind}");
    Err(failed())
}

/// Ends the bound session `session_id` of `member_id` with the `tokens` it spent and its one
/// invocation (`EndSession`).
fn end_session(
    config: &Config,
    session_id: &str,
    member_id: &str,
    tokens: i64,
) -> Result<(), Response> {
    pool_json(
        config,
        "POST",
        "/commands/EndSession",
        &json!({
            "session_id": session_id, "member_id": member_id,
            "tokens_spent": tokens, "invocations_spent": 1,
        }),
    )?;
    Ok(())
}

/// Runs the program: `model-gateway --listen <address> --pool <url> --provider <url>
/// [--providers <file>] [--local <url> --local-models <name>@<version>[=<runtime model>],...]
/// [--max-input-bytes N] [--timeout-ms N]`. `--providers` is the control host's providers file
/// ([`crate::providers_file`]): the Claude Code CLI of each of its claude providers
/// ([`provider_routes`]) and the pods of its runpod providers ([`pod_routes`]), followed while the
/// program runs, with the pods' idle check ([`start_following`]). Prints `listening <address>`
/// once it listens and serves until it is ended.
///
/// # Errors
///
/// Arguments that do not read (`--local-models` without `--local` among them), a providers file
/// that does not read at start, an address that does not bind, or, in a build with debug
/// assertions, a test timer of the environment that does not read ([`Pacing::test_timers`]).
pub fn run(args: &[String]) -> io::Result<()> {
    // The build of the tests (debug assertions) takes the clock of its pods from its environment
    // when the harness names it (story:test-step-timer-waits); a release build keeps the
    // product's.
    let pacing = if cfg!(debug_assertions) {
        Pacing::default().test_timers(|name| std::env::var(name).ok())?
    } else {
        Pacing::default()
    };
    let mut listen = None;
    let mut pool = None;
    let mut provider = None;
    let mut routes = None;
    let mut local = None;
    let mut local_models = BTreeMap::new();
    let mut max_input_bytes = DEFAULT_MAX_INPUT_BYTES;
    let mut timeout_ms = DEFAULT_TIMEOUT_MS;
    let mut words = args.iter();
    while let Some(word) = words.next() {
        let mut value = || {
            words
                .next()
                .cloned()
                .ok_or_else(|| usage(&format!("{word} needs a value")))
        };
        match word.as_str() {
            "--listen" => listen = Some(value()?),
            "--pool" => pool = Some(value()?),
            "--provider" => provider = Some(value()?),
            "--providers" => routes = Some(Followed::open(&value()?, pacing)?),
            "--local" => local = Some(value()?),
            "--local-models" => local_models.extend(parse_local_models(&value()?)?),
            "--max-input-bytes" => {
                max_input_bytes = value()?
                    .parse()
                    .map_err(|_| usage("--max-input-bytes takes a number"))?;
            }
            "--timeout-ms" => {
                timeout_ms = value()?
                    .parse()
                    .map_err(|_| usage("--timeout-ms takes a number"))?;
            }
            _ => return Err(usage(&format!("unknown argument {word}"))),
        }
    }
    if local.is_none() && !local_models.is_empty() {
        return Err(usage("--local-models needs --local <url>"));
    }
    let config = Config {
        pool: pool.ok_or_else(|| usage("--pool <url> is required"))?,
        provider: provider.ok_or_else(|| usage("--provider <url> is required"))?,
        routes: Arc::new(routes.unwrap_or_else(Followed::none)),
        local,
        local_models,
        max_input_bytes,
        timeout: Duration::from_millis(timeout_ms),
    };
    let listen = listen.ok_or_else(|| usage("--listen <address> is required"))?;
    start_following(Arc::clone(&config.routes));
    let stats = Stats::new();
    let address = http_json::serve(&listen, move |request| route(&config, &stats, request))?;
    println!("listening {address}");
    loop {
        std::thread::park();
    }
}

/// The local routes of a `--local-models` value: `<name>@<version>` to its runtime model, which is
/// `<name>` unless the entry names it after `=`.
///
/// # Errors
///
/// An empty entry, or an entry without `@`, an empty name or version, or an empty runtime model.
pub fn parse_local_models(value: &str) -> io::Result<BTreeMap<String, String>> {
    let mut routes = BTreeMap::new();
    for entry in value.split(',') {
        let (model, runtime_model) = match entry.split_once('=') {
            Some((model, runtime_model)) => (model, Some(runtime_model)),
            None => (entry, None),
        };
        let Some((name, version)) = model.rsplit_once('@') else {
            return Err(usage(&format!(
                "--local-models entry {entry:?} is not <name>@<version>[=<runtime model>]"
            )));
        };
        let runtime_model = runtime_model.unwrap_or(name);
        if name.is_empty() || version.is_empty() || runtime_model.is_empty() {
            return Err(usage(&format!(
                "--local-models entry {entry:?} is not <name>@<version>[=<runtime model>]"
            )));
        }
        routes.insert(model.to_string(), runtime_model.to_string());
    }
    Ok(routes)
}

/// The fixed short input of `POST /probe`: the one text a probe sends through the route.
pub const PROBE_INPUT: &str = "Answer with one word: ok";

/// The `max_tokens` of a probe.
const PROBE_MAX_TOKENS: i64 = 16;

/// The field names of `GET /stats`, in this one place, and in the console's `STATS_FIELDS`
/// (`product/console/src/hosts/gateway-data.ts`). The counts and times are named by the KPIs of
/// the contract `model_endpoint` (cloudspec 7cc0c24, `contracts/core/model_endpoint.yaml`), each
/// id without its prefix `model_endpoint.`; `queued` by the KPI `credential_pool.queued`.
pub mod stats_fields {
    /// The minutes the counts cover.
    pub const WINDOW_MINUTES: &str = "window_minutes";
    /// One entry per minute of the window, oldest first: `{"minute", <route>: {<class>: n}}`.
    pub const PER_MINUTE: &str = "per_minute";
    /// The counts over the window, per route and status class.
    pub const BY_ROUTE: &str = "by_route";
    /// `model_endpoint.requests`: the requests answered over the window.
    pub const REQUESTS: &str = "requests";
    /// `model_endpoint.success`: of them, those answered `2xx`.
    pub const SUCCESS: &str = "success";
    /// `model_endpoint.client_error`: those answered `4xx` other than `429`.
    pub const CLIENT_ERROR: &str = "client_error";
    /// `model_endpoint.throttled`: those answered `429`.
    pub const THROTTLED: &str = "throttled";
    /// `model_endpoint.server_error`: those answered `5xx`.
    pub const SERVER_ERROR: &str = "server_error";
    /// `model_endpoint.timeouts`: those answered `504`, the refusal `timeout`.
    pub const TIMEOUTS: &str = "timeouts";
    /// `model_endpoint.in_flight`: the requests the gateway has taken and not answered yet.
    pub const IN_FLIGHT: &str = "in_flight";
    /// `credential_pool.queued`: the requests waiting for the gateway; it has no queue, so 0.
    pub const QUEUED: &str = "queued";
    /// `model_endpoint.time_to_first_byte_p50`, over the window, in milliseconds.
    pub const TIME_TO_FIRST_BYTE_P50: &str = "time_to_first_byte_p50";
    /// `model_endpoint.time_to_first_byte_p95`, over the window, in milliseconds.
    pub const TIME_TO_FIRST_BYTE_P95: &str = "time_to_first_byte_p95";
    /// `model_endpoint.duration_p50`, over the window, in milliseconds.
    pub const DURATION_P50: &str = "duration_p50";
    /// `model_endpoint.duration_p95`, over the window, in milliseconds.
    pub const DURATION_P95: &str = "duration_p95";
    /// `model_endpoint.latency_p99`: the duration of the requests other than streaming ones, 99th
    /// percentile over the window, in milliseconds.
    pub const LATENCY_P99: &str = "latency_p99";
    /// `model_endpoint.first_token_latency_p99`: the time to first byte of the streaming requests,
    /// 99th percentile over the window, in milliseconds.
    pub const FIRST_TOKEN_LATENCY_P99: &str = "first_token_latency_p99";
    /// The last requests, newest first.
    pub const RECENT: &str = "recent";
    /// Every field of the answer.
    pub const ALL: [&str; 18] = [
        WINDOW_MINUTES,
        PER_MINUTE,
        BY_ROUTE,
        REQUESTS,
        SUCCESS,
        CLIENT_ERROR,
        THROTTLED,
        SERVER_ERROR,
        TIMEOUTS,
        IN_FLIGHT,
        QUEUED,
        TIME_TO_FIRST_BYTE_P50,
        TIME_TO_FIRST_BYTE_P95,
        DURATION_P50,
        DURATION_P95,
        LATENCY_P99,
        FIRST_TOKEN_LATENCY_P99,
        RECENT,
    ];
    /// The routes of the counts: `none` for a request that took no route (an unknown model, a
    /// body that does not read, a pool that failed before the route was known).
    pub const ROUTES: [&str; 3] = ["local", "hosted", "none"];
    /// The status classes of the contract's answered event: `throttled` (`429`) is its own class
    /// and not in `client_error`.
    pub const CLASSES: [&str; 4] = [SUCCESS, CLIENT_ERROR, THROTTLED, SERVER_ERROR];
}

/// The route a request took: the local runtime or the provider through the pool.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Route {
    /// The local model runtime (`--local`).
    Local,
    /// The provider, through the pool.
    Hosted,
}

impl Route {
    /// The route's name in the answers of `/probe` and `/stats`: `local` or `hosted`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Local => "local",
            Self::Hosted => "hosted",
        }
    }
}

/// A request the gateway answered, as its counters keep it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Done {
    /// When it arrived, in seconds since the epoch.
    pub at: i64,
    /// The route it took; none when it took no route (an unknown model, a body that does not read).
    pub route: Option<Route>,
    /// The member its session was bound to last (hosted); none locally or when it was held.
    pub member: Option<String>,
    /// The model, `<name>@<version>`, when the body named one.
    pub model: Option<String>,
    /// The status the gateway answered.
    pub status: u16,
    /// The calls to the provider or the local runtime: one per member tried.
    pub attempts: u32,
    /// From its arrival to the first byte of the last upstream answer, or to its own answer when
    /// it called no upstream, in milliseconds.
    pub ttfb_ms: u64,
    /// From its arrival to its answer, in milliseconds.
    pub duration_ms: u64,
    /// A `POST /invoke_streaming` (`invoke_streaming` of the contract).
    pub streaming: bool,
}

/// The minutes the counts cover.
const WINDOW_MINUTES: i64 = 15;
/// The requests `recent` lists.
const RECENT: usize = 50;
/// The most samples of the times kept for the percentiles (the newest).
const MAX_SAMPLES: usize = 10_000;

/// The counters of `GET /stats`, in memory: per minute, route and status class the count of
/// requests over the last [`WINDOW_MINUTES`]; the requests in flight; the times of the window's
/// requests (at most [`MAX_SAMPLES`], the newest); the last [`RECENT`] requests.
#[derive(Debug, Default)]
pub struct Stats {
    in_flight: AtomicU64,
    inner: Mutex<Counts>,
}

/// The times of one answered request, kept for the percentiles.
#[derive(Debug, Clone, Copy)]
struct Sample {
    at: i64,
    ttfb_ms: u64,
    duration_ms: u64,
    streaming: bool,
    timeout: bool,
}

#[derive(Debug, Default)]
struct Counts {
    /// Per minute (its first second since the epoch), per route (`stats_fields::ROUTES`), per
    /// class (`stats_fields::CLASSES`).
    minutes: BTreeMap<i64, [[u64; 4]; 3]>,
    /// Oldest first.
    samples: VecDeque<Sample>,
    /// Newest last.
    recent: VecDeque<Done>,
}

/// A request in flight: counted from [`Stats::enter`] until this is dropped.
#[derive(Debug)]
pub struct InFlight<'a>(&'a AtomicU64);

impl Drop for InFlight<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// The first second of the minute of `at`.
fn minute_of(at: i64) -> i64 {
    at - at.rem_euclid(60)
}

/// The index of `status` in `stats_fields::CLASSES`: `429` `throttled`, other `4xx`
/// `client_error`, `5xx` and above `server_error`; the gateway answers no `1xx` or `3xx`, which
/// count as `success`.
fn class_of(status: u16) -> usize {
    match status {
        429 => 2,
        400..=499 => 1,
        500.. => 3,
        _ => 0,
    }
}

fn route_index(route: Option<Route>) -> usize {
    match route {
        Some(Route::Local) => 0,
        Some(Route::Hosted) => 1,
        None => 2,
    }
}

/// The nearest-rank `percent` percentile of `sorted`; none when it is empty.
fn percentile(sorted: &[u64], percent: usize) -> Option<u64> {
    let rank = (percent * sorted.len()).div_ceil(100).max(1);
    sorted.get(rank - 1).copied()
}

/// The values `pick` takes from `samples`, sorted.
fn sorted(samples: &[Sample], pick: impl Fn(&Sample) -> Option<u64>) -> Vec<u64> {
    let mut out: Vec<u64> = samples.iter().filter_map(pick).collect();
    out.sort_unstable();
    out
}

fn classes_json(counts: &[u64; 4]) -> Value {
    let mut out = serde_json::Map::new();
    for (class, count) in stats_fields::CLASSES.iter().zip(counts) {
        out.insert((*class).to_string(), json!(count));
    }
    Value::Object(out)
}

fn routes_json(counts: &[[u64; 4]; 3], mut out: serde_json::Map<String, Value>) -> Value {
    for (route, counts) in stats_fields::ROUTES.iter().zip(counts) {
        out.insert((*route).to_string(), classes_json(counts));
    }
    Value::Object(out)
}

impl Stats {
    /// Counters with no request.
    pub fn new() -> Self {
        Self::default()
    }

    /// A request arrived: it is in flight until the guard is dropped.
    pub fn enter(&self) -> InFlight<'_> {
        self.in_flight.fetch_add(1, Ordering::SeqCst);
        InFlight(&self.in_flight)
    }

    /// Counts the answered request `done`, and drops the minutes and samples older than the
    /// window of its time.
    pub fn record(&self, done: Done) {
        let Ok(mut counts) = self.inner.lock() else {
            return;
        };
        let minute = minute_of(done.at);
        let oldest = minute - (WINDOW_MINUTES - 1) * 60;
        counts.minutes.entry(minute).or_default()[route_index(done.route)]
            [class_of(done.status)] += 1;
        counts.minutes.retain(|at, _| *at >= oldest);
        counts.samples.push_back(Sample {
            at: done.at,
            ttfb_ms: done.ttfb_ms,
            duration_ms: done.duration_ms,
            streaming: done.streaming,
            timeout: done.status == 504,
        });
        while counts.samples.len() > MAX_SAMPLES
            || counts
                .samples
                .front()
                .is_some_and(|sample| minute_of(sample.at) < oldest)
        {
            counts.samples.pop_front();
        }
        counts.recent.push_back(done);
        while counts.recent.len() > RECENT {
            counts.recent.pop_front();
        }
    }

    /// The answer of `GET /stats` at `now` (seconds since the epoch): the fields of
    /// [`stats_fields::ALL`].
    pub fn snapshot(&self, now: i64) -> Value {
        let current = minute_of(now);
        let oldest = current - (WINDOW_MINUTES - 1) * 60;
        let (per_minute, totals, samples, recent) = match self.inner.lock() {
            Ok(counts) => {
                let mut totals = [[0_u64; 4]; 3];
                let per_minute: Vec<Value> = (0..WINDOW_MINUTES)
                    .map(|i| {
                        let minute = oldest + i * 60;
                        let counts = counts.minutes.get(&minute).copied().unwrap_or_default();
                        for (total, count) in totals.iter_mut().zip(&counts) {
                            for (t, c) in total.iter_mut().zip(count) {
                                *t += c;
                            }
                        }
                        let mut entry = serde_json::Map::new();
                        entry.insert("minute".to_string(), json!(minute));
                        routes_json(&counts, entry)
                    })
                    .collect();
                let samples: Vec<Sample> = counts
                    .samples
                    .iter()
                    .filter(|sample| (oldest..current + 60).contains(&sample.at))
                    .copied()
                    .collect();
                let recent: Vec<Value> = counts
                    .recent
                    .iter()
                    .rev()
                    .map(|done| {
                        json!({
                            "at": done.at, "route": done.route.map(Route::as_str),
                            "member": done.member, "model": done.model, "status": done.status,
                            "attempts": done.attempts, "duration_ms": done.duration_ms,
                        })
                    })
                    .collect();
                (per_minute, totals, samples, recent)
            }
            Err(_) => (Vec::new(), [[0; 4]; 3], Vec::new(), Vec::new()),
        };
        let mut classes = [0_u64; 4];
        for route in &totals {
            for (sum, count) in classes.iter_mut().zip(route) {
                *sum += count;
            }
        }
        let ttfb = sorted(&samples, |s| Some(s.ttfb_ms));
        let duration = sorted(&samples, |s| Some(s.duration_ms));
        let latency = sorted(&samples, |s| (!s.streaming).then_some(s.duration_ms));
        let first_token = sorted(&samples, |s| s.streaming.then_some(s.ttfb_ms));
        let timeouts = samples.iter().filter(|s| s.timeout).count();
        let mut out = serde_json::Map::new();
        let mut put = |name: &str, value: Value| {
            out.insert(name.to_string(), value);
        };
        put(stats_fields::WINDOW_MINUTES, json!(WINDOW_MINUTES));
        put(stats_fields::PER_MINUTE, Value::Array(per_minute));
        put(
            stats_fields::BY_ROUTE,
            routes_json(&totals, serde_json::Map::new()),
        );
        put(stats_fields::REQUESTS, json!(classes.iter().sum::<u64>()));
        for (class, count) in stats_fields::CLASSES.iter().zip(classes) {
            put(class, json!(count));
        }
        put(stats_fields::TIMEOUTS, json!(timeouts));
        put(
            stats_fields::IN_FLIGHT,
            json!(self.in_flight.load(Ordering::SeqCst)),
        );
        put(stats_fields::QUEUED, json!(0));
        put(
            stats_fields::TIME_TO_FIRST_BYTE_P50,
            json!(percentile(&ttfb, 50)),
        );
        put(
            stats_fields::TIME_TO_FIRST_BYTE_P95,
            json!(percentile(&ttfb, 95)),
        );
        put(stats_fields::DURATION_P50, json!(percentile(&duration, 50)));
        put(stats_fields::DURATION_P95, json!(percentile(&duration, 95)));
        put(stats_fields::LATENCY_P99, json!(percentile(&latency, 99)));
        put(
            stats_fields::FIRST_TOKEN_LATENCY_P99,
            json!(percentile(&first_token, 99)),
        );
        put(stats_fields::RECENT, Value::Array(recent));
        Value::Object(out)
    }
}

fn usage(message: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        format!(
            "{message}; usage: model-gateway --listen <address> --pool <url> --provider <url> [--providers <file>] [--local <url> --local-models <name>@<version>[=<runtime model>],...] [--max-input-bytes N] [--timeout-ms N]"
        ),
    )
}
