//! The Claude adapter of the provider registry (`story:provider-claude-adapter`,
//! `docs/provider-registry.md`): an entry of adapter `claude` contributes `credentials` (each
//! secret its settings name is a member of the credential pool, with its model and cap),
//! `offerings` (the hosted API's models as `model_endpoint` offerings) or both, and refuses
//! `machines` by name.
//!
//! No test reaches a network outside loopback. Where the hosted API is called, its address is a
//! stub of this test process on `127.0.0.1` that answers a body written by hand to the documented
//! shape of `GET /v1/models`; no request went to the hosted API to make it. The secret values are
//! markers made in the test.

use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{json, Value};
use weft_bin::providers::{Providers, PATH};
use weft_platform::providers::{parse_config, PlainHttp, Secret, SecretSource};
use weft_server::http::Request;
use weft_testkit::{http_json, TempDir};

const OPERATOR: &str = "weft.actors.ClusterOperator";

/// A secret source that holds named values in memory.
struct MemorySecrets(Vec<(String, String)>);

impl SecretSource for MemorySecrets {
    fn resolve(&self, name: &str) -> Option<Secret> {
        self.0
            .iter()
            .find(|(held, _)| held == name)
            .map(|(_, value)| Secret::new(value.clone()))
    }
}

/// A marker value made in this test run: never in an answer.
fn marker(label: &str) -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());
    format!("marker-{label}-{nanos:x}")
}

/// A claude entry contributing `contributes`, with two members, and `extra` merged in.
fn claude_entry(contributes: &[&str], extra: &Value) -> Value {
    let mut entry = json!({
        "name": "claude",
        "adapter": "claude",
        "contributes": contributes,
        "settings": {
            "members": [
                {"secret": "claude-token-a", "model": "claude-sonnet-4-5", "cap": 4},
                {"secret": "claude-token-b", "model": "claude-opus-4-1", "cap": 2},
            ],
        },
    });
    if let (Some(entry), Some(extra)) = (entry.as_object_mut(), extra.as_object()) {
        for (key, value) in extra {
            if key == "settings" {
                for (setting, value) in value.as_object().into_iter().flatten() {
                    entry["settings"][setting] = value.clone();
                }
            } else {
                entry.insert(key.clone(), value.clone());
            }
        }
    }
    entry
}

fn providers(entries: &Value, secrets: Vec<(String, String)>) -> Providers {
    let configs = parse_config(&entries.to_string()).expect("the config parses");
    Providers::new(
        configs,
        Arc::new(MemorySecrets(secrets)),
        Arc::new(PlainHttp::new(Duration::from_secs(5))),
    )
}

/// `GET /weft/providers` as the cluster operator; fails when the answer carries any of `values`.
fn read_route(providers: &Providers, values: &[&str]) -> Value {
    let request = Request {
        method: "GET".to_owned(),
        path: PATH.to_owned(),
        headers: vec![(
            "x-weft-caller".to_owned(),
            json!({"actor": OPERATOR, "caller": {}}).to_string(),
        )],
        ..Request::default()
    };
    let answer = providers.answer(&request, true);
    assert_eq!(answer.status, 200, "{}", answer.body);
    for value in values {
        assert!(
            !answer.body.contains(value),
            "the answer carries a secret value"
        );
    }
    serde_json::from_str(&answer.body).expect("the answer is JSON")
}

fn row<'a>(body: &'a Value, name: &str) -> &'a Value {
    body["rows"]
        .as_array()
        .and_then(|rows| rows.iter().find(|row| row["name"] == json!(name)))
        .unwrap_or_else(|| panic!("no row {name} in {body}"))
}

/// The members of a row, as `(member_id, state, reason)`.
fn members(row: &Value) -> Vec<(String, String, Value)> {
    row["members"]
        .as_array()
        .unwrap_or_else(|| panic!("no members in {row}"))
        .iter()
        .map(|member| {
            (
                member["member_id"].as_str().unwrap_or_default().to_owned(),
                member["state"].as_str().unwrap_or_default().to_owned(),
                member["reason"].clone(),
            )
        })
        .collect()
}

