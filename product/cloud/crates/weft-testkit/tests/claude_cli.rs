//! `story:claude-provider-via-cli`: the gateway calls a member of a claude provider by running the
//! Claude Code CLI headless (`claude -p`), the member's token in the CLI's variable
//! `CLAUDE_CODE_OAUTH_TOKEN`, the prompt on standard input, the model flag, JSON output, no tools,
//! no session persistence, no MCP servers and no setting sources, in an empty working directory of
//! its own; it reads the answer text and the token counts from the JSON. The CLI's error maps to
//! the gateway's answers: a refused credential to `Rejected`, a limit to `RecordLimit` and one
//! retry, anything else to `provider_failed`. A member may list several models; each is a member
//! of the pool, and `/models` lists each.
//!
//! The CLI is a stand-in ([`StandIn`]): a POSIX sh script this test writes, which records its
//! arguments, the names of its environment variables (never a value), its standard input and its
//! working directory, and answers in the shape of `claude -p --output-format json`. The real CLI
//! is never run, and no request leaves loopback.

use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use weft_platform::providers::parse_config;
use weft_testkit::TempDir;

use crate::model_gateway_host::{get, post, Program, GATEWAY, POOL};
use crate::provider_members::{assert_within, epoch, invoke_answer, marker, member, member_row};

/// What the stand-in answers to a token.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Says {
    /// The CLI's result: the text `stand-in answer`, 11 input and 7 output tokens, exit 0.
    Answer,
    /// The CLI's error after the API's `429` (`rate_limit_error`), exit 1.
    Limited,
    /// The CLI's error after the API's `401` (`authentication_error`), exit 1.
    Rejected,
    /// No JSON: a line on standard error, exit 2.
    Broken,
    /// Answers after 10 s.
    Slow,
}

const ANSWER: &str = r#"{"type":"result","subtype":"success","is_error":false,"duration_ms":12,"duration_api_ms":10,"num_turns":1,"result":"stand-in answer","session_id":"5a1d0c4e-0000-4000-8000-000000000001","total_cost_usd":0,"usage":{"input_tokens":11,"cache_creation_input_tokens":0,"cache_read_input_tokens":0,"output_tokens":7,"service_tier":"standard"},"permission_denials":[]}"#;
const LIMITED: &str = r#"{"type":"result","subtype":"success","is_error":true,"api_error_status":429,"api_error_type":"rate_limit_error","duration_ms":12,"num_turns":1,"result":"API Error: 429 rate limited stand-in-secret-text","session_id":"5a1d0c4e-0000-4000-8000-000000000002","usage":{"input_tokens":0,"output_tokens":0}}"#;
const REJECTED: &str = r#"{"type":"result","subtype":"success","is_error":true,"api_error_status":401,"api_error_type":"authentication_error","duration_ms":12,"num_turns":1,"result":"Failed to authenticate. API Error: 401 Invalid bearer token stand-in-secret-text","session_id":"5a1d0c4e-0000-4000-8000-000000000003","usage":{"input_tokens":0,"output_tokens":0}}"#;

impl Says {
    fn script(self) -> String {
        match self {
            Self::Answer => format!("printf '%s\\n' '{ANSWER}'; exit 0"),
            Self::Limited => format!("printf '%s\\n' '{LIMITED}'; exit 1"),
            Self::Rejected => format!("printf '%s\\n' '{REJECTED}'; exit 1"),
            Self::Broken => "echo 'stand-in-secret-text broke' >&2; exit 2".to_string(),
            Self::Slow => "exec sleep 10".to_string(),
        }
    }
}

/// One run of the stand-in, as it recorded it.
#[derive(Debug, Clone)]
pub(crate) struct Call {
    pub argv: Vec<String>,
    /// The names of its environment variables, sorted.
    pub env: Vec<String>,
    pub stdin: String,
    /// The label of the token it got in `CLAUDE_CODE_OAUTH_TOKEN`, `none` for another or none.
    pub token: String,
    /// The entries of its working directory at its start.
    pub entries: usize,
    pub cwd: String,
    pub home: String,
}

