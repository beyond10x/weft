//! `story:provider-members-in-pool`: the pool and the gateway read the providers file of the
//! control host (`--providers`, the format of `docs/provider-registry.md`), for each provider its
//! id (the entry's `name`), adapter and endpoint (claude: `settings.base_url`). `AddMember` with a
//! `provider_id` is accepted for a provider of the file that contributes credentials, refused
//! `no_such_provider` for one the file does not name and `not_contributed` for one that
//! contributes no credentials. The gateway calls a session bound to a provider's member at that
//! provider's endpoint with the member's credential from its variable, and a member without a
//! provider at `--provider`, as before. A member's model without a version (a provider's model id)
//! is listed and invoked as version `latest`.
//!
//! Two stub providers on loopback in this test process: the claude provider's endpoint and the
//! `--provider` of members without one. The tokens are markers made by the test; no request leaves
//! loopback.

use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use weft_testkit::http_json;
use weft_testkit::provider_stub::Stub;
use weft_testkit::TempDir;

use crate::model_gateway_host::{get, post, Program, GATEWAY, POOL};

/// A call one stub provider answered: path, `anthropic-beta` header and the body's model.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Call {
    path: String,
    beta: Option<String>,
    model: String,
}

/// A stub provider on loopback and the calls it answered.
struct Provider {
    stub: Arc<Stub>,
    calls: Arc<Mutex<Vec<Call>>>,
    url: String,
}

impl Provider {
    fn start() -> Self {
        Self::start_with(Stub::new(Duration::ZERO))
    }

    /// [`Provider::start`] with the stub provider `stub`.
    fn start_with(stub: Stub) -> Self {
        let stub = Arc::new(stub);
        let calls = Arc::new(Mutex::new(Vec::new()));
        let (served, recorded) = (Arc::clone(&stub), Arc::clone(&calls));
        let address = http_json::serve("127.0.0.1:0", move |request| {
            let body: Value = serde_json::from_slice(&request.body).unwrap_or(Value::Null);
            recorded.lock().expect("the calls lock").push(Call {
                path: request.path.clone(),
                beta: request.header("anthropic-beta").map(str::to_string),
                model: body["model"].as_str().unwrap_or_default().to_string(),
            });
            served.route(request)
        })
        .expect("the stub provider listens");
        Self {
            stub,
            calls,
            url: format!("http://{address}"),
        }
    }

    fn calls(&self) -> Vec<Call> {
        self.calls.lock().expect("the calls lock").clone()
    }
}

/// A token no real provider issued: a marker of this test run.
fn marker(name: &str) -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("after the epoch")
        .as_nanos();
    format!("marker-{name}-{}-{nanos:x}", std::process::id())
}

fn member(id: &str, secret: &str, model: &str, provider_id: Option<&str>) -> Value {
    json!({
        "member_id": id, "secret": secret, "model": model, "cap": 4,
        "remaining": 100_000, "resets_at": 0, "provider_id": provider_id,
    })
}

