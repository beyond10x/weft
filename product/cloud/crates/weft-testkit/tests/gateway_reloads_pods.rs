//! `story:gateway-reloads-pods`: the model gateway follows the control host's providers file while
//! it runs. A change of the file takes effect for the next request, without a restart: a pod the
//! file no longer names is never called, resumed or stopped by the gateway, and a pod a preset
//! start writes into the file is routed at once. A changed file the gateway refuses keeps the
//! routes of the last file it took, and the refusal is one log line.
//!
//! Runpod's API and the pods are stubs of this test process on loopback ([`Runpod`], [`Pod`]). No
//! request leaves loopback; no model is called and no pod is started.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use weft_bin::providers::Providers;
use weft_platform::providers::{PlainHttp, Secret, SecretSource};
use weft_server::http::Request;
use weft_testkit::local_runtime_stub::LocalStub;
use weft_testkit::TempDir;
use weft_testkit::{http_json, model_gateway};

/// How long one of `idle_seconds` and `resume_seconds` lasts in the gateways of these cases, in
/// milliseconds (`model_gateway::SECOND_VARIABLE`; the product's is 1000,
/// `story:test-step-timer-waits`).
const SECOND_MS: &str = "250";

/// How often the gateways of these cases read their providers file and check their pods, in
/// milliseconds (`model_gateway::POD_TICK_VARIABLE`; the product's is 200).
const POD_TICK_MS: &str = "50";

use crate::model_gateway_host::{get, post, Program, GATEWAY, POOL};

/// The Runpod key: its name in the providers file, the gateway's variable of it, its value.
const RUNPOD_SECRET: &str = "gw-reload-runpod-key";
const RUNPOD_VARIABLE: &str = "GW_RELOAD_RUNPOD_KEY";
const RUNPOD_KEY: &str = "rp-reload-key-71d2";

/// The secret of the API key of a pod a preset starts. The gateway's environment has no variable
/// of it, so a request routed to that pod answers `credential_missing` without calling it.
const POD_SECRET: &str = "gw-reload-pod-key";
const POD_KEY: &str = "pod-reload-key-0b4e";

/// The preset of the catalogue, the model the gateway routes it as, and the pod id the stub
/// answers its create with.
const PRESET: &str = "qwen3.8-27b-fp8";
const SERVED: &str = "Qwen/Qwen3.8-27B-FP8@fp8";
const PRESET_POD: &str = "podreload01";

const OPERATOR: &str = "weft.actors.ClusterOperator";

/// A pod on loopback: while it is up, `/v1/models` answers `200` and `/v1/chat/completions` a
/// completion; while it is not, every path answers `502`, as Runpod's proxy does.
struct Pod {
    up: Arc<AtomicBool>,
    chat: Arc<LocalStub>,
    /// The chat calls it got while it was not up.
    chat_while_down: Arc<AtomicUsize>,
    base_url: String,
}

impl Pod {
    fn start() -> Self {
        let up = Arc::new(AtomicBool::new(true));
        let chat = Arc::new(LocalStub::new());
        let chat_while_down = Arc::new(AtomicUsize::new(0));
        let (served_up, served_chat, served_down) = (
            Arc::clone(&up),
            Arc::clone(&chat),
            Arc::clone(&chat_while_down),
        );
        let address = http_json::serve("127.0.0.1:0", move |request| {
            if !served_up.load(Ordering::SeqCst) {
                if request.method == "POST" {
                    served_down.fetch_add(1, Ordering::SeqCst);
                }
                return http_json::Response::json(502, &json!({"error": "pod not running"}));
            }
            match (request.method.as_str(), request.path.as_str()) {
                ("GET", "/v1/models") => http_json::Response::json(
                    200,
                    &json!({"object": "list", "data": [{"id": "m", "object": "model"}]}),
                ),
                _ => served_chat.route(request),
            }
        })
        .expect("the pod stub listens");
        Self {
            up,
            chat,
            chat_while_down,
            base_url: format!("http://{address}/v1"),
        }
    }
}

/// The pod id a GraphQL text names (`podId: "<id>"`).
fn pod_of(query: &str) -> Option<&str> {
    let rest = &query[query.find("podId: \"")? + "podId: \"".len()..];
    rest.split('"').next()
}

