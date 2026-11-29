//! `model-gateway`: the contract `model_endpoint/1` served over HTTP/JSON as the part `gateway` of
//! the architecture `model-gateway-host`, over a [`crate::credential_pool`] and one provider.
//!
//! Paths:
//!
//! - `GET /models` (list_models): `200 {"models": [{"name": .., "version": ..}]}`. The models are
//!   those of the pool's members (view `Members`): a member's `model` is `<name>@<version>`, split
//!   at its last `@`.
//! - `POST /invoke` (invoke) with `{"model": .., "version": .., "input": "<text>"}` or, passed
//!   through to the provider, `{"model": .., "version": .., "messages": [..], "max_tokens": ..}`
//!   (`max_tokens` optional, default 1024): `200 {"output": .., "input_tokens": ..,
//!   "output_tokens": .., "session_id": .., "member_id": ..}`.
//! - `POST /invoke_streaming` (invoke_streaming), the same input: `200`, `application/x-ndjson`,
//!   lines `{"chunk": ..}` and last the token counts with the session and member. The provider is
//!   called with a request and response, so the whole output is one chunk.
//!
//! The contract's refusals answer `{"refusal": "<code>"}`: `model_unknown` (`404`, no member of
//! the pool serves `<name>@<version>`), `input_too_large` (`413`, an `input` text, or the JSON of
//! `messages`, over `--max-input-bytes`), `limit_exceeded` (`429`, the pool held the session; the answer adds
//! `session_id` and `held_until`), `timeout` (`504`, the provider did not answer within
//! `--timeout-ms`). Other failures answer `{"error": "<code>"}`: `bad_request` (`400`),
//! `pool_failed` (`502`), `provider_failed` (`502`), `credential_missing` (`500`, naming the
//! secret, never a value).
//!
//! One invocation: `OpenSession` and `BindSession` at the pool. Held: `limit_exceeded`, and the
//! session stays held (the domain's `ReleaseSession` refuses until its reset). Bound: the member's
//! credential is the gateway's environment variable named by the member's secret (the runtime
//! loads `credentials.env` into the environment); `CountSession` counts the bound session; the
//! provider is called as the Anthropic Messages API, `POST <provider>/v1/messages` with
//! `Authorization: Bearer <credential>`, `anthropic-version: 2023-06-01`, `anthropic-beta:
//! oauth-2025-04-20` and `{"model": <name>, "max_tokens", "messages"}` (an `input` text becomes one
//! user message); the output is the text of the answer's `text` blocks, the token counts its
//! `usage.input_tokens` and `usage.output_tokens`; and `RecordLimit`
//! records the member's remaining quota less the invocation's tokens (at least 0, the window
//! unchanged). The domain has no end of a bound session: `Bound` is terminal, `ReleaseSession`
//! moves only a held session back to pending, and nothing lowers `live`, so a member takes at most
//! `cap` invocations. Standard error gets one line per invocation with its session, member, model
//! and token counts, never the input, the output or a credential.

use std::io;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};

use crate::http_json::{self, Answer, Request, Response};

/// How long a call to the pool may take.
const POOL_LIMIT: Duration = Duration::from_secs(10);

/// What the gateway was started with.
#[derive(Debug, Clone)]
pub struct Config {
    /// The pool's base URL.
    pub pool: String,
    /// The provider's base URL.
    pub provider: String,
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
    /// The pool's session.
    pub session_id: String,
    /// The member the session was bound to.
    pub member_id: String,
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
    let mut models: Vec<(String, String)> = members(config)?
        .iter()
        .filter_map(|row| row["model"].as_str())
        .map(|model| match model.rsplit_once('@') {
            Some((name, version)) => (name.to_string(), version.to_string()),
            None => (model.to_string(), String::new()),
        })
        .collect();
    models.sort();
    models.dedup();
    Ok(models
        .into_iter()
        .map(|(name, version)| json!({"name": name, "version": version}))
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
    let provider_body = json!({"model": name, "max_tokens": max_tokens, "messages": messages});
    let model = format!("{name}@{version}");
    let rows = members(config)?;
    if !rows.iter().any(|row| row["model"] == model.as_str()) {
        return Err(refusal(404, "model_unknown"));
    }

    let session_id = next_session_id();
    let session = json!({"session_id": session_id, "model": model});
    pool_json(config, "POST", "/commands/OpenSession", &session)?;
    let bound = pool_json(config, "POST", "/commands/BindSession", &session)?;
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
    let secret = rows
        .iter()
        .find(|row| row["member_id"] == member_id.as_str())
        .and_then(|row| row["secret"].as_str())
        .ok_or_else(|| error(502, "pool_failed"))?
        .to_string();
    let Some(credential) = std::env::var_os(&secret).and_then(|value| value.into_string().ok())
    else {
        eprintln!("credential_missing session={session_id} member={member_id} secret={secret}");
        return Err(Response::json(
            500,
            &json!({"error": "credential_missing", "secret": secret}),
        ));
    };
    pool_json(
        config,
        "POST",
        "/commands/CountSession",
        &json!({ "member_id": member_id }),
    )?;

    let (output, input_tokens, output_tokens) = call_provider(config, &credential, &provider_body)?;
    record_limit(config, &member_id, input_tokens + output_tokens)?;
    eprintln!(
        "invoke session={session_id} member={member_id} model={model} input_tokens={input_tokens} output_tokens={output_tokens}"
    );
    Ok(Invoked {
        output,
        input_tokens,
        output_tokens,
        session_id,
        member_id,
    })
}

fn call_provider(
    config: &Config,
    credential: &str,
    body: &Value,
) -> Result<(String, i64, i64), Response> {
    let authorization = format!("Bearer {credential}");
    let answer = http_json::request(
        &config.provider,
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
        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock => refusal(504, "timeout"),
        _ => error(502, "provider_failed"),
    })?;
    if answer.status != 200 {
        eprintln!("provider_failed status={}", answer.status);
        return Err(error(502, "provider_failed"));
    }
    let answer: Value =
        serde_json::from_slice(&answer.body).map_err(|_| error(502, "provider_failed"))?;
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
        _ => Err(error(502, "provider_failed")),
    }
}

fn record_limit(config: &Config, member_id: &str, tokens: i64) -> Result<(), Response> {
    let rows = members(config)?;
    let member = rows
        .iter()
        .find(|row| row["member_id"] == member_id)
        .ok_or_else(|| error(502, "pool_failed"))?;
    let remaining = member["remaining"].as_i64().unwrap_or(0);
    pool_json(
        config,
        "POST",
        "/commands/RecordLimit",
        &json!({
            "member_id": member_id,
            "remaining": remaining.saturating_sub(tokens).max(0),
            "resets_at": member["resets_at"],
        }),
    )?;
    Ok(())
}

/// Runs the program: `model-gateway --listen <address> --pool <url> --provider <url>
/// [--max-input-bytes N] [--timeout-ms N]`. Prints `listening <address>` once it listens and
/// serves until it is ended.
///
/// # Errors
///
/// Arguments that do not read, or an address that does not bind.
pub fn run(args: &[String]) -> io::Result<()> {
    let mut listen = None;
    let mut pool = None;
    let mut provider = None;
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
    let config = Config {
        pool: pool.ok_or_else(|| usage("--pool <url> is required"))?,
        provider: provider.ok_or_else(|| usage("--provider <url> is required"))?,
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

fn usage(message: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        format!(
            "{message}; usage: model-gateway --listen <address> --pool <url> --provider <url> [--max-input-bytes N] [--timeout-ms N]"
        ),
    )
}