/// The stand-in `claude` in a directory of its own, and the directory of its records.
pub(crate) struct StandIn {
    bin: PathBuf,
    calls: PathBuf,
}

impl StandIn {
    /// A stand-in under `dir` that answers each token of `tokens` (`label`, token, answer) as it
    /// says, and any other token as [`Says::Rejected`].
    pub(crate) fn new(dir: &Path, tokens: &[(&str, &str, Says)]) -> Self {
        let bin = dir.join("stand-in-bin");
        let calls = dir.join("stand-in-calls");
        std::fs::create_dir_all(&bin).expect("the stand-in's directory");
        std::fs::create_dir_all(&calls).expect("the records' directory");
        let mut cases = String::new();
        for (label, token, says) in tokens {
            cases.push_str(&format!(
                "  '{token}') echo {label} > \"$call/token\"; {} ;;\n",
                says.script()
            ));
        }
        let script = format!(
            "#!/bin/sh\n\
             calls='{calls}'\n\
             i=0\n\
             while ! mkdir \"$calls/$i\" 2> /dev/null; do i=$((i + 1)); done\n\
             call=$calls/$i\n\
             printf '%s\\n' \"$@\" > \"$call/argv\"\n\
             env | sed -n 's/^\\([A-Za-z_][A-Za-z0-9_]*\\)=.*/\\1/p' | sort > \"$call/env\"\n\
             ls -A | wc -l | tr -d ' ' > \"$call/entries\"\n\
             pwd -P > \"$call/cwd\"\n\
             (cd \"$HOME\" 2> /dev/null && pwd -P) > \"$call/home\"\n\
             cat > \"$call/stdin\"\n\
             case ${{CLAUDE_CODE_OAUTH_TOKEN-}} in\n\
             {cases}\
               *) echo none > \"$call/token\"; {} ;;\n\
             esac\n",
            Says::Rejected.script(),
            calls = calls.display(),
        );
        let program = bin.join("claude");
        std::fs::write(&program, script).expect("the stand-in writes");
        let mut permissions = std::fs::metadata(&program)
            .expect("the stand-in's metadata")
            .permissions();
        std::os::unix::fs::PermissionsExt::set_mode(&mut permissions, 0o755);
        std::fs::set_permissions(&program, permissions).expect("the stand-in is executable");
        Self { bin, calls }
    }

    /// The stand-in's path, for `settings.cli`.
    pub(crate) fn program(&self) -> String {
        self.bin.join("claude").display().to_string()
    }

    /// A `PATH` whose first directory holds the stand-in as `claude`, then the system's tools
    /// (and not the directory a real CLI is installed in).
    pub(crate) fn path(&self) -> String {
        format!("{}:/usr/bin:/bin", self.bin.display())
    }

    /// Its runs, in order.
    pub(crate) fn calls(&self) -> Vec<Call> {
        let mut calls = Vec::new();
        for i in 0.. {
            let call = self.calls.join(i.to_string());
            if !call.is_dir() {
                break;
            }
            let read = |name: &str| std::fs::read_to_string(call.join(name)).unwrap_or_default();
            calls.push(Call {
                argv: read("argv").lines().map(str::to_string).collect(),
                env: read("env").lines().map(str::to_string).collect(),
                stdin: read("stdin"),
                token: read("token").trim().to_string(),
                entries: read("entries").trim().parse().unwrap_or(usize::MAX),
                cwd: read("cwd").trim().to_string(),
                home: read("home").trim().to_string(),
            });
        }
        calls
    }
}

/// The arguments the gateway runs the CLI with, for the model `model`.
fn cli_args(model: &str) -> Vec<String> {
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
    .map(str::to_string)
    .to_vec()
}

fn words(words: &[&str]) -> Vec<String> {
    words.iter().map(|word| word.to_string()).collect()
}

/// A pool and a gateway over the claude provider of `settings` (`base_url` a closed loopback
/// port, so no call leaves this machine) with the pool members `members`.
struct CliHost {
    dir: TempDir,
    pool: Program,
    gateway: Program,
}

