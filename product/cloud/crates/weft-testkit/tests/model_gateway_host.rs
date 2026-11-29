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
use weft_testkit::model_gateway;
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
        Self::start_with(members, Stub::new(provider_delay), gateway_args)
    }

    /// [`Host::start`] with the stub provider `stub`.
    fn start_with(members: &[Value], stub: Stub, gateway_args: &[&str]) -> Self {
        let dir = TempDir::new();
        let stub = Arc::new(stub);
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

    fn probe(&self, model: &str, version: &str) -> (u16, Value) {
        post(
            &self.gateway.url(),
            "/probe",
            &json!({"model": model, "version": version}),
        )
    }

    fn stats(&self) -> Value {
        let (status, stats) = get(&self.gateway.url(), "/stats");
        assert_eq!(status, 200, "stats: {stats}");
        stats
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

/// `story:cloudspec-pin-a910c53`, Acceptance 3 (cloudspec a910c53,
/// `story:credential-member-state`): the stub provider answers `401` for member a's credential.
/// The gateway records it at the pool as `RecordCredentialRejected` with reason `unauthorized`:
/// a is `Rejected` with `rejected_reason` and `rejected_at`, its session `Ended` with
/// `ended_reason: credential_rejected` and nothing spent, its `live` 0. The invocation goes on
/// with a new session, bound to b, and answers b's output; the next invocation is bound to b too,
/// and `Capacity` counts b only.
#[test]
fn a_member_the_provider_refuses_is_rejected_and_the_call_goes_to_the_other_member() {
    let resets = now() + 3600;
    let before = now();
    let host = Host::start_with(
        &[
            // a has the most remaining quota, so the order rule picks it first.
            member("a", "MODEL_CREDENTIAL_A", "m@1", 4, 900, resets),
            member("b", "MODEL_CREDENTIAL_B", "m@1", 4, 500, resets),
        ],
        Stub::rejecting(&["credential-value-a"]),
        &[],
    );

    let (status, first) = host.invoke("m", "1", "hello there");
    assert_eq!(status, 200, "invoke: {first}");
    assert_eq!(first["output"], "echo:hello there", "{first}");
    assert_eq!(first["member_id"], "b", "{first}");
    assert_eq!(
        host.credentials_seen(),
        vec!["credential-value-a", "credential-value-b"]
    );
    let a = host.member("a");
    assert_eq!(a["state"], "Rejected", "{a}");
    assert_eq!(a["rejected_reason"], "unauthorized", "{a}");
    assert!(
        a["rejected_at"].as_i64().is_some_and(|at| at >= before),
        "{a}"
    );
    assert_eq!(a["live"], 0, "{a}");
    assert_eq!(a["remaining"], 900, "{a}");
    let sessions = host.sessions();
    let rejected: Vec<&Value> = sessions
        .iter()
        .filter(|row| row["member_id"] == "a")
        .collect();
    assert_eq!(rejected.len(), 1, "{sessions:?}");
    assert_eq!(rejected[0]["state"], "Ended", "{}", rejected[0]);
    assert_eq!(
        rejected[0]["ended_reason"], "credential_rejected",
        "{}",
        rejected[0]
    );
    assert_eq!(rejected[0]["tokens_spent"], 0, "{}", rejected[0]);
    assert_eq!(rejected[0]["invocations_spent"], 0, "{}", rejected[0]);
    let served = host.session(first["session_id"].as_str().expect("a session id"));
    assert_eq!(
        (&served["member_id"], &served["ended_reason"]),
        (&json!("b"), &json!("ended")),
        "{served}"
    );

    let (status, second) = host.invoke("m", "1", "hello again");
    assert_eq!(status, 200, "invoke: {second}");
    assert_eq!(second["member_id"], "b", "{second}");
    assert_eq!(host.credentials_seen().len(), 3, "a is not called again");

    let (status, capacity) = get(&host.pool.url(), "/views/Capacity");
    assert_eq!(status, 200, "Capacity: {capacity}");
    assert_eq!(capacity.as_array().map(Vec::len), Some(1), "{capacity}");
    assert_eq!(capacity[0]["model"], "m@1", "{capacity}");
    assert_eq!(capacity[0]["members_active"], 1, "{capacity}");
    assert_eq!(capacity[0]["cap"], 4, "{capacity}");

    // The gateway's log names the rejection and the member, never the credential.
    let log = std::fs::read_to_string(&host.gateway_log).expect("the gateway log reads");
    assert!(
        log.lines()
            .any(|line| line.starts_with("credential_rejected ")
                && line.contains("member=a")
                && line.contains("reason=unauthorized")),
        "{log}"
    );
    assert!(!log.contains("credential-value"), "{log}");
}

/// When every member of the model is refused by the provider, the invocation ends held: each
/// member is `Rejected`, and the pool holds the last session with no reset to wait for
/// (`held-no-active-member`), which the gateway answers `limit_exceeded` with no `held_until`.
#[test]
fn a_model_whose_every_member_is_refused_answers_limit_exceeded() {
    let resets = now() + 3600;
    let host = Host::start_with(
        &[
            member("a", "MODEL_CREDENTIAL_A", "m@1", 4, 900, resets),
            member("b", "MODEL_CREDENTIAL_B", "m@1", 4, 500, resets),
        ],
        Stub::rejecting(&["credential-value-a", "credential-value-b"]),
        &[],
    );
    let (status, refused) = host.invoke("m", "1", "hello there");
    assert_eq!(status, 429, "{refused}");
    assert_eq!(refused["refusal"], "limit_exceeded", "{refused}");
    assert_eq!(refused["held_until"], Value::Null, "{refused}");
    for id in ["a", "b"] {
        assert_eq!(host.member(id)["state"], "Rejected", "{id}");
    }
    let held = host.session(refused["session_id"].as_str().expect("a session id"));
    assert_eq!(
        (&held["state"], &held["held_until"]),
        (&json!("Held"), &Value::Null),
        "{held}"
    );
}

/// `story:gateway-probe-and-counters`, Acceptance 1: `POST /probe` sends the gateway's one fixed
/// short input ([`model_gateway::PROBE_INPUT`]) through the route of the model and answers the route,
/// the status, the time to first byte, the member bound (hosted) and the duration. A local model is
/// probed at the local runtime with no member; a hosted one through the pool, bound to its member.
/// A model nothing serves answers `404` with the route absent; a body without a version `400`.
#[test]
fn a_probe_answers_the_route_the_status_and_the_member_of_a_local_and_a_hosted_model() {
    let resets = now() + 3600;
    let host = Host::start(
        &[member("b", "MODEL_CREDENTIAL_B", "m@1", 4, 500, resets)],
        Duration::ZERO,
        &["--local-models", "local-chat@1=chat-small-1"],
    );
    let input_tokens = model_gateway::PROBE_INPUT.len();

    let (status, local) = host.probe("local-chat", "1");
    assert_eq!(status, 200, "probe: {local}");
    assert_eq!(local["route"], "local", "{local}");
    assert_eq!(local["status"], 200, "{local}");
    assert_eq!(local["model"], "local-chat@1", "{local}");
    assert_eq!(
        local["input_tokens"], input_tokens,
        "the fixed input: {local}"
    );
    assert!(local.get("member").is_none(), "no member locally: {local}");
    assert!(local["ttfb_ms"].is_u64(), "{local}");
    assert!(local["duration_ms"].is_u64(), "{local}");
    assert_eq!(host.local.calls().len(), 1);
    assert_eq!(host.local.calls()[0].model, "chat-small-1");

    let (status, hosted) = host.probe("m", "1");
    assert_eq!(status, 200, "probe: {hosted}");
    assert_eq!(hosted["route"], "hosted", "{hosted}");
    assert_eq!(hosted["status"], 200, "{hosted}");
    assert_eq!(hosted["member"], "b", "{hosted}");
    assert_eq!(hosted["attempts"], 1, "{hosted}");
    assert_eq!(
        hosted["input_tokens"], input_tokens,
        "the fixed input: {hosted}"
    );
    assert!(hosted["ttfb_ms"].is_u64(), "{hosted}");
    assert!(hosted["duration_ms"].is_u64(), "{hosted}");
    assert_eq!(host.credentials_seen(), vec!["credential-value-b"]);
    let b = host.member("b");
    assert_eq!(b["live"], 0, "the probe's session ended: {b}");

    let (status, unknown) = host.probe("nothing", "9");
    assert_eq!(status, 404, "probe: {unknown}");
    assert_eq!(unknown["status"], 404, "{unknown}");
    assert_eq!(unknown["refusal"], "model_unknown", "{unknown}");
    assert!(unknown.get("route").is_none(), "no route: {unknown}");
    assert!(unknown.get("member").is_none(), "no member: {unknown}");

    let (status, bad) = post(&host.gateway.url(), "/probe", &json!({"model": "m"}));
    assert_eq!(status, 400, "probe: {bad}");
    assert_eq!(bad["error"], "bad_request", "{bad}");

    // The probe's input and output are not logged.
    let log = std::fs::read_to_string(&host.gateway_log).expect("the gateway log reads");
    assert!(!log.contains(model_gateway::PROBE_INPUT), "{log}");
}

/// The per-minute counts of the gateway's `GET /stats` for the route and the status class
/// (`success`, `client_error`, `throttled`, `server_error`) of the current minute; the two minutes summed when the invokes
/// crossed a minute's end between `before` and `after` (seconds since the epoch).
fn counts_now(stats: &Value, route: &str, before: i64, after: i64) -> Value {
    let minutes = stats["per_minute"]
        .as_array()
        .expect("per_minute is a list");
    let newest = minutes.last().expect("a minute");
    assert_eq!(newest["minute"], after - after % 60, "{stats}");
    let span = usize::from(before / 60 != after / 60) + 1;
    let mut counts = json!({"success": 0, "client_error": 0, "throttled": 0, "server_error": 0});
    for minute in &minutes[minutes.len() - span..] {
        for class in ["success", "client_error", "throttled", "server_error"] {
            let sum =
                counts[class].as_u64().unwrap_or(0) + minute[route][class].as_u64().unwrap_or(0);
            counts[class] = json!(sum);
        }
    }
    counts
}

/// `story:gateway-probe-and-counters`, Acceptance 2: after three invokes of hosted models, two
/// answered `200` and one `429` because the stub provider answered `429` for its member's
/// credential ([`Stub::limiting`]), `GET /stats` counts 2 in `success` and 1 in `throttled` for the hosted
/// route in the current minute and lists the three recent requests, newest first, with the time,
/// route, member, model, status, attempts and duration. `GET /stats` and `GET /models` are not
/// counted; nothing is in flight or queued after the answers.
#[test]
fn stats_count_the_requests_per_route_and_status_class_and_list_the_recent_ones() {
    let resets = now() + 3600;
    let host = Host::start_with(
        &[
            member("a", "MODEL_CREDENTIAL_A", "m@1", 4, 900, resets),
            member("c", "MODEL_CREDENTIAL_C", "busy@1", 4, 900, resets),
        ],
        Stub::limiting(&["credential-value-c"]),
        &[],
    );
    let empty = host.stats();
    assert_eq!(empty["recent"], json!([]), "{empty}");
    assert_eq!(empty["time_to_first_byte_p50"], Value::Null, "{empty}");
    let (status, _) = get(&host.gateway.url(), "/models");
    assert_eq!(status, 200);

    let before = now();
    let (first, _) = host.invoke("m", "1", "hello there");
    let (second, _) = host.invoke("m", "1", "hello again");
    let (third, limited) = host.invoke("busy", "1", "hello busy");
    let after = now();
    assert_eq!((first, second, third), (200, 200, 429), "{limited}");
    assert_eq!(limited["refusal"], "limit_exceeded", "{limited}");
    let c = host.member("c");
    assert_eq!(c["live"], 0, "the limited session ended: {c}");

    let stats = host.stats();
    assert_eq!(stats["window_minutes"], 15, "{stats}");
    assert_eq!(
        stats["per_minute"].as_array().map(Vec::len),
        Some(15),
        "{stats}"
    );
    assert_eq!(
        counts_now(&stats, "hosted", before, after),
        json!({"success": 2, "client_error": 0, "throttled": 1, "server_error": 0}),
        "{stats}"
    );
    assert_eq!(
        counts_now(&stats, "local", before, after),
        json!({"success": 0, "client_error": 0, "throttled": 0, "server_error": 0}),
        "{stats}"
    );
    assert_eq!(
        stats["by_route"]["hosted"],
        json!({"success": 2, "client_error": 0, "throttled": 1, "server_error": 0}),
        "{stats}"
    );
    assert_eq!(
        (&stats["in_flight"], &stats["queued"]),
        (&json!(0), &json!(0)),
        "{stats}"
    );
    let (p50, p95) = (
        stats["time_to_first_byte_p50"].as_u64(),
        stats["time_to_first_byte_p95"].as_u64(),
    );
    assert!(p50.is_some() && p50 <= p95, "{stats}");

    let recent = stats["recent"].as_array().expect("recent is a list");
    assert_eq!(recent.len(), 3, "{stats}");
    let row = |r: &Value| {
        (
            r["route"].clone(),
            r["member"].clone(),
            r["model"].clone(),
            r["status"].clone(),
            r["attempts"].clone(),
        )
    };
    assert_eq!(
        row(&recent[0]),
        (
            json!("hosted"),
            json!("c"),
            json!("busy@1"),
            json!(429),
            json!(1)
        )
    );
    assert_eq!(
        row(&recent[1]),
        (
            json!("hosted"),
            json!("a"),
            json!("m@1"),
            json!(200),
            json!(1)
        )
    );
    assert_eq!(
        row(&recent[2]),
        (
            json!("hosted"),
            json!("a"),
            json!("m@1"),
            json!(200),
            json!(1)
        )
    );
    for r in recent {
        let at = r["at"].as_i64().expect("at is seconds");
        assert!((before..=after).contains(&at), "{r}");
        assert!(r["duration_ms"].is_u64(), "{r}");
    }
}

/// A request is in flight from its arrival at the gateway to its answer: `GET /stats` counts one
/// while the stub provider holds an invoke, and none after it answered. The gateway has no queue:
/// `queued` is 0 throughout.
#[test]
fn stats_count_a_request_in_flight_until_it_is_answered() {
    let resets = now() + 3600;
    let host = Host::start(
        &[member("a", "MODEL_CREDENTIAL_A", "m@1", 4, 900, resets)],
        Duration::from_millis(500),
        &[],
    );
    let url = host.gateway.url();
    let call = std::thread::spawn(move || {
        post(
            &url,
            "/invoke",
            &json!({"model": "m", "version": "1", "input": "hi"}),
        )
        .0
    });
    let mut seen = Value::Null;
    for _ in 0..40 {
        seen = host.stats();
        if seen["in_flight"] == 1 {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(
        (&seen["in_flight"], &seen["queued"]),
        (&json!(1), &json!(0)),
        "{seen}"
    );
    assert_eq!(call.join().expect("the invoke ends"), 200);
    let stats = host.stats();
    assert_eq!(
        (&stats["in_flight"], &stats["queued"]),
        (&json!(0), &json!(0)),
        "{stats}"
    );
    let ttfb = stats["time_to_first_byte_p50"].as_u64().expect("a sample");
    assert!(
        ttfb >= 500,
        "the provider's delay is in the time to first byte: {stats}"
    );
}

/// The KPI ids of a contract copy in `tests/fixtures/cloudspec-format/` (`format.lock` holds it at
/// the pin), each without its contract's prefix: `model_endpoint.requests` is `requests`.
pub(crate) fn kpi_names(file: &str, contract: &str) -> Vec<String> {
    let path = weft_testkit::repo_root()
        .join("tests/fixtures/cloudspec-format")
        .join(file);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let prefix = format!("- {{id: {contract}.");
    let names: Vec<String> = text
        .lines()
        .filter_map(|line| line.strip_prefix(&prefix))
        .filter_map(|rest| rest.split_once(',').map(|(name, _)| name.to_owned()))
        .collect();
    assert!(
        !names.is_empty(),
        "{} names no KPI of {contract}",
        path.display()
    );
    names
}

/// `story:cloudspec-pin-7cc0c24`, Acceptance 4: `GET /stats` names every KPI of the contract
/// `model_endpoint` (cloudspec 7cc0c24, `contracts/core/model_endpoint.yaml`), each a number or
/// `null`, and counts an answered invoke under `requests` and `success`, a `429` under
/// `throttled`. `stats_fields::ALL` holds each name, so the console reads the same ones.
#[test]
fn stats_name_every_model_endpoint_kpi() {
    use weft_testkit::model_gateway::stats_fields;
    let resets = now() + 3600;
    let host = Host::start_with(
        &[
            member("a", "MODEL_CREDENTIAL_A", "m@1", 4, 900, resets),
            member("c", "MODEL_CREDENTIAL_C", "busy@1", 4, 900, resets),
        ],
        Stub::limiting(&["credential-value-c"]),
        &[],
    );
    let (ok, _) = host.invoke("m", "1", "hello there");
    let (limited, _) = host.invoke("busy", "1", "hello busy");
    assert_eq!((ok, limited), (200, 429));
    let stats = host.stats();
    let names = kpi_names("model_endpoint.yaml", "model_endpoint");
    for name in &names {
        let value = stats
            .get(name)
            .unwrap_or_else(|| panic!("GET /stats has no {name}: {stats}"));
        assert!(
            value.is_u64() || value.is_null(),
            "{name} is no count or time: {stats}"
        );
        assert!(
            stats_fields::ALL.contains(&name.as_str()),
            "stats_fields::ALL lacks {name}"
        );
    }
    assert_eq!(
        (
            &stats["requests"],
            &stats["success"],
            &stats["throttled"],
            &stats["client_error"],
            &stats["server_error"],
            &stats["timeouts"],
        ),
        (
            &json!(2),
            &json!(1),
            &json!(1),
            &json!(0),
            &json!(0),
            &json!(0)
        ),
        "{stats}"
    );
    let (p50, p95) = (
        stats["time_to_first_byte_p50"].as_u64(),
        stats["time_to_first_byte_p95"].as_u64(),
    );
    assert!(p50.is_some() && p50 <= p95, "{stats}");
    let (d50, d95) = (
        stats["duration_p50"].as_u64(),
        stats["duration_p95"].as_u64(),
    );
    assert!(d50.is_some() && d50 <= d95, "{stats}");
    assert_eq!(
        stats["first_token_latency_p99"],
        Value::Null,
        "no streaming invoke: {stats}"
    );
}

/// The counters of `GET /stats` (`model_gateway::Stats`) at a clock the test sets: a request older
/// than the window of 15 minutes leaves the counts but stays in the last 50; `429` is its own class,
/// `throttled`, and not in `client_error`; a `504` is a timeout; the latency p99 is over the
/// requests that are not streaming, the first token latency p99 over the streaming ones; a request without a route counts under `none`; the time to first byte p50 and
/// p95 are the nearest ranks of the window's requests, `null` without any; the last 50 requests
/// are kept, newest first; the fields are those of `stats_fields::ALL`.
#[test]
fn the_counters_keep_fifteen_minutes_per_route_and_status_class_and_the_last_fifty_requests() {
    use weft_testkit::model_gateway::{stats_fields, Done, Route, Stats};
    // 2026-11-29T08:00:30Z.
    let now = 1_795_939_230;
    let minute = now - now % 60;
    let done = |at: i64, route: Option<Route>, status: u16, ms: u64| Done {
        at,
        route,
        member: route
            .filter(|r| *r == Route::Hosted)
            .map(|_| "a".to_string()),
        model: Some("m@1".to_string()),
        status,
        attempts: u32::from(route.is_some()),
        ttfb_ms: ms,
        duration_ms: ms,
        streaming: false,
    };
    let stats = Stats::new();
    assert_eq!(stats.snapshot(now)["time_to_first_byte_p50"], Value::Null);
    stats.record(done(now - 16 * 60, Some(Route::Hosted), 200, 9000));
    stats.record(done(now - 60, Some(Route::Hosted), 200, 10));
    stats.record(done(now, Some(Route::Hosted), 429, 20));
    stats.record(done(now, Some(Route::Hosted), 404, 30));
    stats.record(done(now, Some(Route::Local), 504, 40));
    stats.record(done(now, None, 400, 50));
    let s = stats.snapshot(now);

    let mut keys: Vec<&str> = s
        .as_object()
        .expect("an object")
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    let mut want = stats_fields::ALL.to_vec();
    want.sort_unstable();
    assert_eq!(keys, want);

    let minutes = s["per_minute"].as_array().expect("a list");
    assert_eq!(minutes.len(), 15);
    assert_eq!(minutes[0]["minute"], minute - 14 * 60);
    assert_eq!(minutes[14]["minute"], minute);
    let zero = json!({"success": 0, "client_error": 0, "throttled": 0, "server_error": 0});
    assert_eq!(
        minutes[14]["hosted"],
        json!({"success": 0, "client_error": 1, "throttled": 1, "server_error": 0})
    );
    assert_eq!(
        minutes[13]["hosted"],
        json!({"success": 1, "client_error": 0, "throttled": 0, "server_error": 0})
    );
    assert_eq!(
        minutes[14]["local"],
        json!({"success": 0, "client_error": 0, "throttled": 0, "server_error": 1})
    );
    assert_eq!(
        minutes[14]["none"],
        json!({"success": 0, "client_error": 1, "throttled": 0, "server_error": 0})
    );
    assert_eq!(minutes[0]["hosted"], zero);
    assert_eq!(
        s["by_route"]["hosted"],
        json!({"success": 1, "client_error": 1, "throttled": 1, "server_error": 0})
    );
    assert_eq!(
        s["by_route"]["local"],
        json!({"success": 0, "client_error": 0, "throttled": 0, "server_error": 1})
    );
    // Nearest rank over 10, 20, 30, 40, 50 ms: the 3rd and the 5th; the old 9000 ms is out.
    assert_eq!(
        (&s["time_to_first_byte_p50"], &s["time_to_first_byte_p95"]),
        (&json!(30), &json!(50))
    );
    // The model_endpoint KPIs over the window: five requests, the 504 a timeout, the durations
    // the same nearest ranks; no streaming request, so no first token latency.
    let kpis = |s: &Value| {
        [
            "requests",
            "success",
            "client_error",
            "throttled",
            "server_error",
            "timeouts",
            "duration_p50",
            "duration_p95",
            "latency_p99",
            "first_token_latency_p99",
        ]
        .map(|name| s[name].clone())
    };
    let mut want: Vec<Value> = [5, 1, 2, 1, 1, 1, 30, 50, 50].map(|n| json!(n)).to_vec();
    want.push(Value::Null);
    assert_eq!(kpis(&s).to_vec(), want);
    let streamed = Stats::new();
    streamed.record(Done {
        streaming: true,
        ..done(now, Some(Route::Hosted), 200, 70)
    });
    streamed.record(done(now, Some(Route::Hosted), 200, 90));
    let t = streamed.snapshot(now);
    assert_eq!(
        (&t["first_token_latency_p99"], &t["latency_p99"]),
        (&json!(70), &json!(90))
    );
    assert_eq!((&s["in_flight"], &s["queued"]), (&json!(0), &json!(0)));
    let recent = s["recent"].as_array().expect("a list");
    assert_eq!(recent.len(), 6);
    assert_eq!(
        recent[0],
        json!({"at": now, "route": null, "member": null, "model": "m@1", "status": 400, "attempts": 0, "duration_ms": 50})
    );
    assert_eq!(recent[5]["duration_ms"], 9000);

    for ms in 0..60 {
        stats.record(done(now, Some(Route::Local), 200, ms));
    }
    let s = stats.snapshot(now);
    let recent = s["recent"].as_array().expect("a list");
    assert_eq!(recent.len(), 50);
    assert_eq!(recent[0]["duration_ms"], 59);
    assert_eq!(recent[49]["duration_ms"], 10);

    let guard = stats.enter();
    assert_eq!(stats.snapshot(now)["in_flight"], 1);
    drop(guard);
    assert_eq!(stats.snapshot(now)["in_flight"], 0);
}

/// The pool's member states and commands (cloudspec a910c53, `story:credential-member-state`),
/// in the domain's outcomes and order:
///
/// - `RecordCredentialRejected` moves an `Active` member `Rejected` with the reason and the time,
///   ends its bound sessions (`credential_rejected`, nothing spent) and sets its `live` to 0;
///   `member_not_active` for one that is not `Active`; a reason outside the enum does not read.
/// - `BindSession` passes over a member that is not `Active`; a model with no `Active` member
///   holds the session with no `held_until` (`held-no-active-member`).
/// - `ReinstateMember` makes a `Rejected` member `Active` and clears both fields;
///   `member_not_rejected` otherwise.
/// - `RetireMember` refuses a member with a bound session (`member_has_sessions`), retires an
///   `Active` or `Rejected` one (a rejected one keeps its reason), and refuses a retired one
///   (`member_retired`).
/// - `AddMember` with a `provider_id` is refused `no_such_provider`: the pool holds no provider.
/// - `Capacity`: one row per model over its `Active` members, `free` the sum of `cap - live`,
///   `next_reset` the earliest reset of an active member whose quota is spent, else `null`.
#[test]
fn the_pool_serves_member_states_their_commands_and_capacity() {
    let now = now();
    let host = Host::start(
        &[
            member("a", "MODEL_CREDENTIAL_A", "m@1", 4, 900, now + 3600),
            member("b", "MODEL_CREDENTIAL_B", "m@1", 2, 0, now + 600),
            member("c", "MODEL_CREDENTIAL_C", "other@1", 1, 100, now + 60),
        ],
        Duration::ZERO,
        &[],
    );
    let pool = host.pool.url();
    let command = |name: &str, input: Value| post(&pool, &format!("/commands/{name}"), &input);
    let refused = |answer: (u16, Value), status: u16, code: &str| {
        assert_eq!(
            (answer.0, &answer.1["error"]),
            (status, &json!(code)),
            "{}",
            answer.1
        );
    };
    let capacity = || {
        let (status, rows) = get(&pool, "/views/Capacity");
        assert_eq!(status, 200, "Capacity: {rows}");
        rows
    };

    let a = host.member("a");
    assert_eq!(
        (&a["state"], &a["rejected_reason"], &a["rejected_at"]),
        (&json!("Active"), &Value::Null, &Value::Null),
        "{a}"
    );
    assert_eq!(
        capacity(),
        json!([
            {"model": "m@1", "members_active": 2, "live": 0, "cap": 6, "free": 6,
             "remaining": 900, "next_reset": now + 600,
             "usable_now": 2, "usable_with_weekly_room": 2, "usable_in_use": 0,
             "weekly_room_percent": null},
            {"model": "other@1", "members_active": 1, "live": 0, "cap": 1, "free": 1,
             "remaining": 100, "next_reset": null,
             "usable_now": 1, "usable_with_weekly_room": 1, "usable_in_use": 0,
             "weekly_room_percent": null},
        ])
    );

    // s1 is bound to a and counted, then the provider refuses a's credential.
    host.bind_at_the_pool("s1", "m@1");
    assert_eq!(host.member("a")["live"], 1);
    refused(
        command(
            "RecordCredentialRejected",
            json!({"member_id": "a", "reason": "lost", "at": now}),
        ),
        400,
        "bad_input",
    );
    let (status, rejected) = command(
        "RecordCredentialRejected",
        json!({"member_id": "a", "reason": "expired", "at": now}),
    );
    assert_eq!(
        (status, &rejected["outcome"]),
        (200, &json!("rejected")),
        "{rejected}"
    );
    let a = host.member("a");
    assert_eq!(
        (
            &a["state"],
            &a["rejected_reason"],
            &a["rejected_at"],
            &a["live"]
        ),
        (
            &json!("Rejected"),
            &json!("expired"),
            &json!(now),
            &json!(0)
        ),
        "{a}"
    );
    let s1 = host.session("s1");
    assert_eq!(
        (
            &s1["state"],
            &s1["ended_reason"],
            &s1["tokens_spent"],
            &s1["invocations_spent"]
        ),
        (
            &json!("Ended"),
            &json!("credential_rejected"),
            &json!(0),
            &json!(0)
        ),
        "{s1}"
    );
    refused(
        command(
            "RecordCredentialRejected",
            json!({"member_id": "a", "reason": "revoked", "at": now}),
        ),
        409,
        "member_not_active",
    );
    refused(
        command(
            "RecordCredentialRejected",
            json!({"member_id": "nope", "reason": "revoked", "at": now}),
        ),
        404,
        "unknown_member",
    );
    assert_eq!(capacity()[0]["members_active"], 1);

    // a is passed over: b qualifies only after its window reset, so s2 is held until b's reset.
    command("OpenSession", json!({"session_id": "s2", "model": "m@1"}));
    let (_, held) = command(
        "BindSession",
        json!({"session_id": "s2", "model": "m@1", "used_at": now}),
    );
    assert_eq!(held["outcome"], "held", "{held}");
    assert_eq!(held["row"]["held_until"], now + 600, "{held}");

    // c rejected too: other@1 has no Active member, so a session is held with no reset to wait
    // for, and the model has no Capacity row.
    command(
        "RecordCredentialRejected",
        json!({"member_id": "c", "reason": "unauthorized", "at": now}),
    );
    command(
        "OpenSession",
        json!({"session_id": "s3", "model": "other@1"}),
    );
    let (_, held) = command(
        "BindSession",
        json!({"session_id": "s3", "model": "other@1", "used_at": now}),
    );
    assert_eq!(held["outcome"], "held-no-active-member", "{held}");
    assert_eq!(held["row"]["state"], "Held", "{held}");
    assert_eq!(held["row"]["held_until"], Value::Null, "{held}");
    let models: Vec<Value> = capacity()
        .as_array()
        .expect("a list")
        .iter()
        .map(|row| row["model"].clone())
        .collect();
    assert_eq!(models, [json!("m@1")]);

    // Reinstated, a takes sessions again.
    refused(
        command("ReinstateMember", json!({"member_id": "b"})),
        409,
        "member_not_rejected",
    );
    let (status, reinstated) = command("ReinstateMember", json!({"member_id": "a"}));
    assert_eq!(
        (status, &reinstated["outcome"]),
        (200, &json!("reinstated")),
        "{reinstated}"
    );
    let a = host.member("a");
    assert_eq!(
        (&a["state"], &a["rejected_reason"], &a["rejected_at"]),
        (&json!("Active"), &Value::Null, &Value::Null),
        "{a}"
    );
    let bound = host.bind_at_the_pool("s4", "m@1");
    assert_eq!(bound["row"]["member_id"], "a", "{bound}");
    assert_eq!(
        capacity()[0],
        json!({"model": "m@1", "members_active": 2, "live": 1, "cap": 6, "free": 5,
               "remaining": 900, "next_reset": now + 600,
               "usable_now": 2, "usable_with_weekly_room": 2, "usable_in_use": 1,
               "weekly_room_percent": null})
    );

    // Retire: refused while a session is bound to the member, then retired; a rejected member
    // keeps its reason; a retired one is refused.
    refused(
        command("RetireMember", json!({"member_id": "a"})),
        409,
        "member_has_sessions",
    );
    let (status, retired) = command("RetireMember", json!({"member_id": "c"}));
    assert_eq!(
        (status, &retired["outcome"]),
        (200, &json!("retired")),
        "{retired}"
    );
    let c = host.member("c");
    assert_eq!(
        (&c["state"], &c["rejected_reason"]),
        (&json!("Retired"), &json!("unauthorized")),
        "{c}"
    );
    refused(
        command("RetireMember", json!({"member_id": "c"})),
        409,
        "member_retired",
    );
    refused(
        command("ReinstateMember", json!({"member_id": "c"})),
        409,
        "member_not_rejected",
    );

    // A member a provider contributes: the pool holds no provider, so none is Ready.
    let mut contributed = member("d", "MODEL_CREDENTIAL_A", "m@1", 1, 10, now + 60);
    contributed["provider_id"] = json!("00000000-0000-0000-0000-000000000001");
    refused(command("AddMember", contributed), 404, "no_such_provider");
    let mut plain = member("e", "MODEL_CREDENTIAL_A", "m@1", 1, 10, now + 60);
    plain["provider_id"] = Value::Null;
    let (status, added) = command("AddMember", plain);
    assert_eq!(
        (status, &added["outcome"], &added["row"]["state"]),
        (200, &json!("added"), &json!("Active")),
        "{added}"
    );
}

/// The pool's figures of cloudspec 7cc0c24 (`story:credential-pool-kpis`):
///
/// - `AddMember` takes `counted` (absent: `true`) and `in_flight_cap`; a member's row carries
///   them with `windows`, `weekly_used_percent`, `limited_until`, `login_retry_at`,
///   `last_outcome` and `last_model`, absent until set.
/// - `RecordLimit` writes the windows of the report, the weekly used percent and the instant the
///   member is limited until; a report with no `limited_until` lifts the limit. A window that does
///   not read is `bad_input`.
/// - `RequireLogin` moves an `Active` member `LoginRequired` with `login_retry_at` (it takes no
///   session and counts in no `Capacity` row); `CompleteLogin` makes it `Active` again and clears
///   the instant; `login_not_required` for a member whose login is not required.
/// - A session opens with `attempts` and `rebinds` 0. `QueueRequest` sets `last_seen`, refused
///   `session_ended` on an ended session; `StartRequest` sets `last_model` and `queue_wait_ms`,
///   refused `not_bound` unless the session is bound to that member; `RecordRequest` adds its
///   attempts and rebinds to the session's, sets `last_model`, `queue_wait_ms`, `last_ttfb_ms` and
///   `last_seen`, and the member's `last_outcome` and `last_model` (none for a request with no
///   member).
/// - `Capacity` adds `usable_now` (counted members no window limits), `usable_with_weekly_room`
///   (of them, those with weekly room or no weekly window), `usable_in_use` (of them, those with a
///   live session) and `weekly_room_percent` (the mean of `100 - weekly_used_percent` over the
///   counted members that reported one, `null` when none did).
#[test]
fn the_pool_records_requests_limit_windows_and_usable_capacity() {
    let now = now();
    let mut shared = member("c", "MODEL_CREDENTIAL_C", "m@1", 2, 100, now + 3600);
    shared["counted"] = json!(false);
    shared["in_flight_cap"] = json!(3);
    let host = Host::start(
        &[
            member("a", "MODEL_CREDENTIAL_A", "m@1", 4, 900, now + 3600),
            member("b", "MODEL_CREDENTIAL_B", "m@1", 4, 800, now + 3600),
            shared,
        ],
        Duration::ZERO,
        &[],
    );
    let pool = host.pool.url();
    let command = |name: &str, input: Value| post(&pool, &format!("/commands/{name}"), &input);
    let refused = |answer: (u16, Value), status: u16, code: &str| {
        assert_eq!(
            (answer.0, &answer.1["error"]),
            (status, &json!(code)),
            "{}",
            answer.1
        );
    };
    let capacity = || {
        let (status, rows) = get(&pool, "/views/Capacity");
        assert_eq!(status, 200, "Capacity: {rows}");
        rows[0].clone()
    };
    let usable = || {
        let row = capacity();
        (
            row["usable_now"].clone(),
            row["usable_with_weekly_room"].clone(),
            row["usable_in_use"].clone(),
            row["weekly_room_percent"].clone(),
        )
    };

    let a = host.member("a");
    assert_eq!(
        (
            &a["counted"],
            &a["in_flight_cap"],
            &a["windows"],
            &a["weekly_used_percent"],
            &a["limited_until"],
            &a["login_retry_at"],
            &a["last_outcome"],
            &a["last_model"],
        ),
        (
            &json!(true),
            &Value::Null,
            &Value::Null,
            &Value::Null,
            &Value::Null,
            &Value::Null,
            &Value::Null,
            &Value::Null,
        ),
        "{a}"
    );
    let c = host.member("c");
    assert_eq!(
        (&c["counted"], &c["in_flight_cap"]),
        (&json!(false), &json!(3)),
        "{c}"
    );
    assert_eq!(usable(), (json!(2), json!(2), json!(0), Value::Null));

    // Limit windows: a's weekly window is 40 % used and a short window limits it; b's weekly
    // window is full; c reports one too, which counts nowhere.
    let window = |name: &str, length: &str, used: i64, limited: Option<i64>| {
        json!({"name": name, "length": length, "used_percent": used, "resets_at": now + 600,
               "limited_until": limited, "model": null})
    };
    let windows_a = json!([
        window("five_hour", "PT5H", 100, Some(now + 600)),
        window("weekly", "P7D", 40, None),
    ]);
    let (status, recorded) = command(
        "RecordLimit",
        json!({"member_id": "a", "remaining": 0, "resets_at": now + 600, "windows": windows_a,
               "weekly_used_percent": 40, "limited_until": now + 600}),
    );
    assert_eq!(
        (status, &recorded["outcome"]),
        (200, &json!("recorded")),
        "{recorded}"
    );
    let a = host.member("a");
    assert_eq!(
        (
            &a["windows"],
            &a["weekly_used_percent"],
            &a["limited_until"]
        ),
        (&windows_a, &json!(40), &json!(now + 600)),
        "{a}"
    );
    command(
        "RecordLimit",
        json!({"member_id": "b", "remaining": 800, "resets_at": now + 3600,
               "windows": [window("weekly", "P7D", 100, None)], "weekly_used_percent": 100,
               "limited_until": null}),
    );
    command(
        "RecordLimit",
        json!({"member_id": "c", "remaining": 100, "resets_at": now + 3600,
               "weekly_used_percent": 10}),
    );
    refused(
        command(
            "RecordLimit",
            json!({"member_id": "b", "remaining": 1, "resets_at": now,
                   "windows": [{"name": "weekly"}]}),
        ),
        400,
        "bad_input",
    );
    // a is limited, b has no weekly room; the room is the mean over a and b, (60 + 0) / 2.
    assert_eq!(usable(), (json!(1), json!(0), json!(0), json!(30.0)));

    // A report with no limited_until lifts a's limit.
    command(
        "RecordLimit",
        json!({"member_id": "a", "remaining": 900, "resets_at": now + 3600,
               "weekly_used_percent": 45}),
    );
    let a = host.member("a");
    assert_eq!(
        (&a["windows"], &a["limited_until"]),
        (&Value::Null, &Value::Null),
        "{a}"
    );
    assert_eq!(usable(), (json!(2), json!(1), json!(0), json!(27.5)));

    // A session's requests: queued, started on its member, recorded.
    let bound = host.bind_at_the_pool("s1", "m@1");
    let s1 = host.session("s1");
    assert_eq!(
        (&s1["attempts"], &s1["rebinds"], &s1["last_seen"]),
        (&json!(0), &json!(0), &Value::Null),
        "{s1}"
    );
    let on = bound["row"]["member_id"]
        .as_str()
        .expect("a member")
        .to_owned();
    assert_eq!(usable().2, json!(1));
    let (status, queued) = command(
        "QueueRequest",
        json!({"session_id": "s1", "model": "m@1", "at": now}),
    );
    assert_eq!(
        (status, &queued["outcome"], &queued["row"]["last_seen"]),
        (200, &json!("queued"), &json!(now)),
        "{queued}"
    );
    refused(
        command(
            "QueueRequest",
            json!({"session_id": "nope", "model": "m@1", "at": now}),
        ),
        404,
        "unknown_session",
    );
    let other = if on == "a" { "b" } else { "a" };
    refused(
        command(
            "StartRequest",
            json!({"session_id": "s1", "member_id": other, "model": "m@1", "queue_wait_ms": 4}),
        ),
        409,
        "not_bound",
    );
    let (status, started) = command(
        "StartRequest",
        json!({"session_id": "s1", "member_id": on, "model": "m@1", "queue_wait_ms": 4}),
    );
    assert_eq!(
        (
            status,
            &started["outcome"],
            &started["row"]["last_model"],
            &started["row"]["queue_wait_ms"]
        ),
        (200, &json!("started"), &json!("m@1"), &json!(4)),
        "{started}"
    );
    let record = |member: Value, outcome: &str, attempts: i64, rebinds: i64, ttfb: Value| {
        json!({"session_id": "s1", "member_id": member, "model": "m@1", "outcome": outcome,
               "attempts": attempts, "rebinds": rebinds, "queue_wait_ms": 4, "ttfb_ms": ttfb,
               "duration_ms": 30, "at": now + 1})
    };
    let (status, recorded) = command("RecordRequest", record(json!(on), "ok", 2, 1, json!(12)));
    assert_eq!(
        (status, &recorded["outcome"]),
        (200, &json!("recorded")),
        "{recorded}"
    );
    command(
        "RecordRequest",
        record(Value::Null, "refused", 1, 0, Value::Null),
    );
    refused(
        command(
            "RecordRequest",
            record(json!(on), "lost", 1, 0, Value::Null),
        ),
        400,
        "bad_input",
    );
    let s1 = host.session("s1");
    assert_eq!(
        (
            &s1["attempts"],
            &s1["rebinds"],
            &s1["last_model"],
            &s1["queue_wait_ms"],
            &s1["last_ttfb_ms"],
            &s1["last_seen"]
        ),
        (
            &json!(3),
            &json!(1),
            &json!("m@1"),
            &json!(4),
            &Value::Null,
            &json!(now + 1)
        ),
        "{s1}"
    );
    let member = host.member(&on);
    assert_eq!(
        (&member["last_outcome"], &member["last_model"]),
        (&json!("ok"), &json!("m@1")),
        "{member}"
    );
    let end = json!({"session_id": "s1", "member_id": on, "tokens_spent": 1,
                     "invocations_spent": 1});
    command("EndSession", end);
    refused(
        command(
            "QueueRequest",
            json!({"session_id": "s1", "model": "m@1", "at": now}),
        ),
        409,
        "session_ended",
    );

    // Login: a member whose login is required takes no session and counts in no Capacity row.
    let (status, required) = command(
        "RequireLogin",
        json!({"member_id": "b", "retry_at": now + 120}),
    );
    assert_eq!(
        (
            status,
            &required["outcome"],
            &required["row"]["state"],
            &required["row"]["login_retry_at"]
        ),
        (
            200,
            &json!("login-required"),
            &json!("LoginRequired"),
            &json!(now + 120)
        ),
        "{required}"
    );
    refused(
        command(
            "RequireLogin",
            json!({"member_id": "b", "retry_at": now + 120}),
        ),
        409,
        "member_not_active",
    );
    assert_eq!(capacity()["members_active"], 2);
    command("OpenSession", json!({"session_id": "s2", "model": "m@1"}));
    let (_, bound) = command(
        "BindSession",
        json!({"session_id": "s2", "model": "m@1", "used_at": now}),
    );
    assert_ne!(bound["row"]["member_id"], "b", "{bound}");
    refused(
        command("CompleteLogin", json!({"member_id": "a"})),
        409,
        "login_not_required",
    );
    let (status, logged_in) = command("CompleteLogin", json!({"member_id": "b"}));
    assert_eq!(
        (
            status,
            &logged_in["outcome"],
            &logged_in["row"]["state"],
            &logged_in["row"]["login_retry_at"]
        ),
        (200, &json!("logged-in"), &json!("Active"), &Value::Null),
        "{logged_in}"
    );
    command(
        "RequireLogin",
        json!({"member_id": "b", "retry_at": now + 120}),
    );
    let (status, retired) = command("RetireMember", json!({"member_id": "b"}));
    assert_eq!(
        (status, &retired["row"]["state"]),
        (200, &json!("Retired")),
        "{retired}"
    );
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
    assert_eq!(s2["ended_reason"], "expired", "{s2}");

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
    assert_eq!(s1["ended_reason"], "ended", "{s1}");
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
/// every `PT1S`. The pool runs no level step. Since cloudspec a910c53
/// (`story:step-refusal-record`) it writes the record of the refused step on its standard error
/// before it listens: one `cloudspec-step-refusal/1` JSON line that validates against the vendored
/// schema, with reason `step_loop_deferred`, and no other line names the step. A `Pending` session
/// stays `Pending` until a caller sends `BindSession`. cloudspec 6be94bc
/// (`story:member-secret-grants`) adds two level steps as `weft.actors.ControlPlane` every `PT5S`,
/// `UngrantedDeliveries` -> `weft.secrets.GrantPlatformSecret` and `RetiredGrants` ->
/// `weft.secrets.RevokePlatformGrant`: no component of weft serves the member deliveries they
/// read, so each has its record too, reason `member_deliveries_not_served`.
#[test]
fn the_pool_writes_the_record_of_its_refused_level_step() {
    let dir = TempDir::new();
    let log = dir.path().join("pool.log");
    let pool = Program::start(
        POOL,
        &["--listen".into(), "127.0.0.1:0".into()],
        &[],
        log.clone(),
    );
    let text = std::fs::read_to_string(&log).expect("the pool's log reads");
    let records: Vec<Value> = text
        .lines()
        .filter(|line| line.starts_with('{'))
        .map(|line| serde_json::from_str(line).unwrap_or_else(|e| panic!("{line}: {e}")))
        .collect();
    assert_eq!(records.len(), 3, "one record per refused step in {text:?}");
    let schema = crate::step_refusal::schema();
    for record in &records {
        assert_eq!(
            crate::step_refusal::errors(&schema, record),
            Vec::<String>::new(),
            "{record}"
        );
    }
    let grant_step = |view: &str, command: &str| {
        json!({
            "format": "cloudspec-step-refusal/1", "component": "credential-pool",
            "view": view, "command": command, "actor": "weft.actors.ControlPlane",
            "every": "PT5S", "reason": "member_deliveries_not_served",
        })
    };
    assert_eq!(
        records[1..],
        [
            grant_step(
                "weft.credentials.UngrantedDeliveries",
                "weft.secrets.GrantPlatformSecret"
            ),
            grant_step(
                "weft.credentials.RetiredGrants",
                "weft.secrets.RevokePlatformGrant"
            ),
        ]
    );
    assert_eq!(
        records[0],
        json!({
            "format": "cloudspec-step-refusal/1", "component": "credential-pool",
            "view": "weft.credentials.PendingSessions",
            "command": "weft.credentials.BindSession", "actor": "weft.actors.Instance",
            "every": "PT1S", "reason": "step_loop_deferred",
        })
    );
    let line = "{\"format\":\"cloudspec-step-refusal/1\",\"component\":\"credential-pool\",\
                \"view\":\"weft.credentials.PendingSessions\",\
                \"command\":\"weft.credentials.BindSession\",\"actor\":\"weft.actors.Instance\",\
                \"every\":\"PT1S\",\"reason\":\"step_loop_deferred\"}";
    assert!(
        text.lines().any(|candidate| candidate == line),
        "the record is written as cloudspec's example line: {text:?}"
    );
    assert!(
        !text.contains("refused step_loop_deferred"),
        "the old refusal line is gone: {text:?}"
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