/// Runpod's API on loopback: records every request with the bearer [`RUNPOD_KEY`] (a GraphQL
/// text, or `POST /v2/pods <body>`), answers a pod's status (`RUNNING` while the pod is up, else
/// `EXITED`), `podStop` (and takes the pod down), `podResume` (and leaves the pod down), the
/// control host's check (`myself`, the GPU types, no endpoints), the price of each GPU type of the
/// preset (in stock at 1.09) and a pod create (`201` with [`PRESET_POD`]).
struct Runpod {
    url: String,
    seen: Arc<Mutex<Vec<String>>>,
}

impl Runpod {
    fn start(pods: &[(&str, &Pod)]) -> Self {
        let pods: BTreeMap<String, Arc<AtomicBool>> = pods
            .iter()
            .map(|(id, pod)| ((*id).to_owned(), Arc::clone(&pod.up)))
            .collect();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let record = Arc::clone(&seen);
        let address = http_json::serve("127.0.0.1:0", move |request| {
            let body: Value = serde_json::from_slice(&request.body).unwrap_or(Value::Null);
            let create = (request.method.as_str(), request.path.as_str()) == ("POST", "/v2/pods");
            let query = if create {
                format!("POST /v2/pods {body}")
            } else {
                body["query"].as_str().unwrap_or_default().to_owned()
            };
            if request.header("authorization") != Some(format!("Bearer {RUNPOD_KEY}").as_str()) {
                return http_json::Response::json(
                    401,
                    &json!({"errors": [{"message": "Unauthorized"}]}),
                );
            }
            record.lock().expect("the record locks").push(query.clone());
            if create {
                return http_json::Response::json(
                    201,
                    &json!({"id": PRESET_POD, "name": body["name"], "status": "RUNNING",
                            "cloud": "SECURE", "cost": 1.09,
                            "gpu": {"id": body["gpu"]["id"], "count": body["gpu"]["count"]}}),
                );
            }
            let pod = pod_of(&query).map(str::to_owned);
            let up = pod.as_ref().and_then(|id| pods.get(id));
            let answer = if let (Some(id), Some(up)) = (&pod, up) {
                if query.contains("podStop") {
                    up.store(false, Ordering::SeqCst);
                    json!({"data": {"podStop": {"id": id, "desiredStatus": "EXITED"}}})
                } else if query.contains("podResume") {
                    json!({"data": {"podResume": {"id": id, "desiredStatus": "RUNNING"}}})
                } else {
                    let desired = if up.load(Ordering::SeqCst) {
                        "RUNNING"
                    } else {
                        "EXITED"
                    };
                    json!({"data": {"pod": {"id": id, "desiredStatus": desired}}})
                }
            } else if query.contains("gpuTypes(input:") {
                let rows: Vec<Value> = ["NVIDIA L40S", "NVIDIA A40"]
                    .into_iter()
                    .filter(|gpu| query.contains(&format!("id: \"{gpu}\"")))
                    .map(|gpu| {
                        json!({"id": gpu, "memoryInGb": 48, "securePrice": 1.09,
                               "lowestPrice": {"uninterruptablePrice": 1.09, "stockStatus": "High"}})
                    })
                    .collect();
                json!({"data": {"gpuTypes": rows}})
            } else if query.contains("gpuTypes") {
                json!({"data": {"gpuTypes": [
                    {"id": "NVIDIA L40S", "displayName": "L40S", "memoryInGb": 48, "maxGpuCount": null},
                    {"id": "NVIDIA A40", "displayName": "A40", "memoryInGb": 48, "maxGpuCount": null}]}})
            } else if query.contains("endpoints") {
                json!({"data": {"myself": {"endpoints": []}}})
            } else if query.contains("myself") {
                json!({"data": {"myself": {"id": "user_reload"}}})
            } else {
                return http_json::Response::json(
                    400,
                    &json!({"errors": [{"message": "unknown query"}]}),
                );
            };
            http_json::Response::json(200, &answer)
        })
        .expect("the Runpod stub listens");
        Self {
            url: format!("http://{address}/graphql"),
            seen,
        }
    }

    fn seen(&self) -> Vec<String> {
        self.seen.lock().expect("the record locks").clone()
    }

    /// The recorded requests that name the pod `id`.
    fn naming(&self, id: &str) -> Vec<String> {
        self.seen()
            .into_iter()
            .filter(|query| query.contains(id))
            .collect()
    }