impl CliHost {
    fn start(
        dir: TempDir,
        settings: &Value,
        members: &Value,
        envs: &[(&str, &str)],
        gateway_args: &[&str],
    ) -> Self {
        let mut settings = settings.clone();
        settings["base_url"] = json!("http://127.0.0.1:9");
        let providers = dir.path().join("providers.json");
        let file = json!([{"name": "claude", "adapter": "claude", "contributes": ["credentials"], "settings": settings}]);
        std::fs::write(&providers, file.to_string()).expect("the providers file writes");
        let members_file = dir.path().join("members.json");
        std::fs::write(&members_file, members.to_string()).expect("the members file writes");
        let providers = providers.display().to_string();
        let pool = Program::start(
            POOL,
            &words(&[
                "--listen",
                "127.0.0.1:0",
                "--members",
                &members_file.display().to_string(),
                "--providers",
                &providers,
            ]),
            &[],
            dir.path().join("pool.log"),
        );
        let pool_url = pool.url();
        let mut args = words(&[
            "--listen",
            "127.0.0.1:0",
            "--pool",
            &pool_url,
            "--provider",
            "http://127.0.0.1:9",
            "--providers",
            &providers,
        ]);
        args.extend(gateway_args.iter().map(|word| word.to_string()));
        let gateway = Program::start(GATEWAY, &args, envs, dir.path().join("gateway.log"));
        Self { dir, pool, gateway }
    }

    fn log(&self) -> String {
        std::fs::read_to_string(self.dir.path().join("gateway.log")).expect("the gateway log reads")
    }
}

/// Acceptance 1: the stand-in `claude` on the gateway's `PATH` (no `settings.cli`) is run with
/// the member's token in `CLAUDE_CODE_OAUTH_TOKEN`, the model flag, no tool, no MCP server, no
/// setting source and no system prompt, the input on standard input, in an empty directory of its
/// own that is its `HOME` too and is gone after the call; it sees neither `ANTHROPIC_API_KEY` nor
/// another member's variable. The gateway answers `200` with the result text and the token counts,
/// and logs neither the token nor the output.
#[test]
fn the_claude_provider_runs_the_cli_with_the_members_token_and_model() {
    let dir = TempDir::new();
    let token_a = marker("a");
    let standin = StandIn::new(dir.path(), &[("a", &token_a, Says::Answer)]);
    let settings =
        json!({"members": [{"secret": "test-token-a", "model": "claude-sonnet-5-5", "cap": 4}]});
    let members = json!([member(
        "test-token-a",
        "test-token-a",
        "claude-sonnet-5-5",
        Some("claude")
    )]);
    let api_key = marker("api-key");
    let token_b = marker("b");
    let path = standin.path();
    let host = CliHost::start(
        dir,
        &settings,
        &members,
        &[
            ("PATH", &path),
            ("TEST_TOKEN_A", &token_a),
            ("TEST_TOKEN_B", &token_b),
            ("ANTHROPIC_API_KEY", &api_key),
            ("ANTHROPIC_AUTH_TOKEN", &api_key),
        ],
        &[],
    );
    let gateway = host.gateway.url();

    let (status, answer) = post(
        &gateway,
        "/invoke",
        &json!({"model": "claude-sonnet-5-5", "version": "latest", "input": "hello there"}),
    );
    assert_eq!(status, 200, "invoke: {answer}");
    assert_eq!(
        (
            &answer["output"],
            &answer["input_tokens"],
            &answer["output_tokens"],
            &answer["member_id"]
        ),
        (
            &json!("stand-in answer"),
            &json!(11),
            &json!(7),
            &json!("test-token-a")
        ),
        "{answer}"
    );
    // A list of messages: the text of its messages is the prompt.
    let (status, answer) = post(
        &gateway,
        "/invoke",
        &json!({"model": "claude-sonnet-5-5", "version": "latest",
            "messages": [{"role": "user", "content": [{"type": "text", "text": "second"}]}]}),
    );
    assert_eq!(status, 200, "invoke: {answer}");

    let calls = standin.calls();
    assert_eq!(calls.len(), 2, "{calls:?}");
    let first = &calls[0];
    assert_eq!(first.argv, cli_args("claude-sonnet-5-5"));
    assert_eq!(first.token, "a", "{first:?}");
    assert_eq!(first.stdin, "hello there");
    assert_eq!(calls[1].stdin, "second");
    assert!(
        first.env.contains(&"CLAUDE_CODE_OAUTH_TOKEN".to_string()),
        "{:?}",
        first.env
    );
    for name in [
        "ANTHROPIC_API_KEY",
        "ANTHROPIC_AUTH_TOKEN",
        "TEST_TOKEN_A",
        "TEST_TOKEN_B",
    ] {
        assert!(
            !first.env.contains(&name.to_string()),
            "the CLI saw {name}: {:?}",
            first.env
        );
    }
    for flag in ["--system-prompt", "--append-system-prompt", "--mcp-config"] {
        assert!(!first.argv.iter().any(|word| word.starts_with(flag)));
    }
    assert_eq!(first.entries, 0, "the working directory was not empty");
    assert_eq!(first.home, first.cwd, "HOME is not the working directory");
    assert_ne!(first.cwd, calls[1].cwd, "two calls shared a directory");
    let here = std::env::current_dir().expect("the test's directory");
    assert_ne!(Path::new(&first.cwd), here.as_path());
    assert!(
        !Path::new(&first.cwd).exists(),
        "{} is left after the call",
        first.cwd
    );

    let row = member_row(&host.pool.url(), "test-token-a");
    assert_eq!(
        (&row["live"], &row["remaining"]),
        (&json!(0), &json!(100_000 - 36)),
        "{row}"
    );
    let log = host.log();
    assert!(
        !log.contains("marker-"),
        "the gateway log holds a token: {log}"
    );
    assert!(
        !log.contains("stand-in answer"),
        "the log holds the output: {log}"
    );
}

