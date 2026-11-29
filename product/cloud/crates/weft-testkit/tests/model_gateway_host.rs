//! The programs of cloudspec's architecture `model-gateway-host`
//! (`story:model-gateway-host-programs`): `credential-pool` serves the domain `cloud.credentials`,
//! `model-gateway` serves `model_endpoint/1` over it, and `model-provider-stub` is the provider of
//! a run on the host.
//!
//! Each test starts pool and gateway as child processes on `127.0.0.1:0` and the provider stub
//! (`Stub`, the one implementation of `model-provider-stub`) on loopback in this test process,
//! where its record of the credentials it was called with can be read. The gateway reads each
//! member's credential from its own environment by the member's secret name. No request leaves
//! loopback, no model is called.

use std::fs::File;
use std::io::{BufRead, BufReader};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use weft_testkit::http_json;
use weft_testkit::provider_stub::Stub;
use weft_testkit::TempDir;

const POOL: &str = env!("CARGO_BIN_EXE_credential-pool");
const GATEWAY: &str = env!("CARGO_BIN_EXE_model-gateway");
const PROVIDER: &str = env!("CARGO_BIN_EXE_model-provider-stub");
const WAIT: Duration = Duration::from_secs(10);

/// A started program, killed on drop.
struct Program {
    child: Child,
    address: SocketAddr,
}

impl Program {
    /// Starts `binary` with `args` and `envs`, its standard error into `log`, and reads its first
    /// line of standard output, `listening <address>`.
    fn start(binary: &str, args: &[String], envs: &[(&str, &str)], log: PathBuf) -> Self {
        let mut command = Command::new(binary);
        command
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::from(File::create(&log).expect("the log file opens")));
        for (key, value) in envs {
            command.env(key, value);
        }
        let mut child = command
            .spawn()
            .unwrap_or_else(|error| panic!("cannot start {binary}: {error}"));
        let stdout = child.stdout.take().expect("stdout is piped");
        let (send, received) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut line = String::new();
            let _ = BufReader::new(stdout).read_line(&mut line);
            let _ = send.send(line);
        });
        let line = received.recv_timeout(WAIT).unwrap_or_default();
        let address = line
            .strip_prefix("listening ")
            .and_then(|rest| rest.trim().parse().ok());
        let Some(address) = address else {
            let _ = child.kill();
            let _ = child.wait();
            panic!(
                "{binary} printed no listening line: {line:?}; its log: {}",
                std::fs::read_to_string(&log).unwrap_or_default()
            );
        };
        Self { child, address }
    }

    fn url(&self) -> String {
        format!("http://{}", self.address)
    }
}

impl Drop for Program {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The pool, the gateway and the stub provider of one test.
struct Host {
    _dir: TempDir,
    pool: Program,
    gateway: Program,
    gateway_log: PathBuf,
    provider: Arc<Stub>,
}

/// The credentials the gateway's environment holds, as `credentials.env` would give them.
const CREDENTIALS: &[(&str, &str)] = &[
    ("MODEL_CREDENTIAL_A", "credential-value-a"),
    ("MODEL_CREDENTIAL_B", "credential-value-b"),
    ("MODEL_CREDENTIAL_C", "credential-value-c"),
];

impl Host {
    /// Starts the pool with `members` loaded from its members file, a stub provider that waits
    /// `provider_delay` before it answers, and the gateway with `gateway_args` added to its own.
    fn start(members: &[Value], provider_delay: Duration, gateway_args: &[&str]) -> Self {
        let dir = TempDir::new();
        let stub = Arc::new(Stub::new(provider_delay));
        let served = Arc::clone(&stub);
        let provider = http_json::serve("127.0.0.1:0", move |request| served.route(request))
            .expect("the stub provider listens");

        let members_file = dir.path().join("members.json");
        std::fs::write(&members_file, Value::from(members.to_vec()).to_string())
            .expect("the members file writes");
        let pool = Program::start(
            POOL,
            &[
                "--listen".into(),
                "127.0.0.1:0".into(),
                "--members".into(),
                members_file.display().to_string(),
            ],
            &[],
            dir.path().join("pool.log"),
        );

        let mut args: Vec<String> = [
            "--listen",
            "127.0.0.1:0",
            "--pool",
            &pool.url(),
            "--provider",
            &format!("http://{provider}"),
        ]
        .iter()
        .map(|word| word.to_string())
        .collect();
        args.extend(gateway_args.iter().map(|word| word.to_string()));
        let gateway_log = dir.path().join("gateway.log");
        let gateway = Program::start(GATEWAY, &args, CREDENTIALS, gateway_log.clone());
        Self {
            _dir: dir,
            pool,
            gateway,
            gateway_log,
            provider: stub,
        }
    }

