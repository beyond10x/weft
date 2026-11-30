//! `story:runpod-idle-scale-down`: the runpod provider entry names `pods` (a pod id and the model
//! `<name>@<version>` it serves) and `scale_down` (`enabled`, `idle_seconds`, `resume_seconds`).
//! The gateway routes a pod's model to the pod's OpenAI-compatible endpoint; with `scale_down`
//! enabled it stops the pod (`podStop`) after `idle_seconds` without a request, and a request for a
//! stopped pod resumes it (`podResume`) once and waits for it. Without `scale_down`, or with
//! `enabled: false`, it never stops or resumes a pod. No pod is created.
//!
//! Runpod's GraphQL API is a stub of this test process on loopback ([`Runpod`]), and so is the pod
//! ([`Pod`]): it answers only while it is up, which a `podStop` ends and a `podResume` starts again
//! after a delay. No request leaves loopback; no model is called.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use weft_platform::providers::{parse_config, runpod};
use weft_testkit::local_runtime_stub::LocalStub;
use weft_testkit::TempDir;
use weft_testkit::{http_json, model_gateway};

use crate::model_gateway_host::{get, post, Program, GATEWAY, POOL};

/// How long one of `idle_seconds` and `resume_seconds` lasts in the gateways of these cases
/// (`model_gateway::SECOND_VARIABLE`; the product's is a second): `idle_seconds: 1` stops a pod
/// after a quarter of a second (`story:test-step-timer-waits`).
const SECOND: Duration = Duration::from_millis(250);

/// How often the gateways of these cases check their pods (`model_gateway::POD_TICK_VARIABLE`;
/// the product's is 200 ms).
const POD_TICK: Duration = Duration::from_millis(50);

/// The name of the Runpod key in the providers file, and the gateway's variable of it.
const SECRET_NAME: &str = "runpod-test-key";
const SECRET_VARIABLE: &str = "RUNPOD_TEST_KEY";
const SECRET_VALUE: &str = "runpod-value-5c1e";

/// The pod: up while it serves, a recorder of its chat calls.
struct Pod {
    up: Arc<AtomicBool>,
    chat: Arc<LocalStub>,
    /// The chat calls it got while it was not up.
    chat_while_down: Arc<AtomicUsize>,
    base_url: String,
}

impl Pod {
    /// A pod on loopback, up or not: its `/v1/models` answers `200` and its
    /// `/v1/chat/completions` a completion while it is up, and every path `502` while it is not,
    /// as Runpod's proxy answers for a pod that is not running.
    fn start(up: bool) -> Self {
        Self::start_keyed(up, None)
    }