/// Acceptance 2, the limit: the CLI's error after a `429` for the first member bound records its
/// limit (`RecordLimit`, `remaining` 0, `resets_at` 60 s on: the CLI gives no `Retry-After`), ends
/// its session with nothing spent and retries once on the other member, whose answer is the
/// client's. The log names the error's type, never its text or a token.
#[test]
fn a_cli_rate_limit_records_the_limit_and_retries_on_another_member() {
    let dir = TempDir::new();
    let (token_a, token_b) = (marker("a"), marker("b"));
    let standin = StandIn::new(
        dir.path(),
        &[
            ("a", &token_a, Says::Limited),
            ("b", &token_b, Says::Answer),
        ],
    );
    let settings = json!({"cli": standin.program(), "members": [
        {"secret": "test-token-a", "model": "claude-test-model", "cap": 4},
        {"secret": "test-token-b", "model": "claude-test-model", "cap": 4},
    ]});
    let members = json!([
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
    let host = CliHost::start(
        dir,
        &settings,
        &members,
        &[("TEST_TOKEN_A", &token_a), ("TEST_TOKEN_B", &token_b)],
        &[],
    );
    let gateway = host.gateway.url();
    let pool = host.pool.url();

    let before = epoch();
    let (status, _, answer) = invoke_answer(&gateway, "claude-test-model");
    let after = epoch();
    assert_eq!(status, 200, "invoke: {answer}");
    assert_eq!(answer["member_id"], "test-token-b", "{answer}");
    let a = member_row(&pool, "test-token-a");
    assert_eq!(
        (&a["state"], &a["live"], &a["remaining"]),
        (&json!("Active"), &json!(0), &json!(0)),
        "{a}"
    );
    assert_within(&a["resets_at"], before + 60, after + 60);
    let (_, stats) = get(&gateway, "/stats");
    assert_eq!(stats["recent"][0]["attempts"], 2, "{stats}");
    let tokens: Vec<String> = standin.calls().into_iter().map(|call| call.token).collect();
    assert_eq!(tokens, ["a", "b"]);
    let log = host.log();
    assert!(
        log.contains("provider_limited status=429 error_type=rate_limit_error"),
        "{log}"
    );
    assert!(
        !log.contains("marker-"),
        "the gateway log holds a token: {log}"
    );
    assert!(
        !log.contains("stand-in-secret-text"),
        "the log holds the CLI's text: {log}"
    );
}

/// Acceptance 2, the refused token: the CLI's error after a `401` makes the member `Rejected`
/// (`unauthorized`) and the invocation is bound to the other member.
#[test]
fn a_cli_invalid_token_makes_the_member_rejected() {
    let dir = TempDir::new();
    let (token_a, token_b) = (marker("a"), marker("b"));
    let standin = StandIn::new(
        dir.path(),
        &[
            ("a", &token_a, Says::Rejected),
            ("b", &token_b, Says::Answer),
        ],
    );
    let settings = json!({"cli": standin.program(), "members": [
        {"secret": "test-token-a", "model": "claude-test-model", "cap": 4},
        {"secret": "test-token-b", "model": "claude-test-model", "cap": 4},
    ]});
    let members = json!([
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
    let host = CliHost::start(
        dir,
        &settings,
        &members,
        &[("TEST_TOKEN_A", &token_a), ("TEST_TOKEN_B", &token_b)],
        &[],
    );

    let (status, _, answer) = invoke_answer(&host.gateway.url(), "claude-test-model");
    assert_eq!(status, 200, "invoke: {answer}");
    assert_eq!(answer["member_id"], "test-token-b", "{answer}");
    let a = member_row(&host.pool.url(), "test-token-a");
    assert_eq!(
        (&a["state"], &a["rejected_reason"], &a["live"]),
        (&json!("Rejected"), &json!("unauthorized"), &json!(0)),
        "{a}"
    );
    let log = host.log();
    assert!(
        log.contains("credential_rejected") && log.contains("reason=unauthorized"),
        "{log}"
    );
    assert!(
        !log.contains("marker-"),
        "the gateway log holds a token: {log}"
    );
    assert!(
        !log.contains("stand-in-secret-text"),
        "the log holds the CLI's text: {log}"
    );
}

/// A CLI that prints no JSON answers `502` `provider_failed`, and one that does not end within
/// `--timeout-ms` `504` `timeout`; the member stays `Active` with no live session, and the log
/// holds nothing the CLI printed.
#[test]
fn a_cli_that_fails_or_hangs_answers_provider_failed_or_timeout() {
    let dir = TempDir::new();
    let (token_a, token_b) = (marker("a"), marker("b"));
    let standin = StandIn::new(
        dir.path(),
        &[("a", &token_a, Says::Broken), ("b", &token_b, Says::Slow)],
    );
    let settings = json!({"cli": standin.program(), "members": [
        {"secret": "test-token-a", "model": "claude-broken-model", "cap": 4},
        {"secret": "test-token-b", "model": "claude-slow-model", "cap": 4},
    ]});
    let members = json!([
        member(
            "test-token-a",
            "test-token-a",
            "claude-broken-model",
            Some("claude")
        ),
        member(
            "test-token-b",
            "test-token-b",
            "claude-slow-model",
            Some("claude")
        ),
    ]);
    let host = CliHost::start(
        dir,
        &settings,
        &members,
        &[("TEST_TOKEN_A", &token_a), ("TEST_TOKEN_B", &token_b)],
        &["--timeout-ms", "500"],
    );
    let gateway = host.gateway.url();
    let pool = host.pool.url();

    let (status, _, failed) = invoke_answer(&gateway, "claude-broken-model");
    assert_eq!(
        (status, &failed["error"]),
        (502, &json!("provider_failed")),
        "{failed}"
    );
    let started = std::time::Instant::now();
    let (status, _, slow) = invoke_answer(&gateway, "claude-slow-model");
    assert_eq!(
        (status, &slow["refusal"]),
        (504, &json!("timeout")),
        "{slow}"
    );
    assert!(
        started.elapsed().as_secs() < 5,
        "the timeout took {:?}",
        started.elapsed()
    );
    for id in ["test-token-a", "test-token-b"] {
        let row = member_row(&pool, id);
        assert_eq!(
            (&row["state"], &row["live"]),
            (&json!("Active"), &json!(0)),
            "{row}"
        );
    }
    let log = host.log();
    assert!(log.contains("provider_failed"), "{log}");
    assert!(
        !log.contains("stand-in-secret-text"),
        "the log holds the CLI's text: {log}"
    );
    assert!(
        !log.contains("marker-"),
        "the gateway log holds a token: {log}"
    );
}

/// Acceptance 3: a member of the claude provider that lists the three models is one member of the
/// pool per model (the members the control host's parser reads from `settings.members`), and
/// `/models` lists each as version `latest`; an invocation of one runs the CLI with that model.
#[test]
fn models_lists_the_three_claude_models_of_a_member_that_serves_them() {
    let dir = TempDir::new();
    let token_a = marker("a");
    let standin = StandIn::new(dir.path(), &[("a", &token_a, Says::Answer)]);
    let settings = json!({"cli": standin.program(), "members": [
        {"secret": "test-token-a", "models": ["claude-opus-5-5", "claude-sonnet-5-5", "claude-haiku-5-5"], "cap": 2},
    ]});
    let file = json!([{"name": "claude", "adapter": "claude", "contributes": ["credentials"], "settings": settings}]);
    let parsed = parse_config(&file.to_string()).expect("a member with models parses");
    let rows: Vec<Value> = parsed[0]
        .members()
        .into_iter()
        .map(|m| {
            json!({"member_id": m.member_id, "secret": m.secret, "model": m.model, "cap": m.cap,
                "remaining": 100_000, "resets_at": 0, "provider_id": "claude"})
        })
        .collect();
    let ids: Vec<&str> = rows
        .iter()
        .filter_map(|row| row["member_id"].as_str())
        .collect();
    assert_eq!(
        ids,
        [
            "test-token-a.claude-opus-5-5",
            "test-token-a.claude-sonnet-5-5",
            "test-token-a.claude-haiku-5-5"
        ]
    );
    let host = CliHost::start(
        dir,
        &settings,
        &Value::Array(rows),
        &[("TEST_TOKEN_A", &token_a)],
        &[],
    );
    let gateway = host.gateway.url();

    let (status, models) = get(&gateway, "/models");
    assert_eq!(status, 200, "list_models: {models}");
    assert_eq!(
        models,
        json!({"models": [
            {"name": "claude-haiku-5-5", "version": "latest", "upstream": "hosted"},
            {"name": "claude-opus-5-5", "version": "latest", "upstream": "hosted"},
            {"name": "claude-sonnet-5-5", "version": "latest", "upstream": "hosted"},
        ]})
    );
    let (status, _, answer) = invoke_answer(&gateway, "claude-opus-5-5");
    assert_eq!(status, 200, "invoke: {answer}");
    assert_eq!(
        answer["member_id"], "test-token-a.claude-opus-5-5",
        "{answer}"
    );
    let calls = standin.calls();
    assert_eq!(calls.len(), 1, "{calls:?}");
    assert_eq!(calls[0].argv, cli_args("claude-opus-5-5"));
    assert_eq!(calls[0].token, "a");

    // The committed example of the local weft parses, and each of its claude members serves the
    // three models.
    let example = weft_testkit::repo_root().join("deploy/local/providers.json");
    let text = std::fs::read_to_string(&example).expect("the committed providers file reads");
    let parsed = parse_config(&text).expect("the committed providers file parses");
    let claude = parsed
        .iter()
        .find(|provider| provider.adapter == "claude")
        .expect("the example has a claude provider");
    let members = claude.members();
    let mut secrets: Vec<&str> = members.iter().map(|m| m.secret.as_str()).collect();
    secrets.dedup();
    for secret in secrets {
        let models: Vec<&str> = members
            .iter()
            .filter(|m| m.secret == secret)
            .map(|m| m.model.as_str())
            .collect();
        assert_eq!(
            models,
            ["claude-opus-5-5", "claude-sonnet-5-5", "claude-haiku-5-5"],
            "{secret}"
        );
    }
}