    fn invoke(&self, model: &str, version: &str, input: &str) -> (u16, Value) {
        post(
            &self.gateway.url(),
            "/invoke",
            &json!({"model": model, "version": version, "input": input}),
        )
    }

    fn session(&self, session_id: &str) -> Value {
        let (status, sessions) = get(&self.pool.url(), "/views/Sessions");
        assert_eq!(status, 200, "Sessions: {sessions}");
        sessions
            .as_array()
            .expect("Sessions is a list")
            .iter()
            .find(|row| row["session_id"] == session_id)
            .unwrap_or_else(|| panic!("no session {session_id} in {sessions}"))
            .clone()
    }

    fn member(&self, member_id: &str) -> Value {
        let (status, members) = get(&self.pool.url(), "/views/Members");
        assert_eq!(status, 200, "Members: {members}");
        members
            .as_array()
            .expect("Members is a list")
            .iter()
            .find(|row| row["member_id"] == member_id)
            .unwrap_or_else(|| panic!("no member {member_id} in {members}"))
            .clone()
    }

    fn credentials_seen(&self) -> Vec<String> {
        self.provider.credentials_seen()
    }
}

fn post(base: &str, path: &str, body: &Value) -> (u16, Value) {
    let answer = http_json::request(base, "POST", path, &[], body.to_string().as_bytes(), WAIT)
        .unwrap_or_else(|error| panic!("POST {base}{path}: {error}"));
    (answer.status, parse(&answer.body))
}

fn get(base: &str, path: &str) -> (u16, Value) {
    let answer = http_json::request(base, "GET", path, &[], &[], WAIT)
        .unwrap_or_else(|error| panic!("GET {base}{path}: {error}"));
    (answer.status, parse(&answer.body))
}

fn parse(body: &[u8]) -> Value {
    serde_json::from_slice(body)
        .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(body).into_owned()))
}

fn now() -> i64 {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("after the epoch")
        .as_secs();
    i64::try_from(seconds).expect("fits")
}

fn member(id: &str, secret: &str, model: &str, cap: i64, remaining: i64, resets_at: i64) -> Value {
    json!({
        "member_id": id, "secret": secret, "model": model,
        "cap": cap, "remaining": remaining, "resets_at": resets_at,
    })
}