/// Acceptance 1 and 2: a provider whose endpoint is a stub, a member added with its
/// `provider_id` (by `AddMember`, and from the members file as `tools/local-weft.sh` writes it),
/// a session bound through the gateway reaches that endpoint with the member's token from its
/// variable; an unknown `provider_id` is refused `no_such_provider`.
#[test]
fn a_providers_member_is_called_at_that_providers_endpoint_with_its_token() {
    let dir = TempDir::new();
    let claude = Provider::start();
    let plain = Provider::start();
    let token_a = marker("a");
    let token_b = marker("b");
    let plain_token = marker("plain");

    let providers = dir.path().join("providers.json");
    let file = json!([
        {"name": "gpu-cloud", "adapter": "runpod", "contributes": ["machines"], "secret": "gpu-cloud-key"},
        {"name": "claude", "adapter": "claude", "contributes": ["credentials"], "settings": {
            "base_url": claude.url,
            "members": [{"secret": "test-token-b", "model": "claude-test-model", "cap": 4}],
        }},
    ]);
    std::fs::write(&providers, file.to_string()).expect("the providers file writes");
    let members = dir.path().join("members.json");
    let listed = json!([
        member("plain-a", "plain-credential-a", "plain-model@1", None),
        member(
            "test-token-b",
            "test-token-b",
            "claude-other-model",
            Some("claude")
        ),
    ]);
    std::fs::write(&members, listed.to_string()).expect("the members file writes");
    let words = |words: &[&str]| {
        words
            .iter()
            .map(|word| word.to_string())
            .collect::<Vec<_>>()
    };

    let pool = Program::start(
        POOL,
        &words(&[
            "--listen",
            "127.0.0.1:0",
            "--members",
            &members.display().to_string(),
            "--providers",
            &providers.display().to_string(),
        ]),
        &[],
        dir.path().join("pool.log"),
    );
    let pool_url = pool.url();
    let add = |input: Value| post(&pool_url, "/commands/AddMember", &input);

    // Acceptance 2: a provider the file does not name, and one that contributes no credentials.
    let (status, refused) = add(member(
        "x",
        "test-token-x",
        "claude-test-model",
        Some("nope"),
    ));
    assert_eq!(
        (status, &refused["error"]),
        (404, &json!("no_such_provider")),
        "{refused}"
    );
    let (status, refused) = add(member(
        "y",
        "test-token-y",
        "claude-test-model",
        Some("gpu-cloud"),
    ));
    assert_eq!(
        (status, &refused["error"]),
        (409, &json!("not_contributed")),
        "{refused}"
    );

    // A member of the claude provider, added with its provider_id.
    let (status, added) = add(member(
        "test-token-a",
        "test-token-a",
        "claude-test-model",
        Some("claude"),
    ));
    assert_eq!(
        (status, &added["outcome"]),
        (200, &json!("added")),
        "{added}"
    );
    assert_eq!(added["row"]["provider_id"], "claude", "{added}");
    let (status, rows) = get(&pool_url, "/views/Members");
    assert_eq!(status, 200, "Members: {rows}");
    let provider_of = |id: &str| {
        rows.as_array()
            .expect("Members is a list")
            .iter()
            .find(|row| row["member_id"] == id)
            .unwrap_or_else(|| panic!("no member {id} in {rows}"))["provider_id"]
            .clone()
    };
    assert_eq!(provider_of("test-token-a"), "claude");
    assert_eq!(provider_of("test-token-b"), "claude");
    assert_eq!(provider_of("plain-a"), Value::Null);

    let gateway = Program::start(
        GATEWAY,
        &words(&[
            "--listen",
            "127.0.0.1:0",
            "--pool",
            &pool_url,
            "--provider",
            &plain.url,
            "--providers",
            &providers.display().to_string(),
        ]),
        &[
            ("TEST_TOKEN_A", &token_a),
            ("TEST_TOKEN_B", &token_b),
            ("PLAIN_CREDENTIAL_A", &plain_token),
        ],
        dir.path().join("gateway.log"),
    );
    let gateway_url = gateway.url();

    // A provider's model id has no version: it is listed as version latest.
    let (status, models) = get(&gateway_url, "/models");
    assert_eq!(status, 200, "list_models: {models}");
    assert_eq!(
        models,
        json!({"models": [
            {"name": "claude-other-model", "version": "latest", "upstream": "hosted"},
            {"name": "claude-test-model", "version": "latest", "upstream": "hosted"},
            {"name": "plain-model", "version": "1", "upstream": "hosted"},
        ]})
    );

    let invoke = |model: &str, version: &str| {
        post(
            &gateway_url,
            "/invoke",
            &json!({"model": model, "version": version, "input": "hello"}),
        )
    };
    let (status, first) = invoke("claude-test-model", "latest");
    assert_eq!(status, 200, "invoke: {first}");
    assert_eq!(first["member_id"], "test-token-a", "{first}");
    let (status, second) = invoke("claude-other-model", "latest");
    assert_eq!(status, 200, "invoke: {second}");
    assert_eq!(second["member_id"], "test-token-b", "{second}");
    let (status, third) = invoke("plain-model", "1");
    assert_eq!(status, 200, "invoke: {third}");
    assert_eq!(third["member_id"], "plain-a", "{third}");

    // The provider's members reached its endpoint with their tokens, the Messages API path, the
    // oauth beta header and the model id; the member without a provider reached --provider.
    assert_eq!(claude.stub.credentials_seen(), vec![token_a, token_b]);
    let beta = Some("oauth-2025-04-20".to_string());
    assert_eq!(
        claude.calls(),
        vec![
            Call {
                path: "/v1/messages".into(),
                beta: beta.clone(),
                model: "claude-test-model".into()
            },
            Call {
                path: "/v1/messages".into(),
                beta: beta.clone(),
                model: "claude-other-model".into()
            },
        ]
    );
    assert_eq!(plain.stub.credentials_seen(), vec![plain_token]);
    assert_eq!(
        plain.calls(),
        vec![Call {
            path: "/v1/messages".into(),
            beta,
            model: "plain-model".into()
        }]
    );
    let log =
        std::fs::read_to_string(dir.path().join("gateway.log")).expect("the gateway log reads");
    assert!(
        !log.contains("marker-"),
        "the gateway log holds a token: {log}"
    );
}