/// The control host binary started with `--providers <config>`; returns it with its stdout
/// reader's first line read, or the output of a run that ended before it listened.
fn start_host(dir: &TempDir, config: &std::path::Path) -> std::process::Child {
    Command::new(weft_testkit::control_host_binary())
        .arg("--state")
        .arg(dir.path().join("state.db"))
        .args(["--placement", weft_testkit::PLACEMENT, "--port", "0"])
        .arg("--providers")
        .arg(config)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the control host starts")
}

/// Acceptance 1: a registry file with a claude entry contributing credentials, with no secret in
/// the source, answers the provider and its two members `secret-missing` in `GET
/// /weft/providers` of a started control host.
#[test]
fn a_claude_entry_contributing_credentials_without_secrets_answers_provider_and_members_secret_missing(
) {
    let dir = TempDir::new();
    let config = dir.path().join("providers.yaml");
    std::fs::write(
        &config,
        "- name: claude\n  adapter: claude\n  contributes: [credentials]\n  settings:\n    members:\n      - {secret: claude-token-a, model: claude-sonnet-4-5, cap: 4}\n      - {secret: claude-token-b, model: claude-sonnet-4-5, cap: 4}\n",
    )
    .expect("the config writes");
    let mut child = start_host(&dir, &config);
    let mut line = String::new();
    BufReader::new(child.stdout.take().expect("stdout is piped"))
        .read_line(&mut line)
        .expect("stdout reads");
    let address: std::net::SocketAddr = match line
        .strip_prefix("listening ")
        .and_then(|rest| rest.split_whitespace().next())
        .and_then(|address| address.parse().ok())
    {
        Some(address) => address,
        None => {
            let _ = child.kill();
            let output = child.wait_with_output().expect("the binary ends");
            panic!(
                "no listening line ({line:?}): {}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
    };
    let caller = json!({"actor": OPERATOR, "caller": {}}).to_string();
    let start = std::time::Instant::now();
    let body = loop {
        let answer = http_json::request(
            &format!("http://{address}"),
            "GET",
            PATH,
            &[("X-Weft-Caller", caller.as_str())],
            b"",
            Duration::from_secs(10),
        )
        .expect("the host answers");
        let text = String::from_utf8_lossy(&answer.body).into_owned();
        assert_eq!(answer.status, 200, "{text}");
        let body: Value = serde_json::from_str(&text).expect("JSON");
        if row(&body, "claude")["reason"] != json!("unchecked") {
            break body;
        }
        assert!(start.elapsed() < Duration::from_secs(10), "{body}");
        std::thread::sleep(Duration::from_millis(50));
    };
    let _ = child.kill();
    let _ = child.wait();
    let claude = row(&body, "claude");
    assert_eq!(claude["state"], json!("Registered"), "{claude}");
    assert_eq!(claude["reason"], json!("secret-missing"), "{claude}");
    assert_eq!(claude["adapter"], json!("claude"));
    assert_eq!(claude["contributes"], json!(["credentials"]));
    assert_eq!(
        members(claude),
        vec![
            (
                "claude-token-a".to_owned(),
                "Registered".to_owned(),
                json!("secret-missing")
            ),
            (
                "claude-token-b".to_owned(),
                "Registered".to_owned(),
                json!("secret-missing")
            ),
        ],
        "{claude}"
    );
    assert_eq!(claude["members"][0]["model"], json!("claude-sonnet-4-5"));
    assert_eq!(claude["members"][0]["cap"], json!(4));
    assert_eq!(claude["members"][0]["secret"], json!("claude-token-a"));
}

/// Acceptance 2: a claude entry contributing machines is refused at start (exit 2), and the
/// message names the contribution.
#[test]
fn a_claude_entry_contributing_machines_is_refused_at_start_naming_the_contribution() {
    let dir = TempDir::new();
    let config = dir.path().join("providers.json");
    std::fs::write(
        &config,
        json!([claude_entry(&["credentials", "machines"], &json!({}))]).to_string(),
    )
    .expect("the config writes");
    let output = start_host(&dir, &config)
        .wait_with_output()
        .expect("the binary runs");
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("--providers")
            && stderr.contains("contributes")
            && stderr.contains("machines")
            && stderr.contains("claude"),
        "{stderr}"
    );
    assert!(output.stdout.is_empty(), "it never listened");
}

/// Outcome 2 and 3: once both member secrets resolve, the members are Ready and the provider is
/// Ready without a call (credentials need no check of the hosted API); a member whose secret is
/// missing stays `secret-missing`, and so does the provider.
#[test]
fn claude_credentials_members_follow_their_own_secrets() {
    let value_a = marker("a");
    let value_b = marker("b");
    let entries = json!([claude_entry(&["credentials"], &json!({}))]);

    let one = providers(
        &entries,
        vec![("claude-token-a".to_owned(), value_a.clone())],
    );
    one.refresh();
    let body = read_route(&one, &[&value_a]);
    let claude = row(&body, "claude");
    assert_eq!(claude["reason"], json!("secret-missing"), "{claude}");
    assert_eq!(
        members(claude),
        vec![
            ("claude-token-a".to_owned(), "Ready".to_owned(), Value::Null),
            (
                "claude-token-b".to_owned(),
                "Registered".to_owned(),
                json!("secret-missing")
            ),
        ]
    );

    let both = providers(
        &entries,
        vec![
            ("claude-token-a".to_owned(), value_a.clone()),
            ("claude-token-b".to_owned(), value_b.clone()),
        ],
    );
    both.refresh();
    let body = read_route(&both, &[&value_a, &value_b]);
    let claude = row(&body, "claude");
    assert_eq!(claude["state"], json!("Ready"), "{claude}");
    assert_eq!(claude["reason"], Value::Null, "{claude}");
    assert!(members(claude)
        .iter()
        .all(|(_, state, reason)| state == "Ready" && reason.is_null()));
}

/// The hosted API stub: `GET /v1/models` with `x-api-key: <key>` answers the models; any other
/// key `401`. Records the paths it was sent.
fn models_stub(key: String) -> (String, Arc<Mutex<Vec<String>>>) {
    let paths = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&paths);
    let address = http_json::serve("127.0.0.1:0", move |request| {
        seen.lock()
            .expect("the record locks")
            .push(format!("{} {}", request.method, request.path));
        if request.header("x-api-key") != Some(key.as_str())
            || request.header("anthropic-version").is_none()
        {
            return http_json::Response::json(
                401,
                &json!({"type": "error", "error": {"type": "authentication_error", "message": "invalid x-api-key"}}),
            );
        }
        if request.method != "GET" || request.path != "/v1/models" {
            return http_json::Response::json(404, &json!({"type": "error"}));
        }
        http_json::Response::json(
            200,
            &json!({
                "data": [
                    {"type": "model", "id": "claude-sonnet-4-5", "display_name": "Claude Sonnet 4.5", "created_at": "2025-09-29T00:00:00Z"},
                    {"type": "model", "id": "claude-opus-4-1", "display_name": "Claude Opus 4.1", "created_at": "2025-08-05T00:00:00Z"},
                ],
                "has_more": false,
                "first_id": "claude-sonnet-4-5",
                "last_id": "claude-opus-4-1",
            }),
        )
    })
    .expect("the stub listens");
    (format!("http://{address}"), paths)
}