/// Acceptance 1: an invocation through the gateway reads the provider's answer and token counts,
/// and its session is bound to the member the order rule picks: fewest live sessions, then the
/// most remaining quota, then the member id. The credential the provider saw is that member's.
#[test]
fn an_invocation_is_bound_to_the_member_the_order_rule_picks() {
    let resets = now() + 3600;
    let host = Host::start(
        &[
            member("a", "MODEL_CREDENTIAL_A", "m@1", 4, 100, resets),
            member("b", "MODEL_CREDENTIAL_B", "m@1", 4, 500, resets),
            member("c", "MODEL_CREDENTIAL_C", "other@1", 4, 9000, resets),
        ],
        Duration::ZERO,
        &[],
    );

    let (status, models) = get(&host.gateway.url(), "/models");
    assert_eq!(status, 200, "list_models: {models}");
    assert_eq!(
        models,
        json!({"models": [{"name": "m", "version": "1"}, {"name": "other", "version": "1"}]})
    );

    // Both members of m@1 have no live session; b has more quota left than a.
    let (status, first) = host.invoke("m", "1", "hello there");
    assert_eq!(status, 200, "invoke: {first}");
    assert_eq!(first["output"], "echo:hello there");
    assert_eq!(first["input_tokens"], 11);
    assert_eq!(first["output_tokens"], 16);
    let session_id = first["session_id"].as_str().expect("a session id");
    let session = host.session(session_id);
    assert_eq!(session["state"], "Bound", "{session}");
    assert_eq!(session["member_id"], "b", "{session}");
    assert_eq!(session["model"], "m@1", "{session}");
    assert_eq!(host.credentials_seen(), vec!["credential-value-b"]);
    let b = host.member("b");
    assert_eq!(b["live"], 1, "{b}");
    assert_eq!(b["remaining"], 500 - 27, "{b}");

    // b now has one live session, a none: a comes first though b has more quota left.
    let (status, second) = host.invoke("m", "1", "hello again");
    assert_eq!(status, 200, "invoke: {second}");
    let session = host.session(second["session_id"].as_str().expect("a session id"));
    assert_eq!(session["member_id"], "a", "{session}");
    assert_eq!(
        host.credentials_seen(),
        vec!["credential-value-b", "credential-value-a"]
    );

    // invoke_streaming with a messages body passed through: the output in chunks, ending with the
    // token counts.
    let body = json!({
        "model": "other", "version": "1", "max_tokens": 64,
        "messages": [{"role": "user", "content": [{"type": "text", "text": "stream me"}]}],
    });
    let answer = http_json::request(
        &host.gateway.url(),
        "POST",
        "/invoke_streaming",
        &[],
        body.to_string().as_bytes(),
        WAIT,
    )
    .expect("invoke_streaming answers");
    assert_eq!(answer.status, 200);
    let lines: Vec<Value> = String::from_utf8_lossy(&answer.body)
        .lines()
        .map(|line| serde_json::from_str(line).expect("each line is JSON"))
        .collect();
    let chunks: String = lines
        .iter()
        .filter_map(|line| line["chunk"].as_str())
        .collect();
    assert_eq!(chunks, "echo:stream me");
    let last = lines.last().expect("a last line");
    assert_eq!(last["input_tokens"], 9, "{last}");
    assert_eq!(last["output_tokens"], 14, "{last}");

    // The gateway logs token counts, never the input, the output or a credential.
    let log = std::fs::read_to_string(&host.gateway_log).expect("the gateway log reads");
    assert!(log.contains("input_tokens=11 output_tokens=16"), "{log}");
    for secret in ["hello", "echo:", "stream me", "credential-value"] {
        assert!(!log.contains(secret), "the log holds {secret:?}: {log}");
    }
}

/// Acceptance 2: when every member of a model is full (one at its cap of live sessions, one out of
/// quota), the gateway answers `limit_exceeded` and the pool holds the session until the earliest
/// reset of a member of that model.
#[test]
fn a_full_model_answers_limit_exceeded_and_holds_the_session_until_the_earliest_reset() {
    let now = now();
    let host = Host::start(
        &[
            member("a", "MODEL_CREDENTIAL_A", "m@1", 1, 100, now + 7200),
            // One invocation (11 + 16 tokens) uses b's quota up.
            member("b", "MODEL_CREDENTIAL_B", "m@1", 4, 27, now + 3600),
            member("c", "MODEL_CREDENTIAL_C", "other@1", 1, 100, now + 60),
        ],
        Duration::ZERO,
        &[],
    );

    let (status, first) = host.invoke("m", "1", "hello there");
    assert_eq!(status, 200, "invoke: {first}");
    assert_eq!(first["member_id"], "a");
    let (status, second) = host.invoke("m", "1", "hello there");
    assert_eq!(status, 200, "invoke: {second}");
    assert_eq!(second["member_id"], "b");
    assert_eq!(host.member("a")["live"], 1);
    assert_eq!(host.member("b")["remaining"], 0);

    let (status, refused) = host.invoke("m", "1", "hello there");
    assert_eq!(status, 429, "{refused}");
    assert_eq!(refused["refusal"], "limit_exceeded", "{refused}");
    let session = host.session(refused["session_id"].as_str().expect("a session id"));
    assert_eq!(session["state"], "Held", "{session}");
    assert_eq!(session["held_until"], now + 3600, "{session}");
    assert_eq!(session["member_id"], Value::Null, "{session}");
    assert_eq!(
        host.credentials_seen().len(),
        2,
        "no provider call for a held session"
    );
}