    /// Waits up to 5 s until a recorded request holds `text`.
    fn wait_for(&self, text: &str) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !self.seen().iter().any(|query| query.contains(text)) {
            assert!(
                Instant::now() < deadline,
                "no request holds {text:?} within 5 s: {:?}",
                self.seen()
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

/// A runpod entry `runpod` whose queries go to `runpod`, with `pods` (id, model, pod) and
/// `scale_down` when it is not null.
fn entry(runpod: &Runpod, pods: &[(&str, &str, &Pod)], scale_down: &Value) -> Value {
    let pods: Vec<Value> = pods
        .iter()
        .map(|(id, model, pod)| json!({"id": id, "model": model, "base_url": pod.base_url}))
        .collect();
    let mut settings = json!({"base_url": runpod.url, "pods": pods});
    if !scale_down.is_null() {
        settings["scale_down"] = scale_down.clone();
    }
    json!({
        "name": "runpod", "adapter": "runpod", "contributes": ["machines"],
        "secret": RUNPOD_SECRET, "settings": settings,
    })
}

/// Writes `text` to `file` as the control host does: a new file renamed over the old one.
fn replace(file: &Path, text: &str) {
    let temporary = file.with_extension("json.new");
    std::fs::write(&temporary, text).expect("the new providers file writes");
    std::fs::rename(&temporary, file).expect("the new providers file replaces the old one");
}

/// The SHA-256 of `bytes`, in lower-case hex.
pub(crate) fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// A pool with no member and a gateway over the providers file `providers.json` of `dir`, with the
/// Runpod key in its environment.
struct Host {
    dir: TempDir,
    _pool: Program,
    gateway: Program,
}

impl Host {
    /// The host over a new providers file of `entries`.
    fn start(entries: &[Value]) -> Self {
        let dir = TempDir::new();
        std::fs::write(
            dir.path().join("providers.json"),
            Value::from(entries.to_vec()).to_string(),
        )
        .expect("the providers file writes");
        Self::over(dir)
    }

    /// The host over the providers file `providers.json` that `dir` holds.
    fn over(dir: TempDir) -> Self {
        let providers = dir.path().join("providers.json");
        let members = dir.path().join("members.json");
        std::fs::write(&members, "[]").expect("the members file writes");
        let pool = Program::start(
            POOL,
            &words(&["--listen", "127.0.0.1:0", "--members", &display(&members)]),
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
                "http://127.0.0.1:9",
                "--providers",
                &display(&providers),
            ]),
            &[
                (RUNPOD_VARIABLE, RUNPOD_KEY),
                (model_gateway::SECOND_VARIABLE, SECOND_MS),
                (model_gateway::POD_TICK_VARIABLE, POD_TICK_MS),
            ],
            dir.path().join("gateway.log"),
        );
        Self {
            dir,
            _pool: pool,
            gateway,
        }
    }

    fn file(&self) -> PathBuf {
        self.dir.path().join("providers.json")
    }

    /// Replaces the providers file with `entries`; its bytes.
    fn write(&self, entries: &[Value]) -> Vec<u8> {
        let text = Value::from(entries.to_vec()).to_string();
        replace(&self.file(), &text);
        text.into_bytes()
    }

    fn invoke(&self, model: &str, input: &str) -> (u16, Value) {
        let (name, version) = model.rsplit_once('@').expect("<name>@<version>");
        post(
            &self.gateway.url(),
            "/invoke",
            &json!({"model": name, "version": version, "input": input}),
        )
    }

    fn log(&self) -> String {
        std::fs::read_to_string(self.dir.path().join("gateway.log")).expect("the gateway log reads")
    }
}

fn display(path: &Path) -> String {
    path.display().to_string()
}

fn words(words: &[&str]) -> Vec<String> {
    words.iter().map(|word| (*word).to_owned()).collect()
}

/// The lines of `log` that start with `word`.
fn lines<'a>(log: &'a str, word: &str) -> Vec<&'a str> {
    log.lines().filter(|line| line.starts_with(word)).collect()
}