/// Outcome 2, offerings: with the API key resolved and a passing check, the hosted API's models
/// are listed as `model_endpoint` offerings; a refused key makes the provider Failing,
/// `credential-refused`.
#[test]
fn claude_offerings_list_the_hosted_models_as_model_endpoints() {
    let key = marker("key");
    let (base_url, paths) = models_stub(key.clone());
    let entry = json!({
        "name": "claude-api",
        "adapter": "claude",
        "contributes": ["offerings"],
        "secret": "claude-api-key",
        "settings": {"base_url": base_url},
    });
    let ready = providers(
        &json!([entry]),
        vec![("claude-api-key".to_owned(), key.clone())],
    );
    ready.refresh();
    let body = read_route(&ready, &[&key]);
    let claude = row(&body, "claude-api");
    assert_eq!(claude["state"], json!("Ready"), "{claude}");
    assert_eq!(
        claude["offerings"],
        json!([
            {"contract": "model_endpoint", "id": "claude-sonnet-4-5", "name": "Claude Sonnet 4.5"},
            {"contract": "model_endpoint", "id": "claude-opus-4-1", "name": "Claude Opus 4.1"},
        ]),
        "{claude}"
    );
    assert_eq!(
        *paths.lock().expect("the record locks"),
        vec!["GET /v1/models".to_owned()]
    );

    let refused = providers(
        &json!([entry]),
        vec![("claude-api-key".to_owned(), marker("wrong"))],
    );
    refused.refresh();
    let body = read_route(&refused, &[&key]);
    let claude = row(&body, "claude-api");
    assert_eq!(claude["state"], json!("Failing"), "{claude}");
    assert_eq!(claude["reason"], json!("credential-refused"), "{claude}");
    assert_eq!(claude["offerings"], json!([]));
}

