//! A local model runtime on loopback for [`crate::model_gateway`]'s `--local`, for the tests,
//! which serve this [`LocalStub`] in their own process. It mimics the one endpoint of the local
//! runtime the gateway calls, the OpenAI-compatible chat endpoint that Ollama serves (and other
//! local runtimes with it), and calls no model.
//!
//! `POST /v1/chat/completions` with `{"model", "messages", "max_tokens", "stream": false}` answers
//! `200` with a chat completion: `{"id", "object": "chat.completion", "created", "model",
//! "choices": [{"index": 0, "message": {"role": "assistant", "content": "local:<text of the last
//! message>"}, "finish_reason": "stop"}], "usage": {"prompt_tokens": <bytes of the text of every
//! message>, "completion_tokens": <bytes of the output>, "total_tokens"}}`. A message's `content` is
//! a string or a list of parts, whose `text` parts count. A body that does not read, or that asks
//! for a stream, answers `400` in the API's error shape `{"error": {"message", "type"}}`. It takes
//! no credential and asks for none; it records the `Authorization` header of each call, absent or
//! not, so a test can show that none arrived.

use std::sync::Mutex;

use serde_json::{json, Value};

use crate::http_json::{Request, Response};

/// One call the stub answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalCall {
    /// The model the call named.
    pub model: String,
    /// The call's `Authorization` header, if it had one.
    pub authorization: Option<String>,
}

/// The stub: the calls it answered, in order.
#[derive(Debug, Default)]
pub struct LocalStub {
    calls: Mutex<Vec<LocalCall>>,
}

fn api_error(status: u16, kind: &str, message: &str) -> Response {
    Response::json(
        status,
        &json!({"error": {"message": message, "type": kind}}),
    )
}

/// The text of a message's `content`: the string, or its `text` parts joined.
fn text_of(content: &Value) -> String {
    match content {
        Value::String(text) => text.clone(),
        Value::Array(parts) => parts
            .iter()
            .filter(|part| part["type"] == "text")
            .filter_map(|part| part["text"].as_str())
            .collect(),
        _ => String::new(),
    }
}

impl LocalStub {
    /// A stub that has answered no call.
    pub fn new() -> Self {
        Self::default()
    }

    /// The calls so far, in order.
    pub fn calls(&self) -> Vec<LocalCall> {
        self.calls
            .lock()
            .map(|calls| calls.clone())
            .unwrap_or_default()
    }

    /// Answers one request (the endpoint of the module documentation).
    pub fn route(&self, request: &Request) -> Response {
        if (request.method.as_str(), request.path.as_str()) != ("POST", "/v1/chat/completions") {
            return api_error(404, "not_found", "not found");
        }
        let body: Value = serde_json::from_slice(&request.body).unwrap_or(Value::Null);
        let (Some(model), Some(messages)) = (body["model"].as_str(), body["messages"].as_array())
        else {
            return api_error(
                400,
                "invalid_request_error",
                "model and messages are required",
            );
        };
        if body["stream"] == true {
            return api_error(400, "invalid_request_error", "the stub does not stream");
        }
        if let Ok(mut calls) = self.calls.lock() {
            calls.push(LocalCall {
                model: model.to_string(),
                authorization: request.header("authorization").map(str::to_string),
            });
        }
        let prompt_tokens: usize = messages
            .iter()
            .map(|message| text_of(&message["content"]).len())
            .sum();
        let last = messages
            .last()
            .map(|message| text_of(&message["content"]))
            .unwrap_or_default();
        let output = format!("local:{last}");
        let completion_tokens = output.len();
        Response::json(
            200,
            &json!({
                "id": "chatcmpl-stub", "object": "chat.completion", "created": 0, "model": model,
                "choices": [{
                    "index": 0, "message": {"role": "assistant", "content": output},
                    "finish_reason": "stop",
                }],
                "usage": {
                    "prompt_tokens": prompt_tokens, "completion_tokens": completion_tokens,
                    "total_tokens": prompt_tokens + completion_tokens,
                },
            }),
        )
    }
}
