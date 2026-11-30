//! The provider registry (`story:provider-registry-runpod`, `docs/provider-registry.md`): the
//! control host reads providers from the file `--providers <file>` names, each starts
//! Registered, and moves to Ready only when its secret resolves and its check passes. Runpod is
//! the first adapter.
//!
//! No test reaches a network outside loopback. Where Runpod is called, its address is a stub of
//! this test process on `127.0.0.1` that answers the recorded bodies of `providers/` (the
//! documented shapes of Runpod's GraphQL API, written by hand: no request went to Runpod to make
//! them). A test that names no stub names no secret either, so nothing is called.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use weft_bin::providers::{Providers, PATH};
use weft_platform::providers::{
    parse_config, runpod, NoSecretStore, PlainHttp, Registry, Secret, SecretSource, State,
};
use weft_server::http::Request;
use weft_testkit::http_json;
use weft_testkit::TempDir;

/// The cluster operator, the one caller the route answers.
const OPERATOR: &str = "weft.actors.ClusterOperator";

/// The secret name every Runpod entry of these tests names.
const SECRET_NAME: &str = "runpod-api-key";

/// The value the test secret source holds for it: never in an answer.
const SECRET_VALUE: &str = "test-value-7f3a9c";

const GPU_TYPES: &str = include_str!("providers/runpod-gpu-types.json");
/// GPU types of which Runpod states no `maxGpuCount` or no `memoryInGb` (`null`), the shape 46 of
/// its 47 types answered on 2026-11-29.
const GPU_TYPES_UNKNOWN: &str = include_str!("providers/runpod-gpu-types-unknown.json");
const ENDPOINTS: &str = include_str!("providers/runpod-endpoints.json");
const MYSELF: &str = include_str!("providers/runpod-myself.json");
const UNAUTHORIZED: &str = include_str!("providers/runpod-unauthorized.json");

/// How long a test waits for the control host to show a state.
const WAIT: Duration = Duration::from_secs(10);

/// A secret source that holds named values in memory: the test's stand-in for a secret store.
struct MemorySecrets(Vec<(&'static str, &'static str)>);

impl SecretSource for MemorySecrets {
    fn resolve(&self, name: &str) -> Option<Secret> {
        self.0
            .iter()
            .find(|(held, _)| *held == name)
            .map(|(_, value)| Secret::new((*value).to_owned()))
    }
}

/// A Runpod config entry whose base URL is `base_url`.
fn runpod_entry(base_url: &str) -> Value {
    json!({
        "name": "runpod",
        "adapter": "runpod",
        "contributes": ["machines", "offerings"],
        "secret": SECRET_NAME,
        "settings": {"base_url": base_url},
    })
}

/// A loopback listener that counts the connections it accepts and answers none of them.
fn counting_listener() -> (SocketAddr, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("loopback binds");
    let address = listener.local_addr().expect("an address");
    let count = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&count);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            counted.fetch_add(1, Ordering::SeqCst);
            drop(stream);
        }
    });
    (address, count)
}

/// The Runpod stub: answers the recorded bodies to a request that carries the bearer
/// `SECRET_VALUE`, and `401` to any other, or to every request when `refuse_all`. Records the
/// queries it was sent.
fn runpod_stub(refuse_all: bool) -> (String, Arc<Mutex<Vec<String>>>) {
    runpod_stub_with(refuse_all, GPU_TYPES)
}