/// Acceptance 1, the incident of 2026-11-30: the gateway serves `m@1` through pod A with
/// `scale_down`; the operator stops A outside the gateway and the providers file then names only
/// pod B for `m@1`. The next request goes to B, and no request of any kind (status, stop, resume)
/// names A from then on, while an idle period of A passes. The change is one log line
/// `providers_reloaded` with the new file's digest.
#[test]
fn a_pod_the_file_no_longer_names_is_never_called_and_the_next_request_goes_to_the_named_pod() {
    let (a, b) = (Pod::start(), Pod::start());
    let runpod = Runpod::start(&[("pod-a", &a), ("pod-b", &b)]);
    let scale_down = json!({"enabled": true, "idle_seconds": 1, "resume_seconds": 1});
    let host = Host::start(&[entry(&runpod, &[("pod-a", "m@1", &a)], &scale_down)]);
    // The gateway reads A's state once, then serves `m@1` through A.
    runpod.wait_for(r#"pod(input: {podId: "pod-a"})"#);
    let (status, answer) = host.invoke("m@1", "to a");
    assert_eq!(status, 200, "invoke: {answer}");
    assert_eq!(a.chat.calls().len(), 1);

    // The operator stops A (Runpod: EXITED) and the file names only B.
    a.up.store(false, Ordering::SeqCst);
    let before = runpod.seen().len();
    let written = host.write(&[entry(&runpod, &[("pod-b", "m@1", &b)], &scale_down)]);

    let (status, answer) = host.invoke("m@1", "to b");
    assert_eq!(status, 200, "invoke: {answer}; log: {}", host.log());
    assert_eq!(answer["output"], "local:to b", "{answer}");
    assert_eq!(b.chat.calls().len(), 1, "the request went to B");
    // More than one idle period of A (1, a SECOND_MS here) passes: A is not stopped either.
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(a.chat.calls().len(), 1, "no second call reached A");
    assert_eq!(
        a.chat_while_down.load(Ordering::SeqCst),
        0,
        "A was not called down"
    );
    let after: Vec<String> = runpod.seen()[before..].to_vec();
    assert!(
        after.iter().all(|query| !query.contains("pod-a")),
        "a request named pod-a after the file dropped it: {after:?}"
    );
    assert!(runpod.naming("podResume").is_empty(), "{:?}", runpod.seen());

    let log = host.log();
    let reloaded = lines(&log, "providers_reloaded");
    assert_eq!(
        reloaded,
        [format!("providers_reloaded digest={}", sha256(&written))],
        "{log}"
    );
    assert!(lines(&log, "pod_resumed").is_empty(), "{log}");
    assert!(!log.contains(RUNPOD_KEY), "the log holds the key: {log}");
}

/// A changed file the gateway refuses keeps the routes of the last file it took, with one log line
/// `providers_refused` (two requests over it log it once); the next good file is taken.
#[test]
fn a_changed_file_the_gateway_refuses_keeps_the_last_good_routes() {
    let (a, b) = (Pod::start(), Pod::start());
    let runpod = Runpod::start(&[("pod-a", &a), ("pod-b", &b)]);
    let host = Host::start(&[entry(&runpod, &[("pod-a", "m@1", &a)], &Value::Null)]);
    let (status, answer) = host.invoke("m@1", "first");
    assert_eq!(status, 200, "invoke: {answer}");

    let broken = r#"[{"name": "runpod", "adapter": "runpod", "contributes": ["machines"],
        "secret": "gw-reload-runpod-key", "settings": {"pods": "not a list"}}]"#;
    replace(&host.file(), broken);
    for input in ["second", "third"] {
        let (status, answer) = host.invoke("m@1", input);
        assert_eq!(status, 200, "invoke: {answer}; log: {}", host.log());
    }
    assert_eq!(a.chat.calls().len(), 3, "the last good routes stayed");
    let log = host.log();
    let refused = lines(&log, "providers_refused");
    assert_eq!(refused.len(), 1, "{log}");
    assert!(
        refused[0].starts_with(&format!(
            "providers_refused digest={} ",
            sha256(broken.as_bytes())
        )) && refused[0].contains("settings.pods"),
        "{log}"
    );
    assert!(lines(&log, "providers_reloaded").is_empty(), "{log}");

    let written = host.write(&[entry(&runpod, &[("pod-b", "m@1", &b)], &Value::Null)]);
    let (status, answer) = host.invoke("m@1", "fourth");
    assert_eq!(status, 200, "invoke: {answer}");
    assert_eq!((a.chat.calls().len(), b.chat.calls().len()), (3, 1));
    assert_eq!(
        lines(&host.log(), "providers_reloaded"),
        [format!("providers_reloaded digest={}", sha256(&written))]
    );
    assert!(runpod.seen().is_empty(), "no scale_down, no call of Runpod");
}