/// `story:gateway-probe-and-counters` on a provider's members: a member with a `provider_id` is
/// the hosted route, through that provider's endpoint. `POST /probe` of its model answers route
/// `hosted`, status 200 and the member; the provider's `429` without `Retry-After` for the only
/// member of another model records that member's limit for 60 s (`remaining` 0), ends the session
/// with nothing spent, finds no other member to retry on and answers `429` `limit_exceeded` with
/// `held_until` and `Retry-After: 60`; `GET /stats` counts both under the hosted route (one
/// `success`, one `throttled`) and lists them with member, model and attempts. The `--provider` of
/// members without a provider is not called.
#[test]
fn a_providers_member_is_probed_and_counted_as_the_hosted_route() {
    let dir = TempDir::new();
    let token_a = marker("a");
    let token_b = marker("b");
    let claude = Provider::start_with(Stub::limiting(&[&token_b]));
    let plain = Provider::start();
    let providers = dir.path().join("providers.json");
    let file = json!([
        {"name": "claude", "adapter": "claude", "contributes": ["credentials"], "settings": {
            "base_url": claude.url,
            "members": [
                {"secret": "test-token-a", "model": "claude-test-model", "cap": 4},
                {"secret": "test-token-b", "model": "claude-busy-model", "cap": 4},
            ],
        }},
    ]);
    std::fs::write(&providers, file.to_string()).expect("the providers file writes");
    let members = dir.path().join("members.json");
    let listed = json!([
        member(
            "test-token-a",
            "test-token-a",
            "claude-test-model",
            Some("claude")
        ),
        member(
            "test-token-b",
            "test-token-b",
            "claude-busy-model",
            Some("claude")
        ),
    ]);
    std::fs::write(&members, listed.to_string()).expect("the members file writes");
    let words = |words: &[&str]| {
        words
            .iter()
            .map(|word| word.to_string())
            .collect::<Vec<_>>()
    };
    let providers = providers.display().to_string();
    let pool = Program::start(
        POOL,
        &words(&[
            "--listen",
            "127.0.0.1:0",
            "--members",
            &members.display().to_string(),
            "--providers",
            &providers,
        ]),
        &[],
        dir.path().join("pool.log"),
    );
    let gateway = Program::start(
        GATEWAY,
        &words(&[
            "--listen",
            "127.0.0.1:0",
            "--pool",
            &pool.url(),
            "--provider",
            &plain.url,
            "--providers",
            &providers,
        ]),
        &[("TEST_TOKEN_A", &token_a), ("TEST_TOKEN_B", &token_b)],
        dir.path().join("gateway.log"),
    );
    let gateway_url = gateway.url();

    let (status, probed) = post(
        &gateway_url,
        "/probe",
        &json!({"model": "claude-test-model", "version": "latest"}),
    );
    assert_eq!(status, 200, "probe: {probed}");
    assert_eq!(
        (
            &probed["route"],
            &probed["status"],
            &probed["member"],
            &probed["attempts"]
        ),
        (
            &json!("hosted"),
            &json!(200),
            &json!("test-token-a"),
            &json!(1)
        ),
        "{probed}"
    );

    let before = epoch();
    let (status, retry_after, limited) = invoke_answer(&gateway_url, "claude-busy-model");
    let after = epoch();
    assert_eq!(status, 429, "invoke: {limited}");
    assert_eq!(limited["refusal"], "limit_exceeded", "{limited}");
    assert_within(&limited["held_until"], before + 60, after + 60);
    assert_eq!(retry_after.as_deref(), Some("60"), "{limited}");
    let (_, rows) = get(&pool.url(), "/views/Members");
    let b = rows
        .as_array()
        .expect("Members is a list")
        .iter()
        .find(|row| row["member_id"] == "test-token-b")
        .cloned()
        .unwrap_or_default();
    assert_eq!((&b["live"], &b["remaining"]), (&json!(0), &json!(0)), "{b}");
    assert_within(&b["resets_at"], before + 60, after + 60);

    let (status, stats) = get(&gateway_url, "/stats");
    assert_eq!(status, 200, "stats: {stats}");
    assert_eq!(
        stats["by_route"]["hosted"],
        json!({"success": 1, "client_error": 0, "throttled": 1, "server_error": 0}),
        "{stats}"
    );
    let row = |r: &Value| {
        (
            r["route"].clone(),
            r["member"].clone(),
            r["model"].clone(),
            r["status"].clone(),
            r["attempts"].clone(),
        )
    };
    let recent = stats["recent"].as_array().expect("recent is a list");
    assert_eq!(recent.len(), 2, "{stats}");
    assert_eq!(
        row(&recent[0]),
        (
            json!("hosted"),
            json!("test-token-b"),
            json!("claude-busy-model@latest"),
            json!(429),
            json!(1)
        )
    );
    assert_eq!(
        row(&recent[1]),
        (
            json!("hosted"),
            json!("test-token-a"),
            json!("claude-test-model@latest"),
            json!(200),
            json!(1)
        )
    );
    assert_eq!(claude.stub.credentials_seen(), vec![token_a, token_b]);
    assert_eq!(plain.calls(), Vec::new(), "--provider is not called");
}

