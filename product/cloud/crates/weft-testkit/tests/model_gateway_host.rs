//! The programs of cloudspec's architecture `model-gateway-host`
//! (`story:model-gateway-host-programs`): `credential-pool` serves the domain `cloud.credentials`,
//! `model-gateway` serves `model_endpoint/1` over it, and `model-provider-stub` is the provider of
//! a run on the host. `story:local-model-runtime`: the gateway routes a model by name, a local
//! name to the local model runtime (`--local`, `--local-models`) with no credential and no pool
//! session, every other name to the provider through the pool; the pool ends a bound session
//! (`EndSession`) and expires an idle one (`ExpireSession`), as cloudspec 25a0a68 has it.
//!
//! Each test starts pool and gateway as child processes on `127.0.0.1:0`, and the provider stub
//! (`Stub`, the one implementation of `model-provider-stub`) and the local runtime stub
//! (`LocalStub`) on loopback in this test process, where their records of the calls they answered
//! can be read. The gateway reads each member's credential from its own environment by the
//! variable of the member's secret (`model_gateway::variable_of`, the name in upper snake case; the
//! secrets of these tests are upper snake case already). No request leaves loopback, no model is
//! called.

use std::fs::File;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use weft_testkit::http_json;
use weft_testkit::local_runtime_stub::LocalStub;
use weft_testkit::provider_stub::Stub;
use weft_testkit::TempDir;

pub(crate) const POOL: &str = env!("CARGO_BIN_EXE_credential-pool");
pub(crate) const GATEWAY: &str = env!("CARGO_BIN_EXE_model-gateway");
const PROVIDER: &str = env!("CARGO_BIN_EXE_model-provider-stub");
const WAIT: Duration = Duration::from_secs(10);

/// A started program, killed on drop.
pub(crate) struct Program {
    child: Child,
    address: SocketAddr,
}

impl Program {
    /// Starts `binary` with `args` and `envs`, its standard error into `log`, and reads its first
    /// line of standard output, `listening <address>`.
    pub(crate) fn start(
        binary: &str,
        args: &[String],
        envs: &[(&str, &str)],
        log: PathBuf,
    ) -> Self {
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

    pub(crate) fn url(&self) -> String {
        format!("http://{}", self.address)
    }
}

impl Drop for Program {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The pool, the gateway, the stub provider and the stub local runtime of one test.
struct Host {
    _dir: TempDir,
    pool: Program,
    gateway: Program,
    gateway_log: PathBuf,
    provider: Arc<Stub>,
    local: Arc<LocalStub>,
}

/// The credentials the gateway's environment holds, as `credentials.env` would give them.
const CREDENTIALS: &[(&str, &str)] = &[
    ("MODEL_CREDENTIAL_A", "credential-value-a"),
    ("MODEL_CREDENTIAL_B", "credential-value-b"),
    ("MODEL_CREDENTIAL_C", "credential-value-c"),
];

impl Host {
    /// Starts the pool with `members` loaded from its members file, a stub provider that waits
    /// `provider_delay` before it answers, a stub local runtime, and the gateway with `--local`
    /// naming the local runtime and `gateway_args` added to its own.
    fn start(members: &[Value], provider_delay: Duration, gateway_args: &[&str]) -> Self {
        let dir = TempDir::new();
        let stub = Arc::new(Stub::new(provider_delay));
        let served = Arc::clone(&stub);
        let provider = http_json::serve("127.0.0.1:0", move |request| served.route(request))
            .expect("the stub provider listens");
        let local_stub = Arc::new(LocalStub::new());
        let served = Arc::clone(&local_stub);
        let local = http_json::serve("127.0.0.1:0", move |request| served.route(request))
            .expect("the stub local runtime listens");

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
            "--local",
            &format!("http://{local}"),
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
            local: local_stub,
        }
    }

    /// Opens, binds and counts a session for `model` at the pool itself, as a caller other than
    /// this gateway would: the session stays bound and live. The pool's answer to `BindSession`.
    fn bind_at_the_pool(&self, session_id: &str, model: &str) -> Value {
        let pool = self.pool.url();
        let session = json!({"session_id": session_id, "model": model});
        let (status, opened) = post(&pool, "/commands/OpenSession", &session);
        assert_eq!(status, 200, "OpenSession: {opened}");
        let bind = json!({"session_id": session_id, "model": model, "used_at": now()});
        let (status, bound) = post(&pool, "/commands/BindSession", &bind);
        assert_eq!(status, 200, "BindSession: {bound}");
        assert_eq!(bound["outcome"], "bound", "{bound}");
        let member_id = bound["row"]["member_id"].clone();
        let (status, counted) = post(
            &pool,
            "/commands/CountSession",
            &json!({ "member_id": member_id }),
        );
        assert_eq!(status, 200, "CountSession: {counted}");
        bound
    }