/// The control host's secrets: the Runpod key and the pod key.
struct Secrets;

impl SecretSource for Secrets {
    fn resolve(&self, name: &str) -> Option<Secret> {
        match name {
            RUNPOD_SECRET => Some(Secret::new(RUNPOD_KEY.to_owned())),
            POD_SECRET => Some(Secret::new(POD_KEY.to_owned())),
            _ => None,
        }
    }
}

/// Acceptance 2: the control host's `POST /weft/providers/runpod/start` starts the preset and
/// writes its pod into the providers file the running gateway reads; the gateway's next request
/// for the preset's model takes that pod's route without a restart. The gateway has no variable of
/// the pod's key, so the route answers `credential_missing` naming the pod's key secret before it
/// would call the pod (Runpod's proxy, off loopback); before the start the model is unknown.
#[test]
fn a_pod_a_preset_start_writes_into_the_file_is_routed_by_the_running_gateway() {
    let runpod = Runpod::start(&[]);
    let dir = TempDir::new();
    let file = dir.path().join("providers.json");
    let offered = json!([{
        "name": "runpod", "adapter": "runpod", "contributes": ["machines", "offerings"],
        "secret": RUNPOD_SECRET,
        "settings": {"base_url": runpod.url, "presets": [PRESET], "pod_key_secret": POD_SECRET},
    }]);
    std::fs::write(&file, serde_json::to_string_pretty(&offered).expect("JSON")).expect("writes");
    let control = Providers::open(
        &file,
        Arc::new(Secrets),
        Arc::new(PlainHttp::new(Duration::from_secs(5))),
    )
    .expect("the providers file reads");
    let host = Host::over(dir);
    let (status, answer) = host.invoke(SERVED, "before");
    assert_eq!(status, 404, "{answer}");
    assert_eq!(answer, json!({"refusal": "model_unknown"}));

    let mut start = Request {
        method: "POST".to_owned(),
        path: "/weft/providers/runpod/start".to_owned(),
        body: json!({"preset": PRESET}).to_string().into_bytes(),
        ..Request::default()
    };
    start.headers.push((
        "x-weft-caller".to_owned(),
        json!({"actor": OPERATOR, "caller": {}}).to_string(),
    ));
    let started = control.answer(&start, true);
    assert_eq!(started.status, 201, "{}", started.body);
    let started: Value = serde_json::from_str(&started.body).expect("JSON");
    assert_eq!(started["pod"], json!(PRESET_POD), "{started}");
    assert_eq!(started["written"], json!(true), "{started}");

    let (status, answer) = host.invoke(SERVED, "after");
    assert_eq!(status, 500, "{answer}; log: {}", host.log());
    assert_eq!(
        answer,
        json!({"error": "credential_missing", "secret": POD_SECRET, "variable": "GW_RELOAD_POD_KEY"})
    );
    let (status, models) = get(&host.gateway.url(), "/models");
    assert_eq!(status, 200, "{models}");
    assert_eq!(
        models,
        json!({"models": [{"name": "Qwen/Qwen3.8-27B-FP8", "version": "fp8", "upstream": "hosted"}]})
    );
    let log = host.log();
    let missing = lines(&log, "credential_missing");
    assert_eq!(missing.len(), 1, "{log}");
    assert!(
        missing[0].starts_with(&format!(
            "credential_missing pod={PRESET_POD} model={SERVED} "
        )),
        "{log}"
    );
    let bytes = std::fs::read(host.file()).expect("the providers file reads");
    assert_eq!(
        lines(&log, "providers_reloaded"),
        [format!("providers_reloaded digest={}", sha256(&bytes))],
        "{log}"
    );
    // No scale_down: the gateway sent nothing to Runpod about the pod.
    assert!(runpod.naming("podId").is_empty(), "{:?}", runpod.seen());
    for key in [RUNPOD_KEY, POD_KEY] {
        assert!(!log.contains(key), "the log holds a key: {log}");
    }
}