/// The gateway's and the pool's clock: seconds since the Unix epoch.
fn epoch() -> i64 {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("after the epoch")
        .as_secs();
    i64::try_from(seconds).expect("seconds fit")
}

/// Asserts that `value` is a number from `low` to `high`.
fn assert_within(value: &Value, low: i64, high: i64) {
    let number = value
        .as_i64()
        .unwrap_or_else(|| panic!("{value} is no number"));
    assert!(
        (low..=high).contains(&number),
        "{number} is not within {low}..={high}"
    );
}

/// `POST /invoke` of `<model>@latest` at the gateway: the status, the `Retry-After` header and
/// the body.
fn invoke_answer(gateway: &str, model: &str) -> (u16, Option<String>, Value) {
    let body = json!({"model": model, "version": "latest", "input": "hello"});
    let answer = http_json::request(
        gateway,
        "POST",
        "/invoke",
        &[],
        body.to_string().as_bytes(),
        Duration::from_secs(10),
    )
    .expect("the gateway answers");
    let retry_after = answer.header("retry-after").map(str::to_string);
    let body = serde_json::from_slice(&answer.body).unwrap_or(Value::Null);
    (answer.status, retry_after, body)
}

/// The pool's row of `member_id` in `/views/Members`.
fn member_row(pool: &str, member_id: &str) -> Value {
    let (status, rows) = get(pool, "/views/Members");
    assert_eq!(status, 200, "Members: {rows}");
    rows.as_array()
        .expect("Members is a list")
        .iter()
        .find(|row| row["member_id"] == member_id)
        .cloned()
        .unwrap_or_else(|| panic!("no member {member_id} in {rows}"))
}