/// The config of a claude entry: what it contributes and its settings are checked at parse, each
/// refusal naming its field.
/// `story:claude-member-secrets` outcome 2: a member may name an account instead of a secret
/// (`{account, models, cap}`); its secret is `claude-<account>`, its member ids
/// `claude-<account>.<model>`, and the secret is one the provider manages
/// ([`weft_platform::providers::ProviderConfig::managed_secrets`]). A member that names `secret`
/// keeps working and is managed by no provider. The labels are made up.
#[test]
fn a_member_named_by_account_has_the_managed_secret_claude_account() {
    let parsed = parse_config(
        &json!([claude_entry(
            &["credentials"],
            &json!({"settings": {"members": [
                {"account": "acct0", "models": ["claude-opus-5-5", "claude-haiku-5-5"], "cap": 2},
                {"secret": "claude-token-b", "model": "claude-opus-5-5", "cap": 1},
            ]}})
        )])
        .to_string(),
    )
    .expect("a member named by account parses");
    let members: Vec<(String, String, String, Option<String>)> = parsed[0]
        .members()
        .into_iter()
        .map(|member| {
            (
                member.member_id,
                member.secret,
                member.model,
                member.account,
            )
        })
        .collect();
    let owned = |id: &str, secret: &str, model: &str, account: Option<&str>| {
        (
            id.to_owned(),
            secret.to_owned(),
            model.to_owned(),
            account.map(str::to_owned),
        )
    };
    assert_eq!(
        members,
        vec![
            owned(
                "claude-acct0.claude-opus-5-5",
                "claude-acct0",
                "claude-opus-5-5",
                Some("acct0")
            ),
            owned(
                "claude-acct0.claude-haiku-5-5",
                "claude-acct0",
                "claude-haiku-5-5",
                Some("acct0")
            ),
            owned("claude-token-b", "claude-token-b", "claude-opus-5-5", None),
        ]
    );
    assert_eq!(parsed[0].managed_secrets(), vec!["claude-acct0".to_owned()]);
    assert_eq!(
        parsed[0].secret_names(),
        vec!["claude-acct0".to_owned(), "claude-token-b".to_owned()]
    );

    // The route names the member's account beside its secret, and whether the provider manages it.
    let shown = read_route(&providers(&json!(parsed_entries(&parsed)), Vec::new()), &[]);
    let row = row(&shown, "claude");
    assert_eq!(row["members"][0]["account"], json!("acct0"), "{row}");
    assert_eq!(row["members"][0]["managed"], json!(true), "{row}");
    assert_eq!(row["members"][2]["account"], Value::Null, "{row}");
    assert_eq!(row["members"][2]["managed"], json!(false), "{row}");
}

/// The entries of `parsed` as JSON again, for [`providers`].
fn parsed_entries(parsed: &[weft_platform::providers::ProviderConfig]) -> Vec<Value> {
    parsed
        .iter()
        .map(|config| {
            json!({
                "name": config.name,
                "adapter": config.adapter,
                "contributes": config.contributes.iter().map(|c| c.name()).collect::<Vec<_>>(),
                "secret": config.secret,
                "settings": config.settings,
            })
        })
        .collect()
}