/// The Runpod stub of [`runpod_stub`], answering `gpu_types` to the GPU types query.
fn runpod_stub_with(
    refuse_all: bool,
    gpu_types: &'static str,
) -> (String, Arc<Mutex<Vec<String>>>) {
    let queries = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&queries);
    let address = http_json::serve("127.0.0.1:0", move |request| {
        let body: Value = serde_json::from_slice(&request.body).unwrap_or(Value::Null);
        let query = body["query"].as_str().unwrap_or_default().to_owned();
        seen.lock().expect("the record locks").push(query.clone());
        let bearer = format!("Bearer {SECRET_VALUE}");
        if refuse_all || request.header("authorization") != Some(bearer.as_str()) {
            return recorded(401, UNAUTHORIZED);
        }
        if request.method != "POST" || request.path != "/graphql" {
            return recorded(404, r#"{"error":"not found"}"#);
        }
        if query.contains("gpuTypes") {
            recorded(200, gpu_types)
        } else if query.contains("endpoints") {
            recorded(200, ENDPOINTS)
        } else if query.contains("myself") {
            recorded(200, MYSELF)
        } else {
            recorded(400, r#"{"errors":[{"message":"unknown query"}]}"#)
        }
    })
    .expect("the stub listens");
    (format!("http://{address}/graphql"), queries)
}

fn recorded(status: u16, text: &str) -> http_json::Response {
    let body: Value = serde_json::from_str(text).expect("the recorded body is JSON");
    http_json::Response::json(status, &body)
}

/// A registry of `entries` with the secret source `secrets` and the plain HTTP client.
fn providers(entries: &Value, secrets: Arc<dyn SecretSource>) -> Providers {
    let configs = parse_config(&entries.to_string()).expect("the config parses");
    Providers::new(
        configs,
        secrets,
        Arc::new(PlainHttp::new(Duration::from_secs(5))),
    )
}

fn test_secrets() -> Arc<dyn SecretSource> {
    Arc::new(MemorySecrets(vec![(SECRET_NAME, SECRET_VALUE)]))
}

/// `GET /weft/providers` as `actor`: the status and the JSON body.
fn read_route(providers: &Providers, actor: Option<&str>) -> (u16, Value) {
    let mut request = Request {
        method: "GET".to_owned(),
        path: PATH.to_owned(),
        ..Request::default()
    };
    if let Some(actor) = actor {
        request.headers.push((
            "x-weft-caller".to_owned(),
            json!({"actor": actor, "caller": {}}).to_string(),
        ));
    }
    let answer = providers.answer(&request, true);
    assert!(
        !answer.body.contains(SECRET_VALUE),
        "the answer carries the secret value: {}",
        answer.body
    );
    let body = serde_json::from_str(&answer.body).unwrap_or(Value::Null);
    (answer.status, body)
}

/// The row of `name` in the route's answer.
fn row<'a>(body: &'a Value, name: &str) -> &'a Value {
    body["rows"]
        .as_array()
        .and_then(|rows| rows.iter().find(|row| row["name"] == json!(name)))
        .unwrap_or_else(|| panic!("no row {name} in {body}"))
}

/// Acceptance 2: with the recorded stub and a test secret source, Runpod is Ready and lists its
/// GPU instance types (device kind, count, memory) and its `model_endpoint` offerings.
#[test]
fn runpod_with_a_resolved_secret_and_a_passing_check_is_ready_and_lists_what_it_contributes() {
    let (base_url, queries) = runpod_stub(false);
    let providers = providers(&json!([runpod_entry(&base_url)]), test_secrets());
    providers.refresh();

    let (status, body) = read_route(&providers, Some(OPERATOR));
    assert_eq!(status, 200, "{body}");
    let runpod = row(&body, "runpod");
    assert_eq!(runpod["state"], json!("Ready"), "{runpod}");
    assert_eq!(runpod["reason"], Value::Null, "{runpod}");
    assert_eq!(runpod["adapter"], json!("runpod"));
    assert_eq!(runpod["contributes"], json!(["machines", "offerings"]));
    assert_eq!(
        runpod["secret"],
        json!(SECRET_NAME),
        "the secret's name, never its value"
    );
    assert_eq!(
        runpod["machines"],
        json!([
            {"id": "NVIDIA A100 80GB PCIe", "name": "A100 80GB PCIe", "device_kind": "NVIDIA A100 80GB PCIe", "count": 8, "memory_gb": 80},
            {"id": "NVIDIA GeForce RTX 4090", "name": "RTX 4090", "device_kind": "NVIDIA GeForce RTX 4090", "count": 8, "memory_gb": 24},
            {"id": "NVIDIA H100 80GB HBM3", "name": "H100 SXM", "device_kind": "NVIDIA H100 80GB HBM3", "count": 8, "memory_gb": 80},
        ]),
        "{runpod}"
    );
    assert_eq!(
        runpod["offerings"],
        json!([
            {"contract": "model_endpoint", "id": "vllm-llama3-8b-q7x2", "name": "llama-3-8b-instruct"},
            {"contract": "model_endpoint", "id": "vllm-qwen25-7b-k3m9", "name": "qwen2.5-7b-instruct"},
        ]),
        "{runpod}"
    );
    let queries = queries.lock().expect("the record locks");
    assert!(
        queries
            .first()
            .is_some_and(|query| query.contains("myself")),
        "the check comes first: {queries:?}"
    );
}

/// `story:runpod-secure-pods` acceptance 1: GPU types whose `maxGpuCount` or `memoryInGb` is
/// `null` are listed with that value unknown (`null` in the row), and Runpod is Ready.
#[test]
fn runpod_lists_gpu_types_with_a_null_count_or_memory_as_unknown_and_is_ready() {
    let (base_url, _) = runpod_stub_with(false, GPU_TYPES_UNKNOWN);
    let providers = providers(&json!([runpod_entry(&base_url)]), test_secrets());
    providers.refresh();

    let (status, body) = read_route(&providers, Some(OPERATOR));
    assert_eq!(status, 200, "{body}");
    let runpod = row(&body, "runpod");
    assert_eq!(runpod["state"], json!("Ready"), "{runpod}");
    assert_eq!(runpod["reason"], Value::Null, "{runpod}");
    assert_eq!(
        runpod["machines"],
        json!([
            {"id": "AMD Instinct MI300X OAM", "name": "MI300X", "device_kind": "AMD Instinct MI300X OAM", "count": null, "memory_gb": 192},
            {"id": "NVIDIA H200", "name": "H200 SXM", "device_kind": "NVIDIA H200", "count": null, "memory_gb": null},
            {"id": "NVIDIA GeForce RTX 4090", "name": "RTX 4090", "device_kind": "NVIDIA GeForce RTX 4090", "count": 8, "memory_gb": 24},
        ]),
        "{runpod}"
    );
}