/// A pool and a gateway with the claude provider at `claude` and its two members `test-token-a`
/// and `test-token-b` of `claude-test-model`, their tokens markers.
struct TwoMembers {
    dir: TempDir,
    pool: Program,
    gateway: Program,
    token_a: String,
    token_b: String,
}

impl TwoMembers {
    fn start(claude: &Provider, token_a: String, token_b: String) -> Self {
        let dir = TempDir::new();
        let plain = "http://127.0.0.1:9";
        let providers = dir.path().join("providers.json");
        let file = json!([
            {"name": "claude", "adapter": "claude", "contributes": ["credentials"], "settings": {
                "base_url": claude.url,
                "members": [
                    {"secret": "test-token-a", "model": "claude-test-model", "cap": 4},
                    {"secret": "test-token-b", "model": "claude-test-model", "cap": 4},
                ],
            }},
        ]);
        std::fs::write(&providers, file.to_string()).expect("the providers file writes");
        let members = dir.path().join("members.json");
        let listed = json!([
            member(
                "test-token-a",
                "test-token-a",
                "claude-test-model",
                Some("claude")
            ),
            member(
                "test-token-b",
                "test-token-b",
                "claude-test-model",
                Some("claude")
            ),
        ]);
        std::fs::write(&members, listed.to_string()).expect("the members file writes");
        let providers = providers.display().to_string();
        let members = members.display().to_string();
        let pool = Program::start(
            POOL,
            &[
                "--listen",
                "127.0.0.1:0",
                "--members",
                &members,
                "--providers",
                &providers,
            ]
            .map(str::to_string),
            &[],
            dir.path().join("pool.log"),
        );
        let pool_url = pool.url();
        let gateway = Program::start(
            GATEWAY,
            &[
                "--listen",
                "127.0.0.1:0",
                "--pool",
                &pool_url,
                "--provider",
                plain,
                "--providers",
                &providers,
            ]
            .map(str::to_string),
            &[("TEST_TOKEN_A", &token_a), ("TEST_TOKEN_B", &token_b)],
            dir.path().join("gateway.log"),
        );
        Self {
            dir,
            pool,
            gateway,
            token_a,
            token_b,
        }
    }

    /// The gateway's log so far.
    fn log(&self) -> String {
        std::fs::read_to_string(self.dir.path().join("gateway.log")).expect("the gateway log reads")
    }
}

/// The provider's `429` with `Retry-After: 30` for the first member bound records that member's
/// limit (`RecordLimit`: `remaining` 0, `resets_at` 30 s on), ends its session with nothing spent
/// and retries once on the other member, whose `200` is the client's answer. `/stats` counts per
/// request: one `success` with two attempts. The next invocation is bound to the other member at once.
#[test]
fn a_providers_429_records_the_limit_and_retries_on_another_member() {
    let token_a = marker("a");
    let claude = Provider::start_with(Stub::limiting(&[&token_a]).retry_after(30));
    let hosted = TwoMembers::start(&claude, token_a, marker("b"));
    let gateway = hosted.gateway.url();
    let pool = hosted.pool.url();

    let before = epoch();
    let (status, _, first) = invoke_answer(&gateway, "claude-test-model");
    let after = epoch();
    assert_eq!(status, 200, "invoke: {first}");
    assert_eq!(first["member_id"], "test-token-b", "{first}");
    let a = member_row(&pool, "test-token-a");
    assert_eq!((&a["live"], &a["remaining"]), (&json!(0), &json!(0)), "{a}");
    assert_within(&a["resets_at"], before + 30, after + 30);
    let b = member_row(&pool, "test-token-b");
    assert_eq!(b["live"], 0, "{b}");

    let (status, stats) = get(&gateway, "/stats");
    assert_eq!(status, 200, "stats: {stats}");
    assert_eq!(
        stats["by_route"]["hosted"],
        json!({"success": 1, "client_error": 0, "throttled": 0, "server_error": 0}),
        "{stats}"
    );
    let recent = &stats["recent"][0];
    assert_eq!(
        (&recent["status"], &recent["member"], &recent["attempts"]),
        (&json!(200), &json!("test-token-b"), &json!(2)),
        "{stats}"
    );

    let (status, _, second) = invoke_answer(&gateway, "claude-test-model");
    assert_eq!(status, 200, "invoke: {second}");
    assert_eq!(second["member_id"], "test-token-b", "{second}");
    assert_eq!(
        claude.stub.credentials_seen(),
        vec![
            hosted.token_a.clone(),
            hosted.token_b.clone(),
            hosted.token_b.clone()
        ]
    );
    let log = hosted.log();
    assert!(
        log.contains("provider_limited status=429 error_type=rate_limit_error"),
        "{log}"
    );
    assert!(
        !log.contains("marker-"),
        "the gateway log holds a token: {log}"
    );
}