    /// The pod of [`Pod::start`] whose server, like vLLM started with an API key, answers `401` to
    /// any request without `Authorization: Bearer <key>` when `key` is given.
    fn start_keyed(up: bool, key: Option<&'static str>) -> Self {
        let up = Arc::new(AtomicBool::new(up));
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
            if let Some(key) = key {
                if request.header("authorization") != Some(format!("Bearer {key}").as_str()) {
                    return http_json::Response::json(401, &json!({"error": "Unauthorized"}));
                }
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

/// What the Runpod stub does after a `podResume`.
#[derive(Debug, Clone, Copy)]
enum Resume {
    /// The pod is up after this delay.
    After(Duration),
    /// The pod never comes up.
    Never,
}

/// What the Runpod stub answers to the pod's status query.
#[derive(Debug, Clone, Copy)]
enum Status {
    /// The pod's state: `RUNNING` while it is up, `EXITED` while it is not.
    FromPod,
    /// `RUNNING`, whether the pod is up or not.
    AlwaysRunning,
}

/// The Runpod stub: records the GraphQL text of each request with the bearer [`SECRET_VALUE`],
/// answers the status query `pod(input: {podId})` as [`Status`] says, `podStop` (and takes the pod
/// down) and `podResume` (and brings it up as [`Resume`] says), and refuses anything else.
struct Runpod {
    url: String,
    queries: Arc<Mutex<Vec<String>>>,
}

impl Runpod {
    fn start(pod: &Pod, resume: Resume) -> Self {
        Self::start_with(pod, resume, Status::FromPod)
    }

    fn start_with(pod: &Pod, resume: Resume, status: Status) -> Self {
        let queries = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&queries);
        let up = Arc::clone(&pod.up);
        let address = http_json::serve("127.0.0.1:0", move |request| {
            let body: Value = serde_json::from_slice(&request.body).unwrap_or(Value::Null);
            let query = if request.path.starts_with("/v2/") {
                format!("{} {}", request.method, request.path)
            } else {
                body["query"].as_str().unwrap_or_default().to_owned()
            };
            let bearer = format!("Bearer {SECRET_VALUE}");
            if request.header("authorization") != Some(bearer.as_str()) {
                return http_json::Response::json(
                    401,
                    &json!({"errors": [{"message": "Unauthorized"}]}),
                );
            }
            seen.lock().expect("the record locks").push(query.clone());
            let answer = if query.contains("podStop") {
                up.store(false, Ordering::SeqCst);
                json!({"data": {"podStop": {"id": "pod-a", "desiredStatus": "EXITED"}}})
            } else if query.contains("podResume") {
                if let Resume::After(delay) = resume {
                    let up = Arc::clone(&up);
                    std::thread::spawn(move || {
                        std::thread::sleep(delay);
                        up.store(true, Ordering::SeqCst);
                    });
                }
                json!({"data": {"podResume": {"id": "pod-a", "desiredStatus": "RUNNING"}}})
            } else if query.contains("pod(input:") {
                let running = match status {
                    Status::FromPod => up.load(Ordering::SeqCst),
                    Status::AlwaysRunning => true,
                };
                let desired = if running { "RUNNING" } else { "EXITED" };
                json!({"data": {"pod": {"id": "pod-a", "desiredStatus": desired}}})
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
            queries,
        }
    }

    fn queries(&self) -> Vec<String> {
        self.queries.lock().expect("the record locks").clone()
    }

    /// How many of the queries name `mutation`.
    fn count(&self, mutation: &str) -> usize {
        self.queries()
            .iter()
            .filter(|query| query.contains(mutation))
            .count()
    }

    /// Waits up to `limit` until `mutation` was sent `n` times.
    fn wait_for(&self, mutation: &str, n: usize, limit: Duration) {
        let deadline = Instant::now() + limit;
        while self.count(mutation) < n {
            assert!(
                Instant::now() < deadline,
                "{mutation} not sent {n} times within {limit:?}: {:?}",
                self.queries()
            );
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// No query created a pod.
    fn assert_no_pod_created(&self) {
        for query in self.queries() {
            assert!(
                !query.contains("podFindAndDeployOnDemand")
                    && !query.contains("podTerminate")
                    && !query.starts_with("POST /v2/pods"),
                "{query}"
            );
        }
    }
}

/// A runpod entry named `name` whose queries go to `runpod` and whose pod `pod-a` serves `model`
/// at `pod`, with `scale_down` when it is not null.
fn entry(name: &str, runpod: &Runpod, model: &str, pod: &Pod, scale_down: &Value) -> Value {
    let mut settings = json!({
        "base_url": runpod.url,
        "pods": [{"id": "pod-a", "model": model, "base_url": pod.base_url}],
    });
    if !scale_down.is_null() {
        settings["scale_down"] = scale_down.clone();
    }
    json!({
        "name": name, "adapter": "runpod", "contributes": ["machines"],
        "secret": SECRET_NAME, "settings": settings,
    })
}

/// A pool with no member and a gateway over the providers file of `entries`, the Runpod key in
/// its environment.
struct Host {
    dir: TempDir,
    _pool: Program,
    gateway: Program,
}

impl Host {
    fn start(entries: &[Value]) -> Self {
        Self::start_with(entries, &[(SECRET_VARIABLE, SECRET_VALUE)])
    }

    /// The host of [`Host::start`] with `envs` as the gateway's environment for the Runpod key,
    /// beside the gateway's test timers: one of `idle_seconds` and `resume_seconds` lasts
    /// [`SECOND`], and the pods are checked every [`POD_TICK`].
    fn start_with(entries: &[Value], envs: &[(&str, &str)]) -> Self {
        let second = SECOND.as_millis().to_string();
        let tick = POD_TICK.as_millis().to_string();
        let envs: Vec<(&str, &str)> = envs
            .iter()
            .copied()
            .chain([
                (model_gateway::SECOND_VARIABLE, second.as_str()),
                (model_gateway::POD_TICK_VARIABLE, tick.as_str()),
            ])
            .collect();
        let envs = envs.as_slice();
        let dir = TempDir::new();
        let providers = dir.path().join("providers.json");
        std::fs::write(&providers, Value::from(entries.to_vec()).to_string())
            .expect("the providers file writes");
        let members = dir.path().join("members.json");
        std::fs::write(&members, "[]").expect("the members file writes");
        let pool = Program::start(
            POOL,
            &words(&[
                "--listen",
                "127.0.0.1:0",
                "--members",
                &members.display().to_string(),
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
                "http://127.0.0.1:9",
                "--providers",
                &providers.display().to_string(),
            ]),
            envs,
            dir.path().join("gateway.log"),
        );
        Self {
            dir,
            _pool: pool,
            gateway,
        }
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
        let path: PathBuf = self.dir.path().join("gateway.log");
        std::fs::read_to_string(path).expect("the gateway log reads")
    }
}

fn words(words: &[&str]) -> Vec<String> {
    words.iter().map(|word| word.to_string()).collect()
}

/// The lines of `log` that start with `word`.
fn lines<'a>(log: &'a str, word: &str) -> Vec<&'a str> {
    log.lines().filter(|line| line.starts_with(word)).collect()
}

/// Acceptance 1: a request for the pod's model is answered through the pod (its `<name>` as the
/// model of the chat call, no Runpod key sent to the pod), counted in `/stats` and listed in
/// `/models`; after `idle_seconds` (1, a [`SECOND`] here) without a request the Runpod stub
/// records one `podStop` of that pod, sooner than a second of the product's after the answer, and
/// one log line names the pod, the model, the reason and the idle time.
#[test]
fn a_request_goes_through_the_pod_and_an_idle_pod_is_stopped_once() {
    let pod = Pod::start(true);
    let runpod = Runpod::start(&pod, Resume::Never);
    let host = Host::start(&[entry(
        "runpod",
        &runpod,
        "m@1",
        &pod,
        &json!({"enabled": true, "idle_seconds": 1}),
    )]);

    let (status, answer) = host.invoke("m@1", "hello pod");
    let answered = Instant::now();
    assert_eq!(status, 200, "invoke: {answer}");
    assert_eq!(answer["output"], "local:hello pod", "{answer}");
    let calls = pod.chat.calls();
    assert_eq!(calls.len(), 1, "{calls:?}");
    assert_eq!(
        calls[0].model, "m",
        "the pod is called with the model's name"
    );
    assert_eq!(calls[0].authorization, None, "no key goes to the pod");

    let (status, models) = get(&host.gateway.url(), "/models");
    assert_eq!(status, 200, "{models}");
    assert_eq!(
        models,
        json!({"models": [{"name": "m", "version": "1", "upstream": "hosted"}]})
    );
    let (status, stats) = get(&host.gateway.url(), "/stats");
    assert_eq!(status, 200, "{stats}");
    assert_eq!(stats["by_route"]["hosted"]["success"], 1, "{stats}");
    assert_eq!(stats["recent"][0]["model"], "m@1", "{stats}");

    runpod.wait_for("podStop", 1, Duration::from_secs(5));
    let stopped_after = answered.elapsed();
    assert!(
        stopped_after < Duration::from_secs(1),
        "the pod was stopped {stopped_after:?} after its last request: the gateway counted a second of the product's, not the harness's {SECOND:?}"
    );
    // A second idle period passes: the stopped pod is not stopped again.
    std::thread::sleep(SECOND * 3 / 2 + POD_TICK * 2);
    let queries = runpod.queries();
    assert_eq!(runpod.count("podStop"), 1, "{queries:?}");
    assert_eq!(runpod.count("podResume"), 0, "{queries:?}");
    // The status read at start (if any) comes first; the one stop names the pod.
    let stop = queries
        .iter()
        .find(|query| query.contains("podStop"))
        .expect("a stop");
    assert!(
        stop.contains(r#"podStop(input: {podId: "pod-a"})"#),
        "{stop}"
    );
    runpod.assert_no_pod_created();

    let log = host.log();
    let stopped = lines(&log, "pod_stopped");
    assert_eq!(stopped.len(), 1, "{log}");
    assert!(
        stopped[0].contains("pod=pod-a model=m@1 reason=idle idle_seconds=1"),
        "{log}"
    );
    for secret in [SECRET_VALUE, "hello pod"] {
        assert!(!log.contains(secret), "the log holds {secret:?}: {log}");
    }
}

/// Acceptance 2: a request for a stopped pod sends one `podResume` (with the pod's id and its GPU
/// count), waits until the pod answers, and is answered; two concurrent requests share the one
/// resume. One log line names the resume, with the digest of the providers file that routed it
/// (`story:gateway-reloads-pods`, outcome 2).
#[test]
fn a_stopped_pod_is_resumed_once_for_two_concurrent_requests() {
    let pod = Pod::start(true);
    let up_after = Duration::from_millis(200);
    let runpod = Runpod::start(&pod, Resume::After(up_after));
    let host = Arc::new(Host::start(&[entry(
        "runpod",
        &runpod,
        "m@1",
        &pod,
        &json!({"enabled": true, "idle_seconds": 1, "resume_seconds": 10}),
    )]));
    // No request: the pod is stopped after its idle time.
    runpod.wait_for("podStop", 1, Duration::from_secs(5));
    assert!(!pod.up.load(Ordering::SeqCst));

    let started = Instant::now();
    let threads: Vec<_> = ["first", "second"]
        .into_iter()
        .map(|input| {
            let host = Arc::clone(&host);
            std::thread::spawn(move || host.invoke("m@1", input))
        })
        .collect();
    for thread in threads {
        let (status, answer) = thread.join().expect("the request thread ends");
        assert_eq!(status, 200, "invoke: {answer}");
    }
    assert!(
        started.elapsed() >= up_after,
        "answered before the pod was up"
    );
    let queries = runpod.queries();
    assert_eq!(runpod.count("podResume"), 1, "{queries:?}");
    let resume = queries
        .iter()
        .find(|query| query.contains("podResume"))
        .expect("a resume");
    assert!(
        resume.contains(r#"podResume(input: {podId: "pod-a", gpuCount: 1})"#),
        "{resume}"
    );
    assert_eq!(pod.chat.calls().len(), 2);
    runpod.assert_no_pod_created();

    let log = host.log();
    let resumed = lines(&log, "pod_resumed");
    assert_eq!(resumed.len(), 1, "{log}");
    assert!(
        resumed[0].contains("pod=pod-a model=m@1 reason=request idle_seconds="),
        "{log}"
    );
    let file = std::fs::read(host.dir.path().join("providers.json")).expect("the file reads");
    assert!(
        resumed[0].ends_with(&format!(
            " providers_digest={}",
            crate::gateway_reloads_pods::sha256(&file)
        )),
        "{log}"
    );
}

/// Acceptance 3: a pod that does not answer within `resume_seconds` (1, a [`SECOND`] here) after
/// its resume gives `503` with the error `pod_starting`, well before the 5 s one check of a resumed
/// pod may wait.
#[test]
fn a_pod_that_does_not_answer_within_resume_seconds_gives_pod_starting() {
    let pod = Pod::start(true);
    let runpod = Runpod::start(&pod, Resume::Never);
    let host = Host::start(&[entry(
        "runpod",
        &runpod,
        "m@1",
        &pod,
        &json!({"enabled": true, "idle_seconds": 1, "resume_seconds": 1}),
    )]);
    runpod.wait_for("podStop", 1, Duration::from_secs(5));

    let started = Instant::now();
    let (status, answer) = host.invoke("m@1", "anyone there");
    let waited = started.elapsed();
    assert_eq!(status, 503, "{answer}");
    assert_eq!(answer, json!({"error": "pod_starting"}));
    assert!(
        waited >= SECOND && waited < Duration::from_secs(5),
        "{waited:?}"
    );
    assert_eq!(runpod.count("podResume"), 1, "{:?}", runpod.queries());
    assert!(pod.chat.calls().is_empty());
    runpod.assert_no_pod_created();
}

/// The gateway does not take a pod to run at start: with `scale_down` enabled it reads the pod's
/// `desiredStatus` once (`pod(input: {podId})`). A pod that reads `EXITED` is resumed by the first
/// request (one `podResume`), which waits for it and is answered, without calling the pod while
/// it is down.
#[test]
fn a_pod_that_reads_stopped_at_start_is_resumed_once_by_the_first_request() {
    let pod = Pod::start(false);
    let runpod = Runpod::start(&pod, Resume::After(Duration::from_millis(300)));
    let host = Host::start(&[entry(
        "runpod",
        &runpod,
        "m@1",
        &pod,
        &json!({"enabled": true, "idle_seconds": 60, "resume_seconds": 10}),
    )]);
    runpod.wait_for("pod(input:", 1, Duration::from_secs(5));
    let deadline = Instant::now() + Duration::from_secs(5);
    while lines(&host.log(), "pod_status").is_empty() {
        assert!(
            Instant::now() < deadline,
            "no pod_status line: {}",
            host.log()
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    let status_query = runpod
        .queries()
        .into_iter()
        .find(|query| query.contains("pod(input:"))
        .expect("a status query");
    assert!(
        status_query.contains(r#"pod(input: {podId: "pod-a"}) { id desiredStatus }"#),
        "{status_query}"
    );
    assert!(
        lines(&host.log(), "pod_status")[0].contains("pod=pod-a model=m@1 desired_status=EXITED"),
        "{}",
        host.log()
    );

    let (status, answer) = host.invoke("m@1", "wake up");
    assert_eq!(status, 200, "{answer}");
    assert_eq!(answer["output"], "local:wake up", "{answer}");
    assert_eq!(runpod.count("podResume"), 1, "{:?}", runpod.queries());
    assert_eq!(
        pod.chat_while_down.load(Ordering::SeqCst),
        0,
        "the pod was called while it was down"
    );
    assert_eq!(lines(&host.log(), "pod_resumed").len(), 1, "{}", host.log());
    runpod.assert_no_pod_created();
}

/// The fallback: a pod Runpod reads as `RUNNING` that does not answer (the proxy's `502`) is
/// resumed instead of failing `pod_failed`: two concurrent requests share one `podResume`, wait
/// for the pod and are answered.
#[test]
fn a_pod_that_does_not_answer_is_resumed_once_instead_of_failing() {
    let pod = Pod::start(false);
    let runpod = Runpod::start_with(
        &pod,
        Resume::After(Duration::from_millis(300)),
        Status::AlwaysRunning,
    );
    let host = Arc::new(Host::start(&[entry(
        "runpod",
        &runpod,
        "m@1",
        &pod,
        &json!({"enabled": true, "idle_seconds": 60, "resume_seconds": 10}),
    )]));
    runpod.wait_for("pod(input:", 1, Duration::from_secs(5));

    let threads: Vec<_> = ["first", "second"]
        .into_iter()
        .map(|input| {
            let host = Arc::clone(&host);
            std::thread::spawn(move || host.invoke("m@1", input))
        })
        .collect();
    for thread in threads {
        let (status, answer) = thread.join().expect("the request thread ends");
        assert_eq!(status, 200, "invoke: {answer}");
    }
    assert_eq!(runpod.count("podResume"), 1, "{:?}", runpod.queries());
    assert_eq!(pod.chat.calls().len(), 2);
    let log = host.log();
    assert_eq!(lines(&log, "pod_resumed").len(), 1, "{log}");
    assert!(lines(&log, "pod_failed").is_empty(), "{log}");
    runpod.assert_no_pod_created();
}

/// Acceptance 4: with `scale_down` absent, and with `enabled: false`, no pod is stopped after the
/// idle time, and a request for a pod that does not answer is not resumed: it fails `502`
/// `pod_failed`.
#[test]
fn without_scale_down_or_with_it_disabled_no_pod_is_stopped_or_resumed() {
    let absent = Pod::start(true);
    let disabled = Pod::start(true);
    let runpod = Runpod::start(&absent, Resume::After(Duration::ZERO));
    let host = Host::start(&[
        entry("runpod-absent", &runpod, "a@1", &absent, &Value::Null),
        entry(
            "runpod-disabled",
            &runpod,
            "d@1",
            &disabled,
            &json!({"enabled": false, "idle_seconds": 1}),
        ),
    ]);
    for model in ["a@1", "d@1"] {
        let (status, answer) = host.invoke(model, "hi");
        assert_eq!(status, 200, "{model}: {answer}");
    }
    // Past the idle time (1, a SECOND here) and a few checks of the gateway (every POD_TICK): an
    // enabled pod would have been stopped by then.
    std::thread::sleep(SECOND * 3 / 2 + POD_TICK * 2);
    for model in ["a@1", "d@1"] {
        let (status, answer) = host.invoke(model, "still there");
        assert_eq!(status, 200, "{model}: {answer}");
    }

    absent.up.store(false, Ordering::SeqCst);
    disabled.up.store(false, Ordering::SeqCst);
    for model in ["a@1", "d@1"] {
        let (status, answer) = host.invoke(model, "down");
        assert_eq!(status, 502, "{model}: {answer}");
        assert_eq!(answer, json!({"error": "pod_failed"}), "{model}");
    }
    assert_eq!(runpod.queries(), Vec::<String>::new(), "no call to Runpod");
    let log = host.log();
    assert!(lines(&log, "pod_stopped").is_empty(), "{log}");
    assert!(lines(&log, "pod_resumed").is_empty(), "{log}");
}

/// Acceptance 5: `pods` and `scale_down` are read at load: `enabled: true` without `idle_seconds`
/// is refused, and so are an `idle_seconds` that is not a positive whole number, a key either
/// does not know, a pod without an id, a model that is not `<name>@<version>`, a model or pod id
/// named twice, and a pod `base_url` that is not `http://` or `https://`. Absent, `scale_down` is
/// disabled with `resume_seconds` 300; a pod without `base_url` is reached through Runpod's proxy.
#[test]
fn pods_and_scale_down_are_read_at_load_and_enabled_without_idle_seconds_is_refused() {
    let with = |settings: Value| {
        json!([{"name": "runpod", "adapter": "runpod", "contributes": ["machines"],
            "secret": "s", "settings": settings}])
        .to_string()
    };
    let pods = json!([{"id": "pod-a", "model": "m@1"}]);

    let read = parse_config(&with(json!({"pods": pods}))).expect("pods without scale_down read");
    let settings = runpod::Settings::read(0, &read[0].settings).expect("the settings read");
    assert_eq!(settings.pods.len(), 1);
    assert_eq!(settings.pods[0].id, "pod-a");
    assert_eq!(settings.pods[0].model, "m@1");
    assert_eq!(settings.pods[0].gpu_count, 1);
    assert_eq!(
        settings.pods[0].endpoint(),
        "https://pod-a-8000.proxy.runpod.net/v1"
    );
    assert_eq!(
        settings.scale_down,
        runpod::ScaleDown {
            enabled: false,
            idle_seconds: None,
            resume_seconds: 300
        }
    );
    let read = parse_config(&with(json!({"pods": pods,
        "scale_down": {"enabled": true, "idle_seconds": 600, "resume_seconds": 120}})))
    .expect("scale_down reads");
    let settings = runpod::Settings::read(0, &read[0].settings).expect("the settings read");
    assert_eq!(
        settings.scale_down,
        runpod::ScaleDown {
            enabled: true,
            idle_seconds: Some(600),
            resume_seconds: 120
        }
    );

    for (settings, field) in [
        (
            json!({"pods": pods, "scale_down": {"enabled": true}}),
            "settings.scale_down.idle_seconds",
        ),
        (
            json!({"pods": pods, "scale_down": {"enabled": true, "idle_seconds": 0}}),
            "settings.scale_down.idle_seconds",
        ),
        (
            json!({"pods": pods, "scale_down": {"enabled": true, "idle_seconds": "60"}}),
            "settings.scale_down.idle_seconds",
        ),
        (
            json!({"pods": pods, "scale_down": {"enabled": true, "idle_seconds": 1.5}}),
            "settings.scale_down.idle_seconds",
        ),
        (
            json!({"pods": pods, "scale_down": {"enabled": "yes", "idle_seconds": 60}}),
            "settings.scale_down.enabled",
        ),
        (
            json!({"pods": pods, "scale_down": {"enabled": true, "idle_seconds": 60, "resume_seconds": 0}}),
            "settings.scale_down.resume_seconds",
        ),
        (
            json!({"pods": pods, "scale_down": {"enabled": true, "idle_seconds": 60, "terminate": true}}),
            "settings.scale_down.terminate",
        ),
        (
            json!({"pods": pods, "scale_down": true}),
            "settings.scale_down",
        ),
        (json!({"pods": {"id": "pod-a"}}), "settings.pods"),
        (json!({"pods": [{"model": "m@1"}]}), "settings.pods[0].id"),
        (
            json!({"pods": [{"id": "pod a", "model": "m@1"}]}),
            "settings.pods[0].id",
        ),
        (json!({"pods": [{"id": "pod-a"}]}), "settings.pods[0].model"),
        (
            json!({"pods": [{"id": "pod-a", "model": "m"}]}),
            "settings.pods[0].model",
        ),
        (
            json!({"pods": [{"id": "pod-a", "model": "m@"}]}),
            "settings.pods[0].model",
        ),
        (
            json!({"pods": [{"id": "pod-a", "model": "m@1", "base_url": "ftp://x"}]}),
            "settings.pods[0].base_url",
        ),
        (
            json!({"pods": [{"id": "pod-a", "model": "m@1", "gpu_count": 0}]}),
            "settings.pods[0].gpu_count",
        ),
        (
            json!({"pods": [{"id": "pod-a", "model": "m@1", "gpu_type_id": "x"}]}),
            "settings.pods[0].gpu_type_id",
        ),
        (
            json!({"pods": [{"id": "pod-a", "model": "m@1"}, {"id": "pod-b", "model": "m@1"}]}),
            "settings.pods[1].model",
        ),
        (
            json!({"pods": [{"id": "pod-a", "model": "m@1"}, {"id": "pod-a", "model": "n@1"}]}),
            "settings.pods[1].id",
        ),
    ] {
        let text = with(settings.clone());
        let refused = parse_config(&text).expect_err(&text);
        assert_eq!(refused.field, field, "{settings}: {refused}");
    }
}

/// The Runpod key of the local weft's providers file (`story:runpod-key-to-gateway`): the secret
/// `runpod-api-key`, read by the gateway from `RUNPOD_API_KEY`.
const LOCAL_SECRET: &str = "runpod-api-key";
const LOCAL_VARIABLE: &str = "RUNPOD_API_KEY";

/// A runpod entry of the local weft: [`entry`] with the secret [`LOCAL_SECRET`] and `scale_down`
/// enabled at an idle time of 1 s.
fn local_entry(runpod: &Runpod, pod: &Pod) -> Value {
    let mut local = entry(
        "runpod",
        runpod,
        "m@1",
        pod,
        &json!({"enabled": true, "idle_seconds": 1}),
    );
    local["secret"] = json!(LOCAL_SECRET);
    local
}

/// Waits up to `limit` until the gateway's log has a line that starts with `word`; the log.
fn wait_log(host: &Host, word: &str, limit: Duration) -> String {
    let deadline = Instant::now() + limit;
    loop {
        let log = host.log();
        if !lines(&log, word).is_empty() {
            return log;
        }
        assert!(
            Instant::now() < deadline,
            "no {word} within {limit:?}: {log}"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// `story:runpod-key-to-gateway`, acceptance 2, with the key: `RUNPOD_API_KEY` set, the idle stop
/// reaches the Runpod stub with it (the stub records only a request that carries the key), the pod
/// is stopped and one line `pod_stopped` names it; the log holds no value.
#[test]
fn with_runpod_api_key_set_an_idle_stop_sends_the_key() {
    let pod = Pod::start(true);
    let runpod = Runpod::start(&pod, Resume::Never);
    let host = Host::start_with(
        &[local_entry(&runpod, &pod)],
        &[(LOCAL_VARIABLE, SECRET_VALUE)],
    );

    runpod.wait_for("podStop", 1, Duration::from_secs(5));
    let log = wait_log(&host, "pod_stopped", Duration::from_secs(5));
    assert!(!pod.up.load(Ordering::SeqCst), "the pod is stopped");
    assert!(
        lines(&log, "pod_stopped")[0].contains("pod=pod-a model=m@1 reason=idle"),
        "{log}"
    );
    assert!(lines(&log, "pod_stop_failed").is_empty(), "{log}");
    assert!(!log.contains(SECRET_VALUE), "the log holds the key: {log}");
}

/// `story:runpod-key-to-gateway`, acceptance 2, without the key: `RUNPOD_API_KEY` empty (so a
/// value in the test's own environment does not count), the idle stop sends nothing to Runpod and
/// logs `pod_stop_failed` naming the variable, and the pod keeps running.
#[test]
fn without_runpod_api_key_an_idle_stop_logs_pod_stop_failed_naming_it() {
    let pod = Pod::start(true);
    let runpod = Runpod::start(&pod, Resume::Never);
    let host = Host::start_with(&[local_entry(&runpod, &pod)], &[(LOCAL_VARIABLE, "")]);

    let log = wait_log(&host, "pod_stop_failed", Duration::from_secs(5));
    assert!(
        lines(&log, "pod_stop_failed")[0]
            .contains("pod=pod-a model=m@1 reason=idle credential_missing variable=RUNPOD_API_KEY"),
        "{log}"
    );
    assert_eq!(
        runpod.queries(),
        Vec::<String>::new(),
        "no call carried a key"
    );
    assert!(pod.up.load(Ordering::SeqCst), "the pod keeps running");
    assert!(lines(&log, "pod_stopped").is_empty(), "{log}");
}

/// The pod's vLLM key of `story:runpod-pod-command`: the secret a pod entry names as
/// `key_secret`, read by the gateway from its variable.
const POD_KEY_SECRET: &str = "pod-a-vllm-key";
const POD_KEY_VARIABLE: &str = "POD_A_VLLM_KEY";
const POD_KEY_VALUE: &str = "pod-key-value-8e21";

/// A runpod entry named `name` whose pod `id` serves `model` at `pod`, naming `key_secret` when
/// it is given, with `scale_down` when it is not null.
fn keyed_entry(
    name: &str,
    runpod: &Runpod,
    id: &str,
    model: &str,
    pod: &Pod,
    key_secret: Option<&str>,
    scale_down: &Value,
) -> Value {
    let mut entry = entry(name, runpod, model, pod, scale_down);
    entry["settings"]["pods"][0]["id"] = json!(id);
    if let Some(key_secret) = key_secret {
        entry["settings"]["pods"][0]["key_secret"] = json!(key_secret);
    }
    entry
}

/// `story:runpod-pod-command`, acceptance 2: a pod entry that names `key_secret` gets
/// `Authorization: Bearer <key>` from the variable of that secret on its chat call; a pod entry
/// without it gets no `Authorization` header. The log holds no value.
#[test]
fn a_pod_naming_key_secret_gets_the_bearer_key_and_one_without_gets_none() {
    let keyed = Pod::start_keyed(true, Some(POD_KEY_VALUE));
    let open = Pod::start(true);
    let runpod = Runpod::start(&keyed, Resume::Never);
    let host = Host::start_with(
        &[
            keyed_entry(
                "runpod-keyed",
                &runpod,
                "pod-a",
                "k@1",
                &keyed,
                Some(POD_KEY_SECRET),
                &Value::Null,
            ),
            keyed_entry(
                "runpod-open",
                &runpod,
                "pod-b",
                "o@1",
                &open,
                None,
                &Value::Null,
            ),
        ],
        &[
            (SECRET_VARIABLE, SECRET_VALUE),
            (POD_KEY_VARIABLE, POD_KEY_VALUE),
        ],
    );
    for model in ["k@1", "o@1"] {
        let (status, answer) = host.invoke(model, "hello");
        assert_eq!(status, 200, "{model}: {answer}");
    }
    let calls = keyed.chat.calls();
    assert_eq!(calls.len(), 1, "{calls:?}");
    assert_eq!(
        calls[0].authorization.as_deref(),
        Some(format!("Bearer {POD_KEY_VALUE}").as_str())
    );
    let calls = open.chat.calls();
    assert_eq!(calls.len(), 1, "{calls:?}");
    assert_eq!(calls[0].authorization, None, "no key goes to the open pod");
    assert!(!host.log().contains(POD_KEY_VALUE), "{}", host.log());
    assert_eq!(runpod.queries(), Vec::<String>::new(), "no call to Runpod");
}

/// A pod whose `key_secret` variable is empty is not called: the request answers `500`
/// `credential_missing` naming the secret and the variable, never a value.
#[test]
fn a_pod_whose_key_variable_is_empty_answers_credential_missing_without_calling_it() {
    let keyed = Pod::start_keyed(true, Some(POD_KEY_VALUE));
    let runpod = Runpod::start(&keyed, Resume::Never);
    let host = Host::start_with(
        &[keyed_entry(
            "runpod",
            &runpod,
            "pod-a",
            "k@1",
            &keyed,
            Some(POD_KEY_SECRET),
            &Value::Null,
        )],
        &[(SECRET_VARIABLE, SECRET_VALUE), (POD_KEY_VARIABLE, "")],
    );
    let (status, answer) = host.invoke("k@1", "hello");
    assert_eq!(status, 500, "{answer}");
    assert_eq!(
        answer,
        json!({"error": "credential_missing", "secret": POD_KEY_SECRET, "variable": POD_KEY_VARIABLE})
    );
    assert!(keyed.chat.calls().is_empty(), "the pod was called");
}

/// With `scale_down`, a stopped pod that names `key_secret` is resumed and its readiness check
/// (`GET <endpoint>/models`, which a vLLM server with a key refuses without it) carries the key, so
/// the request is answered rather than waiting into `pod_starting`.
#[test]
fn a_resumed_pod_naming_key_secret_gets_the_key_on_its_readiness_check() {
    let keyed = Pod::start_keyed(false, Some(POD_KEY_VALUE));
    let runpod = Runpod::start(&keyed, Resume::After(Duration::from_millis(200)));
    let host = Host::start_with(
        &[keyed_entry(
            "runpod",
            &runpod,
            "pod-a",
            "k@1",
            &keyed,
            Some(POD_KEY_SECRET),
            &json!({"enabled": true, "idle_seconds": 60, "resume_seconds": 5}),
        )],
        &[
            (SECRET_VARIABLE, SECRET_VALUE),
            (POD_KEY_VARIABLE, POD_KEY_VALUE),
        ],
    );
    runpod.wait_for("pod(input:", 1, Duration::from_secs(5));
    wait_log(&host, "pod_status", Duration::from_secs(5));
    let (status, answer) = host.invoke("k@1", "wake up");
    assert_eq!(status, 200, "{answer}");
    assert_eq!(runpod.count("podResume"), 1, "{:?}", runpod.queries());
    assert_eq!(keyed.chat.calls().len(), 1);
}

/// `key_secret` is read at load: a secret name that is not a DNS label (a-z, 0-9, `-` inside) is
/// refused with the field; a valid one is the pod's.
#[test]
fn a_pods_key_secret_is_read_at_load_and_a_name_that_is_no_dns_label_is_refused() {
    let with = |pod: Value| {
        json!([{"name": "runpod", "adapter": "runpod", "contributes": ["machines"],
            "secret": "s", "settings": {"pods": [pod]}}])
        .to_string()
    };
    let read = parse_config(&with(
        json!({"id": "pod-a", "model": "m@1", "key_secret": POD_KEY_SECRET}),
    ))
    .expect("key_secret reads");
    let settings = runpod::Settings::read(0, &read[0].settings).expect("the settings read");
    assert_eq!(settings.pods[0].key_secret.as_deref(), Some(POD_KEY_SECRET));
    let read = parse_config(&with(json!({"id": "pod-a", "model": "m@1"}))).expect("reads");
    let settings = runpod::Settings::read(0, &read[0].settings).expect("the settings read");
    assert_eq!(settings.pods[0].key_secret, None);
    for key_secret in [
        json!(""),
        json!("Pod-Key"),
        json!("-key"),
        json!("key-"),
        json!("pod key"),
        json!(7),
    ] {
        let text = with(json!({"id": "pod-a", "model": "m@1", "key_secret": key_secret}));
        let refused = parse_config(&text).expect_err(&text);
        assert_eq!(
            refused.field, "settings.pods[0].key_secret",
            "{key_secret}: {refused}"
        );
    }
}