/// Acceptance 2: a stub answering `401` makes Runpod Failing; it lists nothing.
#[test]
fn runpod_whose_check_is_refused_with_401_is_failing() {
    let (base_url, queries) = runpod_stub(true);
    let providers = providers(&json!([runpod_entry(&base_url)]), test_secrets());
    providers.refresh();

    let (status, body) = read_route(&providers, Some(OPERATOR));
    assert_eq!(status, 200, "{body}");
    let runpod = row(&body, "runpod");
    assert_eq!(runpod["state"], json!("Failing"), "{runpod}");
    assert_eq!(runpod["reason"], json!("credential-refused"), "{runpod}");
    assert_eq!(runpod["machines"], json!([]));
    assert_eq!(runpod["offerings"], json!([]));
    assert_eq!(
        queries.lock().expect("the record locks").len(),
        1,
        "nothing is listed after a refused check"
    );
}

/// A provider whose secret the source does not hold stays Registered with `secret-missing`, and
/// nothing calls it.
#[test]
fn a_secret_the_source_does_not_hold_keeps_runpod_registered_and_uncalled() {
    let (address, count) = counting_listener();
    let base_url = format!("http://{address}/graphql");
    let providers = providers(
        &json!([runpod_entry(&base_url)]),
        Arc::new(MemorySecrets(vec![("another-secret", SECRET_VALUE)])),
    );
    providers.refresh();
    let (_, body) = read_route(&providers, Some(OPERATOR));
    let runpod = row(&body, "runpod");
    assert_eq!(runpod["state"], json!("Registered"), "{runpod}");
    assert_eq!(runpod["reason"], json!("secret-missing"), "{runpod}");
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(
        count.load(Ordering::SeqCst),
        0,
        "nothing calls the provider"
    );
}

/// Each provider starts Registered: before its first check its reason is `unchecked`.
#[test]
fn a_provider_starts_registered_before_its_first_check() {
    let providers = providers(
        &json!([runpod_entry("http://127.0.0.1:9/graphql")]),
        Arc::new(NoSecretStore),
    );
    let (_, body) = read_route(&providers, Some(OPERATOR));
    let runpod = row(&body, "runpod");
    assert_eq!(runpod["state"], json!("Registered"), "{runpod}");
    assert_eq!(runpod["reason"], json!("unchecked"), "{runpod}");
}

/// A provider removed from the config is Retired, and is not called again.
#[test]
fn a_provider_removed_from_the_config_is_retired() {
    let (base_url, queries) = runpod_stub(false);
    let mut registry = Registry::new(
        test_secrets(),
        Arc::new(PlainHttp::new(Duration::from_secs(5))),
    );
    registry.apply(parse_config(&json!([runpod_entry(&base_url)]).to_string()).expect("parses"));
    registry.refresh();
    assert_eq!(registry.statuses()[0].state, State::Ready);
    let calls = queries.lock().expect("the record locks").len();

    registry.apply(parse_config("[]").expect("an empty list parses"));
    registry.refresh();
    let statuses = registry.statuses();
    assert_eq!(statuses.len(), 1, "a retired provider is still listed");
    assert_eq!(statuses[0].state, State::Retired);
    assert_eq!(statuses[0].reason.as_deref(), Some("removed-from-config"));
    assert!(statuses[0].machines.is_empty() && statuses[0].offerings.is_empty());
    assert_eq!(
        queries.lock().expect("the record locks").len(),
        calls,
        "a retired provider is not called"
    );

    registry.apply(parse_config(&json!([runpod_entry(&base_url)]).to_string()).expect("parses"));
    assert_eq!(
        registry.statuses()[0].state,
        State::Registered,
        "named again, it starts over"
    );
}