/// The provider's `429` with `Retry-After: 30` for both members: one retry, then `429`
/// `limit_exceeded` with `held_until` from the pool and `Retry-After: 30`, counted in the `throttled`
/// class with two attempts. The next invocation is held by the pool and calls no provider.
#[test]
fn a_429_on_the_retry_answers_limit_exceeded_with_retry_after() {
    let (token_a, token_b) = (marker("a"), marker("b"));
    let claude = Provider::start_with(Stub::limiting(&[&token_a, &token_b]).retry_after(30));
    let hosted = TwoMembers::start(&claude, token_a, token_b);
    let gateway = hosted.gateway.url();
    let pool = hosted.pool.url();

    let before = epoch();
    let (status, retry_after, limited) = invoke_answer(&gateway, "claude-test-model");
    let after = epoch();
    assert_eq!(status, 429, "invoke: {limited}");
    assert_eq!(limited["refusal"], "limit_exceeded", "{limited}");
    assert_within(&limited["held_until"], before + 30, after + 30);
    assert_eq!(retry_after.as_deref(), Some("30"), "{limited}");
    for id in ["test-token-a", "test-token-b"] {
        let row = member_row(&pool, id);
        assert_eq!(
            (&row["live"], &row["remaining"]),
            (&json!(0), &json!(0)),
            "{row}"
        );
        assert_within(&row["resets_at"], before + 30, after + 30);
    }

    let (status, stats) = get(&gateway, "/stats");
    assert_eq!(status, 200, "stats: {stats}");
    assert_eq!(
        stats["by_route"]["hosted"],
        json!({"success": 0, "client_error": 0, "throttled": 1, "server_error": 0}),
        "{stats}"
    );
    assert_eq!(stats["recent"][0]["attempts"], 2, "{stats}");

    let (status, _, held) = invoke_answer(&gateway, "claude-test-model");
    assert_eq!(status, 429, "invoke: {held}");
    assert_eq!(held["refusal"], "limit_exceeded", "{held}");
    assert_eq!(held["held_until"], limited["held_until"], "{held}");
    assert_eq!(
        claude.stub.credentials_seen(),
        vec![hosted.token_a.clone(), hosted.token_b.clone()],
        "the held invocation calls no provider"
    );
}

/// A pool or gateway whose providers file does not read does not start: the message names the
/// file and the entry.
#[test]
fn a_providers_file_that_does_not_read_stops_the_start() {
    let dir = TempDir::new();
    let providers = dir.path().join("providers.json");
    std::fs::write(
        &providers,
        r#"[{"name": "claude", "adapter": "nope", "contributes": ["credentials"]}]"#,
    )
    .expect("the providers file writes");
    let file = providers.display().to_string();
    let upstreams = [
        "--pool",
        "http://127.0.0.1:9",
        "--provider",
        "http://127.0.0.1:9",
    ];
    for (binary, more) in [(POOL, &[][..]), (GATEWAY, &upstreams[..])] {
        let output = std::process::Command::new(binary)
            .args(["--listen", "127.0.0.1:0", "--providers", &file])
            .args(more)
            .output()
            .expect("the program runs");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success(), "{binary} started: {stderr}");
        assert!(stderr.contains("providers.json"), "{binary}: {stderr}");
        assert!(
            stderr.contains("providers[0].adapter"),
            "{binary}: {stderr}"
        );
    }
}