#[test]
fn a_claude_entry_is_checked_at_parse() {
    let parsed = parse_config(
        &json!([claude_entry(
            &["credentials", "offerings"],
            &json!({"secret": "claude-api-key"})
        )])
        .to_string(),
    )
    .expect("credentials and offerings parse");
    assert_eq!(parsed[0].adapter, "claude");

    for (entry, field, words) in [
        (
            claude_entry(&["machines"], &json!({})),
            "contributes",
            vec!["machines", "claude"],
        ),
        (
            claude_entry(&["offerings"], &json!({})),
            "secret",
            vec!["offerings"],
        ),
        (
            json!({"name": "c", "adapter": "claude", "contributes": ["credentials"]}),
            "settings.members",
            vec!["credentials"],
        ),
        (
            claude_entry(
                &["credentials"],
                &json!({"settings": {"members": [{"secret": "a", "model": "m"}]}}),
            ),
            "settings.members[0].cap",
            vec![],
        ),
        (
            claude_entry(
                &["credentials"],
                &json!({"settings": {"members": [{"secret": "a", "model": "m", "cap": 1}, {"secret": "a", "model": "n", "cap": 1}]}}),
            ),
            "settings.members[1].secret",
            vec!["twice"],
        ),
        (
            claude_entry(&["credentials"], &json!({"settings": {"region": "eu"}})),
            "settings.region",
            vec![],
        ),
        (
            claude_entry(
                &["credentials"],
                &json!({"settings": {"cli": "", "members": [{"secret": "a", "model": "m", "cap": 1}]}}),
            ),
            "settings.cli",
            vec![],
        ),
        (
            claude_entry(
                &["credentials"],
                &json!({"settings": {"members": [{"secret": "a", "model": "m", "models": ["n"], "cap": 1}]}}),
            ),
            "settings.members[0].models",
            vec!["not both"],
        ),
        (
            claude_entry(
                &["credentials"],
                &json!({"settings": {"members": [{"secret": "a", "models": [], "cap": 1}]}}),
            ),
            "settings.members[0].models",
            vec!["non-empty"],
        ),
        (
            claude_entry(
                &["credentials"],
                &json!({"settings": {"members": [{"secret": "a", "models": ["m", "m"], "cap": 1}]}}),
            ),
            "settings.members[0].models[1]",
            vec!["twice"],
        ),
        (
            claude_entry(
                &["credentials"],
                &json!({"settings": {"members": [{"secret": "a", "account": "acct0", "model": "m", "cap": 1}]}}),
            ),
            "settings.members[0].account",
            vec!["either secret or account"],
        ),
        (
            claude_entry(
                &["credentials"],
                &json!({"settings": {"members": [{"model": "m", "cap": 1}]}}),
            ),
            "settings.members[0].secret",
            vec!["secret or account"],
        ),
        (
            claude_entry(
                &["credentials"],
                &json!({"settings": {"members": [{"account": "Acct_0", "model": "m", "cap": 1}]}}),
            ),
            "settings.members[0].account",
            vec!["DNS label"],
        ),
        (
            claude_entry(
                &["credentials"],
                &json!({"settings": {"members": [{"account": "-acct", "model": "m", "cap": 1}]}}),
            ),
            "settings.members[0].account",
            vec!["DNS label"],
        ),
        (
            claude_entry(
                &["credentials"],
                &json!({"settings": {"members": [{"account": "a".repeat(57), "model": "m", "cap": 1}]}}),
            ),
            "settings.members[0].account",
            vec!["DNS label"],
        ),
        (
            claude_entry(
                &["credentials"],
                &json!({"settings": {"members": [{"account": "acct0", "model": "m", "cap": 1}, {"secret": "claude-acct0", "model": "n", "cap": 1}]}}),
            ),
            "settings.members[1].secret",
            vec!["twice"],
        ),
        (
            json!({"name": "r", "adapter": "runpod", "contributes": ["credentials"], "secret": "s"}),
            "contributes",
            vec!["credentials", "runpod"],
        ),
    ] {
        let refused = parse_config(&json!([entry]).to_string()).expect_err(&entry.to_string());
        assert_eq!(refused.field, field, "{entry}: {refused}");
        let message = refused.to_string();
        for word in words {
            assert!(message.contains(word), "{message} names no {word}");
        }
    }
}