    fn sessions(&self) -> Vec<Value> {
        let (status, sessions) = get(&self.pool.url(), "/views/Sessions");
        assert_eq!(status, 200, "Sessions: {sessions}");
        sessions.as_array().expect("Sessions is a list").clone()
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

pub(crate) fn post(base: &str, path: &str, body: &Value) -> (u16, Value) {
    let answer = http_json::request(base, "POST", path, &[], body.to_string().as_bytes(), WAIT)
        .unwrap_or_else(|error| panic!("POST {base}{path}: {error}"));
    (answer.status, parse(&answer.body))
}

pub(crate) fn get(base: &str, path: &str) -> (u16, Value) {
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
/// After the provider's answer the gateway ends the session (`EndSession`): it is `Ended` with
/// the tokens and the one invocation it spent, and the member's `live` is back down.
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
        json!({"models": [
            {"name": "m", "version": "1", "upstream": "hosted"},
            {"name": "other", "version": "1", "upstream": "hosted"},
        ]})
    );

    // Both members of m@1 have no live session; b has more quota left than a.
    let (status, first) = host.invoke("m", "1", "hello there");
    assert_eq!(status, 200, "invoke: {first}");
    assert_eq!(first["output"], "echo:hello there");
    assert_eq!(first["input_tokens"], 11);
    assert_eq!(first["output_tokens"], 16);
    let session_id = first["session_id"].as_str().expect("a session id");
    let session = host.session(session_id);
    assert_eq!(session["state"], "Ended", "{session}");
    assert_eq!(session["member_id"], "b", "{session}");
    assert_eq!(session["model"], "m@1", "{session}");
    assert_eq!(session["tokens_spent"], 27, "{session}");
    assert_eq!(session["invocations_spent"], 1, "{session}");
    assert!(session["used_at"].is_i64(), "{session}");
    assert_eq!(host.credentials_seen(), vec!["credential-value-b"]);
    let b = host.member("b");
    assert_eq!(b["live"], 0, "{b}");
    assert_eq!(b["remaining"], 500 - 27, "{b}");

    // A session bound at the pool and not ended keeps b at one live session, a has none: a comes
    // first though b has more quota left.
    let held = host.bind_at_the_pool("other-caller", "m@1");
    assert_eq!(held["row"]["member_id"], "b", "{held}");
    assert_eq!(host.member("b")["live"], 1);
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
/// reset of a member of that model. a is held at its cap by a session bound at the pool and not
/// ended, since the gateway ends its own sessions.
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

    let held = host.bind_at_the_pool("other-caller", "m@1");
    assert_eq!(held["row"]["member_id"], "a", "{held}");
    assert_eq!(host.member("a")["live"], 1);
    let (status, first) = host.invoke("m", "1", "hello there");
    assert_eq!(status, 200, "invoke: {first}");
    assert_eq!(first["member_id"], "b");
    assert_eq!(host.member("a")["live"], 1);
    assert_eq!(host.member("b")["live"], 0);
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
        1,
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
        json!({"models": [
            {"name": "m", "version": "1", "upstream": "hosted"},
            {"name": "m", "version": "2", "upstream": "hosted"},
        ]})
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

/// `story:local-model-runtime`, Acceptance 1: a model name the gateway was started with as local
/// (`--local-models local-chat@1=chat-small-1`, cloudspec's route `local-chat` to upstream
/// `local` as `chat-small-1`) goes to the local runtime on loopback under its upstream name, with
/// no credential and no pool session; a remote name goes to the provider through the pool. Both
/// are listed by `list_models`.
#[test]
fn a_local_name_goes_to_the_local_runtime_without_a_credential_and_a_remote_name_through_the_pool()
{
    let resets = now() + 3600;
    // Member t serves tiny@2 too: the local route wins, in the list as in the invocation.
    let host = Host::start(
        &[
            member("b", "MODEL_CREDENTIAL_B", "m@1", 4, 500, resets),
            member("t", "MODEL_CREDENTIAL_C", "tiny@2", 4, 500, resets),
        ],
        Duration::ZERO,
        &["--local-models", "local-chat@1=chat-small-1,tiny@2"],
    );

    // Each model names its upstream (story console-model-gateway-page): `local` for a local
    // route, `hosted` for a model only the pool's members serve.
    let (status, models) = get(&host.gateway.url(), "/models");
    assert_eq!(status, 200, "list_models: {models}");
    assert_eq!(
        models,
        json!({"models": [
            {"name": "local-chat", "version": "1", "upstream": "local"},
            {"name": "m", "version": "1", "upstream": "hosted"},
            {"name": "tiny", "version": "2", "upstream": "local"},
        ]})
    );

    let (status, local) = host.invoke("local-chat", "1", "hello local");
    assert_eq!(status, 200, "invoke: {local}");
    assert_eq!(local["output"], "local:hello local", "{local}");
    assert_eq!(local["input_tokens"], 11, "{local}");
    assert_eq!(local["output_tokens"], 17, "{local}");
    assert_eq!(local["session_id"], Value::Null, "{local}");
    assert_eq!(local["member_id"], Value::Null, "{local}");
    let calls = host.local.calls();
    assert_eq!(calls.len(), 1, "{calls:?}");
    assert_eq!(calls[0].model, "chat-small-1", "the upstream name");
    assert_eq!(
        calls[0].authorization, None,
        "no credential to the local runtime"
    );
    assert_eq!(host.sessions(), Vec::<Value>::new(), "no pool session");
    assert_eq!(host.credentials_seen(), Vec::<String>::new());
    assert_eq!(host.member("b")["live"], 0);
    assert_eq!(host.member("b")["remaining"], 500);

    // A local name without an upstream name goes under its own name.
    let (status, tiny) = host.invoke("tiny", "2", "hi");
    assert_eq!(status, 200, "invoke: {tiny}");
    assert_eq!(host.local.calls()[1].model, "tiny");

    let (status, remote) = host.invoke("m", "1", "hello there");
    assert_eq!(status, 200, "invoke: {remote}");
    assert_eq!(remote["output"], "echo:hello there", "{remote}");
    assert_eq!(remote["member_id"], "b", "{remote}");
    let session = host.session(remote["session_id"].as_str().expect("a session id"));
    assert_eq!(session["state"], "Ended", "{session}");
    assert_eq!(host.credentials_seen(), vec!["credential-value-b"]);
    assert_eq!(host.local.calls().len(), 2, "the remote name is not local");
    assert_eq!(host.sessions().len(), 1);

    // The local route's log line names the route, never the input or the output.
    let log = std::fs::read_to_string(&host.gateway_log).expect("the gateway log reads");
    assert!(
        log.contains("route=local model=local-chat@1 input_tokens=11 output_tokens=17"),
        "{log}"
    );
    for secret in ["hello", "local:", "echo:", "credential-value"] {
        assert!(!log.contains(secret), "the log holds {secret:?}: {log}");
    }
}

/// The gateway ends each session it bound, so `cap` bounds a member's live sessions, not its
/// invocations: a member with a cap of one serves three invocations one after the other, each
/// session `Ended`, its `live` back to 0 and its `remaining` lowered by each session's tokens.
#[test]
fn a_member_with_a_cap_of_one_serves_invocations_one_after_the_other() {
    let resets = now() + 3600;
    let host = Host::start(
        &[member("a", "MODEL_CREDENTIAL_A", "m@1", 1, 1000, resets)],
        Duration::ZERO,
        &[],
    );
    for round in 1..=3 {
        let (status, answer) = host.invoke("m", "1", "hello there");
        assert_eq!(status, 200, "round {round}: {answer}");
        assert_eq!(answer["member_id"], "a", "round {round}");
        let a = host.member("a");
        assert_eq!(a["live"], 0, "round {round}: {a}");
        assert_eq!(a["remaining"], 1000 - 27 * round, "round {round}: {a}");
    }
    let sessions = host.sessions();
    assert_eq!(sessions.len(), 3, "{sessions:?}");
    for session in &sessions {
        assert_eq!(session["state"], "Ended", "{session}");
        assert_eq!(session["tokens_spent"], 27, "{session}");
        assert_eq!(session["invocations_spent"], 1, "{session}");
    }
}

/// The pool's `EndSession` and `ExpireSession` (cloudspec 25a0a68, unit session-end): ending a
/// bound session in the name of its member moves it to `Ended`, lowers the member's `live` by one
/// and its `remaining` by the tokens spent, and records what it spent; a session that is not
/// bound, or bound to another member, is refused `not_bound`. Expiring a session bound within the
/// pool's idle limit of 30 minutes is refused `not_idle`; one bound longer ago expires to `Ended`
/// and lowers `live` only. `BindSession` takes an optional `used_at` (cloudspec 74a1185); a
/// session bound without one is not idle.
#[test]
fn the_pool_ends_a_bound_session_and_refuses_not_bound_and_not_idle() {
    let now = now();
    let host = Host::start(
        &[
            member("a", "MODEL_CREDENTIAL_A", "m@1", 4, 900, now + 3600),
            member("b", "MODEL_CREDENTIAL_B", "m@1", 4, 500, now + 3600),
        ],
        Duration::ZERO,
        &[],
    );
    let pool = host.pool.url();
    let command = |name: &str, input: Value| post(&pool, &format!("/commands/{name}"), &input);
    let end = |session: &str, member: &str, tokens: i64, invocations: i64| {
        json!({
            "session_id": session, "member_id": member,
            "tokens_spent": tokens, "invocations_spent": invocations,
        })
    };
    let refused = |answer: (u16, Value), code: &str| {
        assert_eq!(
            (answer.0, &answer.1["error"]),
            (409, &json!(code)),
            "{}",
            answer.1
        );
    };

    // A pending session is not bound.
    let (status, _) = command("OpenSession", json!({"session_id": "s1", "model": "m@1"}));
    assert_eq!(status, 200);
    refused(command("EndSession", end("s1", "a", 10, 1)), "not_bound");
    refused(
        command(
            "ExpireSession",
            json!({"session_id": "s1", "member_id": "a"}),
        ),
        "not_bound",
    );
    // An unknown session is not bound either.
    refused(command("EndSession", end("nope", "a", 10, 1)), "not_bound");
    // A used_at that is not a count of seconds does not read.
    let (status, answer) = command(
        "BindSession",
        json!({"session_id": "s1", "model": "m@1", "used_at": "now"}),
    );
    assert_eq!(
        (status, &answer["error"]),
        (400, &json!("bad_input")),
        "{answer}"
    );

    // s1 is bound to a (most remaining) and counted; used just now.
    let (status, bound) = command(
        "BindSession",
        json!({"session_id": "s1", "model": "m@1", "used_at": now}),
    );
    assert_eq!(
        (status, &bound["outcome"]),
        (200, &json!("bound")),
        "{bound}"
    );
    assert_eq!(bound["row"]["member_id"], "a", "{bound}");
    assert_eq!(bound["row"]["used_at"], now, "{bound}");
    command("CountSession", json!({"member_id": "a"}));
    assert_eq!(host.member("a")["live"], 1);

    // Bound to a, not to b.
    refused(command("EndSession", end("s1", "b", 10, 1)), "not_bound");
    refused(
        command(
            "ExpireSession",
            json!({"session_id": "s1", "member_id": "b"}),
        ),
        "not_bound",
    );
    // Used within 30 minutes.
    refused(
        command(
            "ExpireSession",
            json!({"session_id": "s1", "member_id": "a"}),
        ),
        "not_idle",
    );
    assert_eq!(host.member("a")["live"], 1);
    assert_eq!(host.member("b")["live"], 0);

    // s2 is bound to b (fewest live) and was used 31 minutes ago: it expires, lowering b's live
    // and leaving its remaining.
    command("OpenSession", json!({"session_id": "s2", "model": "m@1"}));
    let (_, bound) = command(
        "BindSession",
        json!({"session_id": "s2", "model": "m@1", "used_at": now - 31 * 60}),
    );
    assert_eq!(bound["row"]["member_id"], "b", "{bound}");
    command("CountSession", json!({"member_id": "b"}));
    let (status, expired) = command(
        "ExpireSession",
        json!({"session_id": "s2", "member_id": "b"}),
    );
    assert_eq!(
        (status, &expired["outcome"]),
        (200, &json!("expired")),
        "{expired}"
    );
    let b = host.member("b");
    assert_eq!(
        (b["live"].clone(), b["remaining"].clone()),
        (json!(0), json!(500)),
        "{b}"
    );
    let s2 = host.session("s2");
    assert_eq!(s2["state"], "Ended", "{s2}");
    assert_eq!(s2["tokens_spent"], Value::Null, "{s2}");

    // s1 ends in a's name: live down by one, remaining down by the tokens spent.
    let (status, ended) = command("EndSession", end("s1", "a", 300, 4));
    assert_eq!(
        (status, &ended["outcome"]),
        (200, &json!("ended")),
        "{ended}"
    );
    let a = host.member("a");
    assert_eq!(
        (a["live"].clone(), a["remaining"].clone()),
        (json!(0), json!(600)),
        "{a}"
    );
    let s1 = host.session("s1");
    assert_eq!(s1["state"], "Ended", "{s1}");
    assert_eq!(s1["tokens_spent"], 300, "{s1}");
    assert_eq!(s1["invocations_spent"], 4, "{s1}");
    assert_eq!(s1["used_at"], now, "{s1}");
    // An ended session is not bound any more, and is not bound again.
    refused(command("EndSession", end("s1", "a", 300, 4)), "not_bound");
    refused(
        command(
            "BindSession",
            json!({"session_id": "s1", "model": "m@1", "used_at": now}),
        ),
        "not_pending",
    );
    assert_eq!(host.member("a")["live"], 0);

    // cloudspec 74a1185: `used_at` is Optional. A session bound without it (as the level step of
    // credential-pool binds) has no `used_at`, and ExpireSession does not take it as idle.
    for (session, used_at) in [("s3", None), ("s4", Some(Value::Null))] {
        command(
            "OpenSession",
            json!({"session_id": session, "model": "m@1"}),
        );
        let mut bind = json!({"session_id": session, "model": "m@1"});
        if let Some(used_at) = used_at {
            bind["used_at"] = used_at;
        }
        let (status, bound) = command("BindSession", bind);
        assert_eq!(
            (status, &bound["outcome"]),
            (200, &json!("bound")),
            "{bound}"
        );
        assert_eq!(bound["row"]["used_at"], Value::Null, "{bound}");
        let member = bound["row"]["member_id"].clone();
        refused(
            command(
                "ExpireSession",
                json!({"session_id": session, "member_id": member}),
            ),
            "not_idle",
        );
    }
}

/// cloudspec 74a1185 (`story:level-steps`) gives component `credential-pool` a level step,
/// `weft.credentials.PendingSessions` -> `weft.credentials.BindSession` as `weft.actors.Instance`
/// every `PT1S`. The pool runs no level step: it refuses this one by name, as the ESS generators
/// of 0.99.18 refuse a step (`step_loop_deferred`, with its form, component, command and actor),
/// on its standard error before it listens; a `Pending` session stays `Pending` until a caller
/// sends `BindSession`.
#[test]
fn the_pool_refuses_the_level_step_of_credential_pool_by_name() {
    let dir = TempDir::new();
    let log = dir.path().join("pool.log");
    let pool = Program::start(
        POOL,
        &["--listen".into(), "127.0.0.1:0".into()],
        &[],
        log.clone(),
    );
    let text = std::fs::read_to_string(&log).expect("the pool's log reads");
    let refusal = "credential-pool: refused step_loop_deferred: form level, component \
                   credential-pool, view weft.credentials.PendingSessions, command \
                   weft.credentials.BindSession, actor weft.actors.Instance, every PT1S";
    assert!(
        text.lines().any(|line| line == refusal),
        "no refusal line in {text:?}"
    );
    let base = pool.url();
    post(
        &base,
        "/commands/OpenSession",
        &json!({"session_id": "s1", "model": "m@1"}),
    );
    let (_, sessions) = get(&base, "/views/Sessions");
    assert_eq!(sessions[0]["state"], "Pending", "{sessions}");
}

/// A request with neither `Content-Length` nor `Transfer-Encoding` has no body (RFC 9112 § 6.3):
/// a `GET` as curl or a browser sends it, with the connection left open for the answer, is
/// answered by `credential-pool` well within a short wait, not when the client gives up.
#[test]
fn a_get_without_content_length_is_answered_at_once() {
    let dir = TempDir::new();
    let pool = Program::start(
        POOL,
        &["--listen".into(), "127.0.0.1:0".into()],
        &[],
        dir.path().join("pool.log"),
    );
    let mut stream = TcpStream::connect(pool.address).expect("the pool accepts");
    stream
        .set_read_timeout(Some(Duration::from_secs(2)))
        .expect("a read timeout");
    stream
        .write_all(b"GET /views/Members HTTP/1.1\r\nHost: pool\r\nAccept: */*\r\n\r\n")
        .expect("the request writes");
    let mut answer = Vec::new();
    let read = stream.read_to_end(&mut answer);
    let answer = String::from_utf8_lossy(&answer);
    assert!(read.is_ok(), "no answer within 2 s: {read:?}, {answer:?}");
    assert!(answer.starts_with("HTTP/1.1 200 "), "{answer}");
    assert!(answer.ends_with("[]"), "{answer}");
}

/// The other side of the same rule: an answer without `Content-Length` ends where its connection
/// closes (RFC 9112 § 6.3), so the client of `http_json` reads it whole, as the gateway does when
/// an upstream answers that way.
#[test]
fn an_answer_without_content_length_is_read_to_the_close() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a listener");
    let address = listener.local_addr().expect("its address");
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("a connection");
        let mut head = Vec::new();
        let mut byte = [0_u8; 1];
        while !head.ends_with(b"\r\n\r\n") {
            stream.read_exact(&mut byte).expect("the request reads");
            head.push(byte[0]);
        }
        stream
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nConnection: close\r\n\r\n{\"whole\": true}")
            .expect("the answer writes");
    });
    let answer = http_json::request(&format!("http://{address}"), "GET", "/", &[], &[], WAIT)
        .expect("the answer reads");
    server.join().expect("the server ends");
    assert_eq!(answer.status, 200);
    assert_eq!(parse(&answer.body), json!({"whole": true}));
}