/// The other refusals of `model_endpoint/1`: `model_unknown`, `input_too_large`, `timeout`.
#[test]
fn the_gateway_answers_the_refusals_of_the_contract() {
    let resets = now() + 3600;
    let host = Host::start(
        &[member("a", "MODEL_CREDENTIAL_A", "m@1", 8, 1000, resets)],
        Duration::from_millis(600),
        &["--max-input-bytes", "16", "--timeout-ms", "200"],
    );

    let (status, refused) = host.invoke("m", "2", "hi");
    assert_eq!(
        (status, &refused["refusal"]),
        (404, &json!("model_unknown"))
    );
    // A member added through the pool's command serves the model from then on.
    let added = member("b", "MODEL_CREDENTIAL_B", "m@2", 8, 1000, resets);
    let (status, answer) = post(&host.pool.url(), "/commands/AddMember", &added);
    assert_eq!(
        (status, &answer["outcome"]),
        (200, &json!("added")),
        "{answer}"
    );
    let (status, answer) = post(&host.pool.url(), "/commands/AddMember", &added);
    assert_eq!(
        (status, &answer["error"]),
        (409, &json!("exists")),
        "{answer}"
    );
    let (_, models) = get(&host.gateway.url(), "/models");
    assert_eq!(
        models,
        json!({"models": [{"name": "m", "version": "1"}, {"name": "m", "version": "2"}]})
    );

    let (status, refused) = host.invoke("m", "1", "seventeen bytes!!");
    assert_eq!(
        (status, &refused["refusal"]),
        (413, &json!("input_too_large"))
    );

    let (status, refused) = host.invoke("m", "1", "hi");
    assert_eq!((status, &refused["refusal"]), (504, &json!("timeout")));
}

/// The program `model-provider-stub` speaks the endpoint of the Anthropic Messages API the gateway
/// calls: a call with a credential and the version headers gets a message with the usage, one
/// without a credential `401`; its log says a credential arrived but never holds it, the input or
/// the output.
#[test]
fn the_provider_stub_program_answers_a_messages_call_with_a_credential() {
    let dir = TempDir::new();
    let log = dir.path().join("provider.log");
    let provider = Program::start(
        PROVIDER,
        &["--listen".into(), "127.0.0.1:0".into()],
        &[],
        log.clone(),
    );
    let body = json!({
        "model": "m", "max_tokens": 64,
        "messages": [{"role": "user", "content": "hello"}],
    })
    .to_string();
    let versions = [
        ("anthropic-version", "2023-06-01"),
        ("anthropic-beta", "oauth-2025-04-20"),
    ];

    let answer = http_json::request(
        &provider.url(),
        "POST",
        "/v1/messages",
        &versions,
        body.as_bytes(),
        WAIT,
    )
    .expect("the stub answers");
    assert_eq!(answer.status, 401);

    let mut headers = versions.to_vec();
    headers.push(("Authorization", "Bearer credential-value-a"));
    let answer = http_json::request(
        &provider.url(),
        "POST",
        "/v1/messages",
        &headers,
        body.as_bytes(),
        WAIT,
    )
    .expect("the stub answers");
    assert_eq!(answer.status, 200);
    let message = parse(&answer.body);
    assert_eq!(message["type"], "message", "{message}");
    assert_eq!(message["role"], "assistant", "{message}");
    assert_eq!(
        message["content"],
        json!([{"type": "text", "text": "echo:hello"}])
    );
    assert_eq!(
        message["usage"],
        json!({"input_tokens": 5, "output_tokens": 10})
    );

    drop(provider);
    let log = std::fs::read_to_string(&log).expect("the provider log reads");
    assert!(
        log.contains("credential=present input_tokens=5 output_tokens=10"),
        "{log}"
    );
    assert!(log.contains("credential=absent"), "{log}");
    for secret in ["credential-value", "hello"] {
        assert!(!log.contains(secret), "the log holds {secret:?}: {log}");
    }
}
