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
//! pool held the session; the answer adds `session_id` and `held_until`), `timeout` (`504`, the
//! provider or the local runtime did not answer within `--timeout-ms`). Other failures answer
//! `{"error": "<code>"}`: `bad_request` (`400`), `pool_failed` (`502`), `provider_failed` (`502`),
//! `local_failed` (`502`), `credential_missing` (`500`, naming the secret and its variable, never a
//! value).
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
//! `CountSession` counts the bound session; the provider is called as the Anthropic Messages API,
//! `POST <provider>/v1/messages` with `Authorization: Bearer <credential>`, `anthropic-version:
//! 2023-06-01`, `anthropic-beta: oauth-2025-04-20` and `{"model": <name>, "max_tokens",
//! "messages"}` (an `input` text becomes one user message); the output is the text of the answer's
//! `text` blocks, the token counts its `usage.input_tokens` and `usage.output_tokens`. After the
//! provider's answer the gateway ends the session (`EndSession` with the invocation's tokens and
//! one invocation), which lowers the member's `live` by one and its `remaining` by those tokens; a
//! provider call that failed or timed out ends the session too, with no tokens, so the member's
//! `live` does not stay raised. `cap` therefore bounds a member's sessions at one time, not its
//! invocations. `RecordLimit` is left for a limit the provider reports; the gateway sends none.
//!
//! The provider called (`story:provider-members-in-pool`): a member whose row names a
//! `provider_id` is called at that provider's endpoint from `--providers <file>`, the control
//! host's providers file (claude: `settings.base_url`, default `https://api.anthropic.com`, over
//! https), the same Messages API call; a member without one at `--provider`. A `provider_id` the
//! file gives no claude endpoint answers `provider_failed`, before the credential is read and the
//! session counted.
//!
//! A provider that answers `401` or `403` refused the member's credential (cloudspec a910c53,
//! `story:credential-member-state`): the gateway sends `RecordCredentialRejected {member_id,
//! reason, at}` (reason `expired` or `revoked` when the provider's error message says so, else
//! `unauthorized`; `at` the gateway's clock), which moves the member `Rejected` and ends its
//! session with nothing spent, so the gateway sends no `EndSession` for it. The invocation then
//! opens a new session, which the pool binds to another `Active` member or holds; held, it
//! answers `limit_exceeded` (with no `held_until` when no member of the model is `Active`). A
//! line `credential_rejected` with the session, member, model and reason goes to standard error.
//! Standard error gets one line per invocation with its route or its session and member, the model
//! and the token counts, never the input, the output or a credential.

use std::collections::BTreeMap;
use std::io;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};

use weft_platform::providers::claude;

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
    /// The base URL of each provider of `--providers` that the gateway calls, by provider id: the
    /// claude providers' endpoints ([`provider_routes`]).
    pub providers: BTreeMap<String, String>,
    /// The local model runtime's base URL.
    pub local: Option<String>,
    /// The local routes: `<name>@<version>` to the name the local runtime knows the model by.
    pub local_models: BTreeMap<String, String>,
    /// The largest input taken, in bytes.
    pub max_input_bytes: usize,
    /// How long the provider may take to answer.
    pub timeout: Duration,
}

/// The defaults of `--max-input-bytes` and `--timeout-ms`, and of `max_tokens` of an invocation.
const DEFAULT_MAX_INPUT_BYTES: usize = 1024 * 1024;
const DEFAULT_TIMEOUT_MS: u64 = 60_000;
const DEFAULT_MAX_TOKENS: i64 = 1024;

/// The headers of the Messages API the provider is called with.
const ANTHROPIC_VERSION: &str = "2023-06-01";
const ANTHROPIC_BETA: &str = "oauth-2025-04-20";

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

