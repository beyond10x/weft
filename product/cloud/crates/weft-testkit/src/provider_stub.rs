//! `model-provider-stub`: a provider on loopback for [`crate::model_gateway`]'s `--provider`, for a
//! run on the host and for the tests, which serve this same [`Stub`] in their own process. It
//! mimics the one endpoint of the Anthropic Messages API the gateway calls and calls no model.
//!
//! `POST /v1/messages` with `Authorization: Bearer <credential>`, `anthropic-version` and
//! `anthropic-beta` headers and `{"model", "max_tokens", "messages"}` answers `200` with a message:
//! `{"id", "type": "message", "role": "assistant", "model", "content": [{"type": "text", "text":
//! "echo:<text of the last message>"}], "stop_reason": "end_turn", "usage": {"input_tokens":
//! <bytes of the text of every message>, "output_tokens": <bytes of the output>}}`. A message's
//! `content` is a string or a list of blocks, whose `text` blocks count. Without a credential, or
//! with one a test made the stub refuse ([`Stub::rejecting`]), the answer is `401`, with one a test
//! made the stub rate limit ([`Stub::limiting`]) `429` (`rate_limit_error`), without either header
//! or with a body that does not read `400`, in the API's
//! error shape `{"type": "error", "error": {"type", "message"}}`. Standard error gets one line per
//! call that says whether a credential arrived and the token counts, never the credential, the
//! input or the output.

use std::io;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use serde_json::{json, Value};

use crate::http_json::{self, Request, Response};

/// The stub: how long it waits before each answer, and the credentials it was called with, in
/// order, for a test to read; the program never prints them.
#[derive(Debug, Default)]
pub struct Stub {
    delay: Duration,
    seen: Mutex<Vec<String>>,
    calls: AtomicU64,
    rejected: Vec<String>,
    limited: Vec<String>,
    retry_after: Option<u64>,
}

fn api_error(status: u16, kind: &str, message: &str) -> Response {
    Response::json(
        status,
        &json!({"type": "error", "error": {"type": kind, "message": message}}),
    )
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

impl Stub {
    /// A stub that answers `401` (`authentication_error`) to a call with one of `credentials`,
    /// as a provider answers a credential it refuses, and as [`Stub::new`] with no delay to any
    /// other.
    pub fn rejecting(credentials: &[&str]) -> Self {
        Self {
            rejected: credentials
                .iter()
                .map(|value| (*value).to_string())
                .collect(),
            ..Self::default()
        }
    }

    /// A stub that answers `429` (`rate_limit_error`) to a call with one of `credentials`, as a
    /// provider answers a credential over its rate limit, and as [`Stub::new`] with no delay to
    /// any other.
    pub fn limiting(credentials: &[&str]) -> Self {
        Self {
            limited: credentials
                .iter()
                .map(|value| (*value).to_string())
                .collect(),
            ..Self::default()
        }
    }

    /// This stub with a `Retry-After: <seconds>` header on each `429` it answers; without it the
    /// `429` carries no such header.
    #[must_use]
    pub fn retry_after(mut self, seconds: u64) -> Self {
        self.retry_after = Some(seconds);
        self
    }

    /// A stub that waits `delay` before each answer.
    pub fn new(delay: Duration) -> Self {
        Self {
            delay,
            ..Self::default()
        }
    }

    /// The credentials of the calls so far, in order.
    pub fn credentials_seen(&self) -> Vec<String> {
        self.seen
            .lock()
            .map(|seen| seen.clone())
            .unwrap_or_default()
    }

    /// Answers one request (the endpoint of the module documentation).
    pub fn route(&self, request: &Request) -> Response {
        std::thread::sleep(self.delay);
        if (request.method.as_str(), request.path.as_str()) != ("POST", "/v1/messages") {
            return api_error(404, "not_found_error", "not found");
        }
        let credential = request
            .header("authorization")
            .and_then(|value| value.strip_prefix("Bearer "))
            .filter(|value| !value.is_empty());
        let Some(credential) = credential else {
            eprintln!("invoke credential=absent");
            return api_error(401, "authentication_error", "no credential");
        };
        if request.header("anthropic-version").is_none()
            || request.header("anthropic-beta").is_none()
        {
            return api_error(
                400,
                "invalid_request_error",
                "anthropic-version and anthropic-beta are required",
            );
        }
        if let Ok(mut seen) = self.seen.lock() {
            seen.push(credential.to_string());
        }
        if self.rejected.iter().any(|rejected| rejected == credential) {
            eprintln!("invoke credential=rejected");
            return api_error(401, "authentication_error", "invalid credential");
        }
        if self.limited.iter().any(|limited| limited == credential) {
            eprintln!("invoke credential=limited");
            let answer = api_error(429, "rate_limit_error", "rate limited");
            return match self.retry_after {
                Some(seconds) => answer.with_header("Retry-After", &seconds.to_string()),
                None => answer,
            };
        }
        let body: Value = serde_json::from_slice(&request.body).unwrap_or(Value::Null);
        let Some(messages) = body["messages"].as_array() else {
            return api_error(400, "invalid_request_error", "messages is required");
        };
        let input_tokens: usize = messages
            .iter()
            .map(|message| text_of(&message["content"]).len())
            .sum();
        let last = messages
            .last()
            .map(|message| text_of(&message["content"]))
            .unwrap_or_default();
        let output = format!("echo:{last}");
        let output_tokens = output.len();
        eprintln!(
            "invoke credential=present input_tokens={input_tokens} output_tokens={output_tokens}"
        );
        let id = self.calls.fetch_add(1, Ordering::SeqCst);
        Response::json(
            200,
            &json!({
                "id": format!("msg_stub_{id}"), "type": "message", "role": "assistant",
                "model": body["model"], "content": [{"type": "text", "text": output}],
                "stop_reason": "end_turn", "stop_sequence": null,
                "usage": {"input_tokens": input_tokens, "output_tokens": output_tokens},
            }),
        )
    }
}

/// Runs the program: `model-provider-stub --listen <address> [--delay-ms N]`. Prints `listening
/// <address>` once it listens and serves until it is ended.
///
/// # Errors
///
/// Arguments that do not read, or an address that does not bind.
pub fn run(args: &[String]) -> io::Result<()> {
    let mut listen = None;
    let mut delay_ms = 0;
    let mut words = args.iter();
    while let Some(word) = words.next() {
        match (word.as_str(), words.next()) {
            ("--listen", Some(value)) => listen = Some(value.clone()),
            ("--delay-ms", Some(value)) => {
                delay_ms = value
                    .parse()
                    .map_err(|_| usage("--delay-ms takes a number"))?;
            }
            _ => return Err(usage(&format!("unknown argument or missing value {word}"))),
        }
    }
    let listen = listen.ok_or_else(|| usage("--listen <address> is required"))?;
    let stub = Stub::new(Duration::from_millis(delay_ms));
    let address = http_json::serve(&listen, move |request| stub.route(request))?;
    println!("listening {address}");
    loop {
        std::thread::park();
    }
}

fn usage(message: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        format!("{message}; usage: model-provider-stub --listen <address> [--delay-ms N]"),
    )
}