/// The route answers the cluster operator only, and only `GET`.
#[test]
fn the_route_answers_the_cluster_operator_and_get_only() {
    let providers = providers(&json!([]), Arc::new(NoSecretStore));
    let (status, _) = read_route(&providers, None);
    assert_eq!(status, 403, "no caller");
    let (status, _) = read_route(&providers, Some("weft.actors.Deployer"));
    assert_eq!(status, 403, "another actor");
    let (status, body) = read_route(&providers, Some(OPERATOR));
    assert_eq!((status, body), (200, json!({"rows": []})));

    let request = Request {
        method: "POST".to_owned(),
        path: PATH.to_owned(),
        headers: vec![(
            "x-weft-caller".to_owned(),
            json!({"actor": OPERATOR, "caller": {}}).to_string(),
        )],
        ..Request::default()
    };
    assert_eq!(providers.answer(&request, true).status, 405);
    let (status, _) = {
        let answer = providers.answer(
            &Request {
                method: "GET".to_owned(),
                path: PATH.to_owned(),
                headers: request.headers.clone(),
                ..Request::default()
            },
            false,
        );
        (answer.status, answer.body)
    };
    assert_eq!(status, 403, "a build that trusts no header has no caller");
}

/// The config is a YAML or JSON list; an entry that breaks its shape is refused with the field.
#[test]
fn the_config_is_a_yaml_or_json_list_and_a_broken_entry_is_refused() {
    let yaml = "- name: runpod\n  adapter: runpod\n  contributes: [machines, offerings]\n  secret: runpod-api-key\n  settings:\n    base_url: http://127.0.0.1:9/graphql\n";
    let from_yaml = parse_config(yaml).expect("YAML parses");
    let from_json = parse_config(&json!([runpod_entry("http://127.0.0.1:9/graphql")]).to_string())
        .expect("JSON parses");
    assert_eq!(from_yaml, from_json);
    assert_eq!(from_yaml[0].name, "runpod");
    assert_eq!(from_yaml[0].secret.as_deref(), Some(SECRET_NAME));

    let without_settings = parse_config(
        "- name: runpod\n  adapter: runpod\n  contributes: [offerings]\n  secret: s\n",
    )
    .expect("settings are optional");
    assert_eq!(without_settings.len(), 1);

    for (text, field) in [
        ("name: runpod\n", "providers"),
        ("- adapter: runpod\n  contributes: [machines]\n  secret: s\n", "name"),
        ("- name: x\n  adapter: nimbus\n  contributes: [machines]\n  secret: s\n", "adapter"),
        ("- name: x\n  adapter: runpod\n  contributes: []\n  secret: s\n", "contributes"),
        ("- name: x\n  adapter: runpod\n  contributes: [storage]\n  secret: s\n", "contributes"),
        ("- name: x\n  adapter: runpod\n  contributes: [machines, machines]\n  secret: s\n", "contributes"),
        ("- name: x\n  adapter: runpod\n  contributes: [machines]\n", "secret"),
        ("- name: x\n  adapter: runpod\n  contributes: [machines]\n  secret: s\n  settings:\n    region: eu\n", "settings.region"),
        ("- name: x\n  adapter: runpod\n  contributes: [machines]\n  secret: s\n  key: abc\n", "key"),
        ("- name: x\n  adapter: runpod\n  contributes: [machines]\n  secret: s\n- name: x\n  adapter: runpod\n  contributes: [offerings]\n  secret: t\n", "name"),
        ("[unclosed", "providers"),
    ] {
        let refused = parse_config(text).expect_err(text);
        assert_eq!(refused.field, field, "{text}: {refused}");
    }
}

/// The secret type never shows its value.
#[test]
fn a_secret_never_shows_its_value() {
    let secret = Secret::new(SECRET_VALUE.to_owned());
    assert!(!format!("{secret:?}").contains(SECRET_VALUE));
    assert!(NoSecretStore.resolve(SECRET_NAME).is_none());
}

/// The file is read again: changed bytes are applied, a refused file or a file that does not read
/// keeps what the registry held, and the same refusal is reported once.
#[test]
fn a_reload_applies_changed_bytes_and_reports_each_refusal_once() {
    let dir = TempDir::new();
    let config = dir.path().join("providers.yaml");
    write_config(
        &config,
        &json!([runpod_entry("http://127.0.0.1:9/graphql")]).to_string(),
    );
    let providers = Providers::open(
        &config,
        Arc::new(NoSecretStore),
        Arc::new(PlainHttp::new(Duration::from_secs(5))),
    )
    .expect("the file opens");
    assert_eq!(providers.reload(), Ok(false), "unchanged");

    write_config(&config, "- name: runpod\n  adapter: nimbus\n");
    let refused = providers.reload().expect_err("a refused file");
    assert!(
        refused.contains("--providers") && refused.contains("adapter"),
        "{refused}"
    );
    assert_eq!(
        providers.reload(),
        Ok(false),
        "the same refusal is reported once"
    );
    assert_eq!(providers.statuses()[0].state, State::Registered, "kept");

    std::fs::remove_file(&config).expect("the file is removed");
    assert!(providers.reload().is_err(), "a file that does not read");
    assert_eq!(
        providers.reload(),
        Ok(false),
        "the same read error is reported once"
    );

    write_config(&config, "[]");
    assert_eq!(providers.reload(), Ok(true));
    assert_eq!(providers.statuses()[0].state, State::Retired);
}