/// Answers one request (the paths of the module documentation).
pub fn route(config: &Config, request: &Request) -> Response {
    match (request.method.as_str(), request.path.as_str()) {
        ("GET", "/models") => match list_models(config) {
            Ok(models) => Response::json(200, &json!({ "models": models })),
            Err(response) => response,
        },
        ("POST", "/invoke") => match invoke(config, &request.body) {
            Ok(done) => Response::json(
                200,
                &json!({
                    "output": done.output, "input_tokens": done.input_tokens,
                    "output_tokens": done.output_tokens, "session_id": done.session_id,
                    "member_id": done.member_id,
                }),
            ),
            Err(response) => response,
        },
        ("POST", "/invoke_streaming") => match invoke(config, &request.body) {
            Ok(done) => {
                let chunk = json!({ "chunk": done.output });
                let end = json!({
                    "input_tokens": done.input_tokens, "output_tokens": done.output_tokens,
                    "session_id": done.session_id, "member_id": done.member_id,
                });
                Response {
                    status: 200,
                    content_type: "application/x-ndjson",
                    body: format!("{chunk}\n{end}\n").into_bytes(),
                }
            }
            Err(response) => response,
        },
        _ => error(404, "not_found"),
    }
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

/// One invocation (the steps of the module documentation).
///
/// # Errors
///
/// The answer of a refusal or failure.
pub fn invoke(config: &Config, body: &[u8]) -> Result<Invoked, Response> {
    let input: Value = serde_json::from_slice(body).map_err(|_| error(400, "bad_request"))?;
    let (Some(name), Some(version)) = (input["model"].as_str(), input["version"].as_str()) else {
        return Err(error(400, "bad_request"));
    };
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
        return invoke_local(config, local, &model, runtime_model, &messages, max_tokens);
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

    // Each member the provider refuses is rejected and leaves the model's Active members, so the
    // loop ends within one round per member: bound to a member that answers, or held.
    for _ in 0..=rows.len() {
        let session_id = next_session_id();
        let session = json!({"session_id": session_id, "model": model});
        pool_json(config, "POST", "/commands/OpenSession", &session)?;
        let bind = json!({"session_id": session_id, "model": model, "used_at": now()});
        let bound = pool_json(config, "POST", "/commands/BindSession", &bind)?;
        if bound["outcome"] != "bound" {
            let held_until = bound["row"]["held_until"].clone();
            eprintln!("refused session={session_id} model={model} refusal=limit_exceeded");
            return Err(Response::json(
                429,
                &json!({"refusal": "limit_exceeded", "session_id": session_id, "held_until": held_until}),
            ));
        }
        let member_id = bound["row"]["member_id"]
            .as_str()
            .ok_or_else(|| error(502, "pool_failed"))?
            .to_string();
        let row = rows
            .iter()
            .find(|row| row["member_id"] == member_id.as_str())
            .ok_or_else(|| error(502, "pool_failed"))?;
        let secret = row["secret"]
            .as_str()
            .ok_or_else(|| error(502, "pool_failed"))?
            .to_string();
        let endpoint = endpoint_of(config, row, &session_id, &member_id)?;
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

        let called = match call_provider(config, endpoint, &credential, &provider_body) {
            Err(Failed::Rejected(reason)) => {
                record_rejected(config, &member_id, reason)?;
                eprintln!(
                    "credential_rejected session={session_id} member={member_id} model={model} reason={reason}"
                );
                continue;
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

/// The base URL the gateway calls for the member of `row`: its provider's endpoint when it names
/// one, else `--provider`.
///
/// # Errors
///
/// `provider_failed` for a provider `--providers` gives no endpoint of, before any credential is
/// read or the session counted.
fn endpoint_of<'a>(
    config: &'a Config,
    row: &Value,
    session_id: &str,
    member_id: &str,
) -> Result<&'a str, Response> {
    let Some(provider_id) = row["provider_id"].as_str() else {
        return Ok(&config.provider);
    };
    config
        .providers
        .get(provider_id)
        .map(String::as_str)
        .ok_or_else(|| {
            eprintln!(
                "provider_unknown session={session_id} member={member_id} provider={provider_id}"
            );
            error(502, "provider_failed")
        })
}

/// The routes of the providers of a providers file ([`crate::providers_file`]): the endpoint of
/// each provider whose adapter is `claude` (the Messages API), by provider id. A provider of
/// another adapter gets none: the gateway does not speak its API.
pub fn provider_routes(providers: &[providers_file::Provider]) -> BTreeMap<String, String> {
    providers
        .iter()
        .filter(|provider| provider.adapter == claude::ADAPTER)
        .map(|provider| (provider.provider_id.clone(), provider.endpoint.clone()))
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
    let answer = http_json::request(
        local,
        "POST",
        "/v1/chat/completions",
        &[],
        body.to_string().as_bytes(),
        config.timeout,
    )
    .map_err(|failure| match failure.kind() {
        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock => refusal(504, "timeout"),
        _ => {
            eprintln!("local_failed model={model} error={failure}");
            error(502, "local_failed")
        }
    })?;
    if answer.status != 200 {
        eprintln!("local_failed model={model} status={}", answer.status);
        return Err(error(502, "local_failed"));
    }
    let answer: Value =
        serde_json::from_slice(&answer.body).map_err(|_| error(502, "local_failed"))?;
    let output = answer["choices"][0]["message"]["content"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let (Some(input_tokens), Some(output_tokens)) = (
        answer["usage"]["prompt_tokens"].as_i64(),
        answer["usage"]["completion_tokens"].as_i64(),
    ) else {
        return Err(error(502, "local_failed"));
    };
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
    /// Any other failure, with the gateway's answer.
    Answer(Response),
}

/// The rejection reason of a provider's `401` or `403` answer: `expired` or `revoked` when the
/// message of its error (the Messages API's `{"error": {"message"}}`) says so, else
/// `unauthorized`. The message is read, never logged.
fn rejection_reason(body: &[u8]) -> &'static str {
    let message = serde_json::from_slice::<Value>(body)
        .ok()
        .and_then(|body| body["error"]["message"].as_str().map(str::to_lowercase))
        .unwrap_or_default();
    if message.contains("expired") {
        "expired"
    } else if message.contains("revoked") {
        "revoked"
    } else {
        "unauthorized"
    }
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
    if answer.status != 200 {
        eprintln!("provider_failed status={}", answer.status);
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
/// ([`crate::providers_file`]): the endpoints of its claude providers ([`provider_routes`]). Prints
/// `listening <address>` once it listens and serves until it is ended.
///
/// # Errors
///
/// Arguments that do not read (`--local-models` without `--local` among them), a providers file
/// that does not read, or an address that does not bind.
pub fn run(args: &[String]) -> io::Result<()> {
    let mut listen = None;
    let mut pool = None;
    let mut provider = None;
    let mut providers = BTreeMap::new();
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
            "--providers" => providers = provider_routes(&providers_file::read(&value()?)?),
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
        providers,
        local,
        local_models,
        max_input_bytes,
        timeout: Duration::from_millis(timeout_ms),
    };
    let listen = listen.ok_or_else(|| usage("--listen <address> is required"))?;
    let address = http_json::serve(&listen, move |request| route(&config, request))?;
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

fn usage(message: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        format!(
            "{message}; usage: model-gateway --listen <address> --pool <url> --provider <url> [--providers <file>] [--local <url> --local-models <name>@<version>[=<runtime model>],...] [--max-input-bytes N] [--timeout-ms N]"
        ),
    )
}