/// An answer in `Transfer-Encoding: chunked` (RFC 9112 § 7.1), as Ollama and other local runtimes
/// may send one, is read as the bytes of its chunks: sizes in hex of either case, a chunk
/// extension skipped, the last chunk of size 0 and a trailer ending it. The client stops at that
/// end, so a server that keeps the connection open after it is answered at once, not when the
/// read times out. A chunk size that is no hex number is an error.
#[test]
fn a_chunked_answer_is_read_as_its_chunks_and_ends_at_the_last_chunk() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a listener");
    let address = listener.local_addr().expect("its address");
    let (done, finished) = std::sync::mpsc::channel::<()>();
    let server = std::thread::spawn(move || {
        for answer in [
            &b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nTransfer-Encoding: chunked\r\n\r\n7;name=value\r\n{\"model\r\nB\r\n\": \"qwen\", \r\n0d\r\n\"done\": true}\r\n0\r\nX-Trailer: kept out\r\n\r\n"[..],
            &b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nzz\r\n{}\r\n0\r\n\r\n"[..],
        ] {
            let (mut stream, _) = listener.accept().expect("a connection");
            let mut head = Vec::new();
            let mut byte = [0_u8; 1];
            while !head.ends_with(b"\r\n\r\n") {
                stream.read_exact(&mut byte).expect("the request reads");
                head.push(byte[0]);
            }
            stream.write_all(answer).expect("the answer writes");
            stream.flush().expect("the answer flushes");
            // The connection stays open until the client has its answer.
            let _ = finished.recv_timeout(Duration::from_secs(5));
        }
    });
    let base = format!("http://{address}");
    let short = Duration::from_secs(2);
    let answer = http_json::request(&base, "POST", "/v1/chat/completions", &[], b"{}", short);
    done.send(()).expect("the server waits");
    let answer = answer.expect("the chunked answer reads before the connection closes");
    assert_eq!(answer.status, 200);
    assert_eq!(
        String::from_utf8_lossy(&answer.body),
        "{\"model\": \"qwen\", \"done\": true}"
    );
    assert_eq!(parse(&answer.body), json!({"model": "qwen", "done": true}));

    let bad = http_json::request(&base, "GET", "/", &[], &[], short);
    done.send(()).expect("the server waits");
    let error = bad.expect_err("a chunk size that is no hex number");
    assert_eq!(error.kind(), std::io::ErrorKind::InvalidData, "{error}");
    server.join().expect("the server ends");
}