// The control host binary (the test build), started with `--providers <file>`.

/// The test build of `weft` with `args`, on a state file in `dir`, reading its providers file
/// every [`weft_testkit::PROVIDER_RELOAD_MS`]; killed on drop.
struct Host {
    child: Child,
    address: SocketAddr,
}

impl Host {
    fn start(dir: &TempDir, args: &[&str]) -> Self {
        let mut child = Command::new(weft_testkit::control_host_binary())
            .arg("--state")
            .arg(dir.path().join("state.db"))
            .args(["--placement", weft_testkit::PLACEMENT, "--port", "0"])
            .arg("--provider-reload-ms")
            .arg(weft_testkit::PROVIDER_RELOAD_MS.to_string())
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("the control host starts");
        let mut line = String::new();
        BufReader::new(child.stdout.take().expect("stdout is piped"))
            .read_line(&mut line)
            .expect("stdout reads");
        let address = line
            .strip_prefix("listening ")
            .and_then(|rest| rest.split_whitespace().next())
            .and_then(|address| address.parse().ok());
        let Some(address) = address else {
            let _ = child.kill();
            let output = child.wait_with_output().expect("the binary ends");
            panic!(
                "no listening line ({line:?}): {}",
                String::from_utf8_lossy(&output.stderr)
            );
        };
        Self { child, address }
    }

    /// `GET /weft/providers` as the cluster operator: the status and the JSON body.
    fn providers(&self) -> (u16, Value) {
        let mut stream = TcpStream::connect(self.address).expect("the host accepts");
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .expect("a read timeout");
        let caller = json!({"actor": OPERATOR, "caller": {}});
        write!(
            stream,
            "GET {PATH} HTTP/1.1\r\nHost: weft\r\nX-Weft-Caller: {caller}\r\nConnection: close\r\n\r\n"
        )
        .expect("the request is sent");
        let mut answer = String::new();
        stream
            .read_to_string(&mut answer)
            .expect("the answer reads");
        let (head, body) = answer.split_once("\r\n\r\n").expect("a head");
        let status = head
            .split_whitespace()
            .nth(1)
            .and_then(|status| status.parse().ok())
            .expect("a status");
        (status, serde_json::from_str(body).unwrap_or(Value::Null))
    }

    /// The route's answer once the row of `name` satisfies `done`; panics after [`WAIT`].
    fn wait_for(&self, name: &str, done: impl Fn(&Value) -> bool) -> Value {
        let start = Instant::now();
        loop {
            let (status, body) = self.providers();
            assert_eq!(status, 200, "{body}");
            if done(row(&body, name)) {
                return body;
            }
            assert!(start.elapsed() < WAIT, "{name} never got there: {body}");
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn write_config(path: &Path, text: &str) {
    std::fs::write(path, text).expect("the config is written");
}

/// Acceptance 1: a control host started with a config that names Runpod and no secret store
/// shows Runpod Registered with `secret-missing`, and no request leaves the process: Runpod's
/// address is a loopback listener of this test that counts what reaches it.
#[test]
fn a_control_host_with_runpod_and_no_secret_store_shows_it_registered_with_secret_missing() {
    let dir = TempDir::new();
    let (address, count) = counting_listener();
    let config = dir.path().join("providers.yaml");
    write_config(
        &config,
        &format!(
            "- name: runpod\n  adapter: runpod\n  contributes: [machines, offerings]\n  secret: {SECRET_NAME}\n  settings:\n    base_url: http://{address}/graphql\n"
        ),
    );
    let host = Host::start(&dir, &["--providers", config.to_str().expect("UTF-8")]);
    let body = host.wait_for("runpod", |row| row["reason"] != json!("unchecked"));
    let runpod = row(&body, "runpod");
    assert_eq!(runpod["state"], json!("Registered"), "{runpod}");
    assert_eq!(runpod["reason"], json!("secret-missing"), "{runpod}");
    assert_eq!(runpod["contributes"], json!(["machines", "offerings"]));
    assert_eq!(runpod["machines"], json!([]));
    assert_eq!(runpod["offerings"], json!([]));
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(
        count.load(Ordering::SeqCst),
        0,
        "no request left the process"
    );

    // Removed from the file, the provider is Retired.
    write_config(&config, "[]\n");
    host.wait_for("runpod", |row| row["state"] == json!("Retired"));
    assert_eq!(
        count.load(Ordering::SeqCst),
        0,
        "no request left the process"
    );
}

/// A host started without `--providers` lists none; a config the host cannot read is refused
/// before it listens (exit 2), with the field in the message.
#[test]
fn a_host_without_providers_lists_none_and_a_broken_config_is_refused() {
    let dir = TempDir::new();
    let host = Host::start(&dir, &[]);
    assert_eq!(host.providers(), (200, json!({"rows": []})));
    drop(host);

    let other = TempDir::new();
    let config = other.path().join("providers.json");
    write_config(
        &config,
        r#"[{"name": "runpod", "adapter": "runpod", "contributes": ["gpus"], "secret": "s"}]"#,
    );
    let output = Command::new(weft_testkit::control_host_binary())
        .arg("--state")
        .arg(other.path().join("state.db"))
        .args(["--placement", weft_testkit::PLACEMENT, "--port", "0"])
        .arg("--providers")
        .arg(&config)
        .stdin(Stdio::null())
        .output()
        .expect("the binary runs");
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("--providers") && stderr.contains("contributes"),
        "{stderr}"
    );
    assert!(output.stdout.is_empty(), "it never listened");
}

// Pods (`story:runpod-secure-pods`): the adapter starts, stops and removes an on-demand pod on
// Runpod's secure cloud. Runpod is a stub of this process on loopback that records each GraphQL
// request; no test starts a real pod.

/// The id the pod stub gives the pod it deploys.
const POD_ID: &str = "pod7k2m9x4q1";

/// The GPU type the pod tests ask for: one of the types whose count Runpod leaves `null`.
const POD_GPU: &str = "AMD Instinct MI300X OAM";

/// The model the pod tests serve.
const POD_MODEL: &str = "Qwen/Qwen2.5-7B-Instruct";

/// What [`pod_stub`] records of a pod create of Runpod's REST API v2: this prefix, then the body.
const CREATE: &str = "POST /v2/pods ";

/// A stub of Runpod's pod calls: records the GraphQL text of every GraphQL request it is sent, and
/// [`CREATE`] with the body of a pod create (`POST /v2/pods`), and answers the documented shapes of
/// the create (`201` with the pod, its status `PROVISIONING`), `podStop` and `podTerminate` to a
/// request with the bearer `SECRET_VALUE`.
fn pod_stub() -> (String, Arc<Mutex<Vec<String>>>) {
    let queries = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&queries);
    let address = http_json::serve("127.0.0.1:0", move |request| {
        let body: Value = serde_json::from_slice(&request.body).unwrap_or(Value::Null);
        let create = (request.method.as_str(), request.path.as_str()) == ("POST", "/v2/pods");
        let query = if create {
            format!("{CREATE}{body}")
        } else {
            body["query"].as_str().unwrap_or_default().to_owned()
        };
        seen.lock().expect("the record locks").push(query.clone());
        let bearer = format!("Bearer {SECRET_VALUE}");
        if request.header("authorization") != Some(bearer.as_str()) {
            return recorded(401, UNAUTHORIZED);
        }
        if create {
            return http_json::Response::json(
                201,
                &json!({"id": POD_ID, "name": body["name"], "image": body["image"],
                        "status": "PROVISIONING", "cloud": "SECURE",
                        "gpu": {"id": body["gpu"]["id"], "count": 1, "vcpuCount": 8, "memory": 32}}),
            );
        }
        let answer = if query.contains("podStop") {
            json!({"data": {"podStop": {"id": POD_ID, "desiredStatus": "EXITED"}}})
        } else if query.contains("podTerminate") {
            json!({"data": {"podTerminate": null}})
        } else {
            return recorded(400, r#"{"errors":[{"message":"unknown query"}]}"#);
        };
        http_json::Response::json(200, &answer)
    })
    .expect("the stub listens");
    (format!("http://{address}/graphql"), queries)
}

/// The Runpod adapter of `settings` (`base_url` and the rest), over the plain HTTP client.
fn runpod_adapter(settings: &Value) -> runpod::Runpod {
    let settings = runpod::Settings::read(0, settings.as_object().expect("an object"))
        .expect("the settings read");
    runpod::Runpod::new(settings, Arc::new(PlainHttp::new(Duration::from_secs(5))))
}

/// A start request for [`POD_MODEL`] on one [`POD_GPU`], with `extra` merged in.
fn pod_request(extra: &Value) -> Value {
    let mut request = json!({
        "name": "weft-model-qwen",
        "gpu_type_id": POD_GPU,
        "gpu_count": 1,
        "model": POD_MODEL,
        "volume_gb": 60,
        "container_disk_gb": 30,
    });
    for (key, value) in extra.as_object().expect("an object") {
        request[key] = value.clone();
    }
    request
}

/// The body of the one pod create of `queries`.
fn the_create(queries: &[String]) -> Value {
    assert_eq!(queries.len(), 1, "one request: {queries:?}");
    let body = queries[0]
        .strip_prefix(CREATE)
        .unwrap_or_else(|| panic!("not a pod create: {}", queries[0]));
    serde_json::from_str(body).expect("the create's body is JSON")
}

/// Acceptance 2 (`story:runpod-secure-pods`, `story:runpod-pod-entrypoint`): a start through the
/// stub sends one pod create of Runpod's REST API v2 on the host of `base_url`, whose body names
/// the secure cloud, the GPU type and count, the vLLM image, the vLLM argv as the container's
/// entrypoint with an empty CMD, the model, port 8000 and the volume; the answer's pod id and
/// status come back.
#[test]
fn a_pod_start_sends_the_secure_cloud_the_gpu_type_the_image_and_the_model() {
    let (base_url, queries) = pod_stub();
    let adapter = runpod_adapter(&json!({"base_url": base_url}));
    let spec = runpod::PodSpec::read(&pod_request(&json!({}))).expect("the request reads");
    let pod = adapter
        .start_pod(&spec, &Secret::new(SECRET_VALUE.to_owned()))
        .expect("the stub deploys");
    assert_eq!(pod.id, POD_ID);
    assert_eq!(pod.desired_status.as_deref(), Some("PROVISIONING"));
    assert_eq!(pod.gpu.as_deref(), Some(POD_GPU));

    let queries = queries.lock().expect("the record locks");
    let body = the_create(&queries);
    assert_eq!(
        body,
        json!({
            "name": "weft-model-qwen",
            "image": runpod::DEFAULT_IMAGE,
            "cloud": "SECURE",
            "gpu": {"id": POD_GPU, "count": 1},
            "entrypoint": ["vllm", "serve", POD_MODEL, "--host", "0.0.0.0", "--port", "8000",
                           "--served-model-name", POD_MODEL, "--generation-config", "vllm"],
            "cmd": [],
            "env": {
                "MODEL_NAME": POD_MODEL,
                "PYTORCH_CUDA_ALLOC_CONF": "expandable_segments:True",
                "HF_HOME": "/workspace/huggingface",
            },
            "ports": ["8000/http"],
            "disk": 30,
            "mounts": {"persistent": {"size": 60, "path": "/workspace"}},
        })
    );
    assert_eq!(spec.served_model_name(), POD_MODEL);
    let sent = body.to_string();
    assert!(!sent.contains("COMMUNITY"), "{sent}");
    assert!(
        !sent.contains(SECRET_VALUE),
        "the key is in the header only"
    );
}

/// Acceptance 2: the last guard before a pod create is sent refuses every body whose `cloud` is
/// not exactly the string `SECURE`, and one that names `cloudType` besides.
#[test]
fn the_guard_before_a_create_refuses_every_cloud_but_secure() {
    let body = |cloud: Value| {
        let mut body = json!({"name": "p", "image": "i", "gpu": {"id": "g", "count": 1}});
        if !cloud.is_null() {
            body["cloud"] = cloud;
        }
        body
    };
    assert!(runpod::secure_create(&body(json!("SECURE"))).is_ok());
    let mut both = body(json!("SECURE"));
    both["cloudType"] = json!("COMMUNITY");
    for refused in [
        body(json!("COMMUNITY")),
        body(json!("ALL")),
        body(json!("secure")),
        body(json!(["SECURE"])),
        body(Value::Null),
        both,
    ] {
        assert!(
            matches!(
                runpod::secure_create(&refused),
                Err(runpod::StartError::CloudTypeRefused { .. })
            ),
            "{refused}"
        );
    }
}

/// The image is a setting: an entry that names `image` deploys that image.
#[test]
fn a_pod_start_deploys_the_image_the_settings_name() {
    let (base_url, queries) = pod_stub();
    let image = "registry.example/vllm-openai:pinned";
    let adapter = runpod_adapter(&json!({"base_url": base_url, "image": image}));
    let spec = runpod::PodSpec::read(&pod_request(&json!({}))).expect("the request reads");
    adapter
        .start_pod(&spec, &Secret::new(SECRET_VALUE.to_owned()))
        .expect("the stub deploys");
    let queries = queries.lock().expect("the record locks");
    assert_eq!(the_create(&queries)["image"], json!(image), "{queries:?}");
}

/// Acceptance 2: a start request that names the community cloud, or any cloud type but SECURE,
/// is refused before any call, and so is a settings entry that names one; the stub sees nothing.
/// One that names SECURE is the same as one that names none.
#[test]
fn a_pod_start_that_names_another_cloud_type_is_refused_and_nothing_is_sent() {
    let (base_url, queries) = pod_stub();
    let adapter = runpod_adapter(&json!({"base_url": base_url}));
    let secret = Secret::new(SECRET_VALUE.to_owned());
    for named in [
        json!("COMMUNITY"),
        json!("ALL"),
        json!("secure"),
        json!(""),
        json!(null),
        json!(["SECURE"]),
    ] {
        let refused = runpod::PodSpec::read(&pod_request(&json!({"cloud_type": named})))
            .and_then(|spec| adapter.start_pod(&spec, &secret));
        assert!(
            matches!(refused, Err(runpod::StartError::CloudTypeRefused { .. })),
            "{named}: {refused:?}"
        );
    }
    assert!(
        queries.lock().expect("the record locks").is_empty(),
        "the stub saw a request"
    );

    let settings = json!({"base_url": base_url, "cloud_type": "COMMUNITY"});
    let refused = runpod::Settings::read(0, settings.as_object().expect("an object"));
    let error = refused.expect_err("a community cloud setting is refused");
    assert_eq!(error.field, "settings.cloud_type", "{error}");

    let secure = runpod::PodSpec::read(&pod_request(&json!({"cloud_type": "SECURE"})))
        .expect("SECURE reads");
    assert_eq!(
        secure,
        runpod::PodSpec::read(&pod_request(&json!({}))).expect("the request reads")
    );
}

/// Acceptance 2: the last guard before a deploy is sent refuses every mutation whose cloud type
/// is not exactly one `SECURE`.
#[test]
fn the_guard_before_a_deploy_refuses_every_cloud_type_but_secure() {
    let deploy = |input: &str| {
        format!("mutation {{ podFindAndDeployOnDemand(input: {{{input}}}) {{ id }} }}")
    };
    assert!(runpod::secure_only(&deploy("cloudType: SECURE, gpuCount: 1")).is_ok());
    for input in [
        "cloudType: COMMUNITY, gpuCount: 1",
        "cloudType: ALL, gpuCount: 1",
        "gpuCount: 1",
        "cloudType: SECURE, cloudType: COMMUNITY",
        "cloudType: SECURE_COMMUNITY",
        "cloudType:\"SECURE\"",
    ] {
        assert!(
            matches!(
                runpod::secure_only(&deploy(input)),
                Err(runpod::StartError::CloudTypeRefused { .. })
            ),
            "{input}"
        );
    }
}

/// Acceptance 2: a request that lacks the GPU type or the model, or names a model that would
/// break the start command, is refused before any call.
#[test]
fn a_pod_start_without_a_gpu_type_or_a_model_is_refused_and_nothing_is_sent() {
    let (base_url, queries) = pod_stub();
    let adapter = runpod_adapter(&json!({"base_url": base_url}));
    let secret = Secret::new(SECRET_VALUE.to_owned());
    for extra in [
        json!({"gpu_type_id": ""}),
        json!({"model": ""}),
        json!({"model": "a model --with flags"}),
        json!({"gpu_count": 0}),
        json!({"region": "anywhere"}),
    ] {
        let refused = runpod::PodSpec::read(&pod_request(&extra))
            .and_then(|spec| adapter.start_pod(&spec, &secret));
        assert!(
            matches!(refused, Err(runpod::StartError::Invalid { .. })),
            "{extra}: {refused:?}"
        );
    }
    assert!(queries.lock().expect("the record locks").is_empty());
}

/// Acceptance 3: the pod stops through the stub (`podStop`), and is removed (`podTerminate`),
/// each request naming the pod's id.
#[test]
fn a_pod_stops_and_is_removed_through_the_stub() {
    let (base_url, queries) = pod_stub();
    let adapter = runpod_adapter(&json!({"base_url": base_url}));
    let secret = Secret::new(SECRET_VALUE.to_owned());

    let stopped = adapter
        .stop_pod(POD_ID, &secret)
        .expect("the stub stops it");
    assert_eq!(stopped.id, POD_ID);
    assert_eq!(stopped.desired_status.as_deref(), Some("EXITED"));
    adapter
        .terminate_pod(POD_ID, &secret)
        .expect("the stub removes it");

    {
        let queries = queries.lock().expect("the record locks");
        assert_eq!(queries.len(), 2, "{queries:?}");
        assert!(
            queries[0].contains(&format!("podStop(input: {{podId: {}}})", json!(POD_ID))),
            "{}",
            queries[0]
        );
        assert!(
            queries[1].contains(&format!(
                "podTerminate(input: {{podId: {}}})",
                json!(POD_ID)
            )),
            "{}",
            queries[1]
        );
    }

    let refused = adapter.stop_pod("", &secret);
    assert!(
        matches!(refused, Err(runpod::StartError::Invalid { .. })),
        "{refused:?}"
    );
    let refused = adapter.terminate_pod("pod\" ) { id } #", &secret);
    assert!(
        matches!(refused, Err(runpod::StartError::Invalid { .. })),
        "{refused:?}"
    );
    assert_eq!(
        queries.lock().expect("the record locks").len(),
        2,
        "nothing more was sent"
    );
}
