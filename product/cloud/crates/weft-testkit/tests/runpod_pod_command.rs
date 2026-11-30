//! `story:runpod-pod-command`: `weft runpod pods|start|stop|terminate`, the operator's command for
//! a secure Runpod pod whose vLLM server takes an API key.
//!
//! Runpod's GraphQL API and its REST API v2 are a stub of this test process on loopback
//! ([`Stub`]): it records the method, the path, the body and the `Authorization` header of every
//! request and answers the documented shapes. No request leaves loopback; no pod is started
//! anywhere.

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};
use weft_testkit::http_json;
use weft_testkit::local_runtime_stub::LocalStub;
use weft_testkit::TempDir;

use crate::model_gateway_host::{post, Program, GATEWAY, POOL};

/// The Runpod key of these tests: only in a file or on standard input, never in an output.
const RUNPOD_KEY: &str = "rp-test-key-91d0";

/// The vLLM key of these tests: in the deploy's `env` only, never in an output.
const VLLM_KEY: &str = "vllm-test-key-4be2";

/// The pod id the stub answers.
const POD_ID: &str = "pod-x1";

/// The model the start tests serve.
const MODEL: &str = "Qwen/Qwen2.5-32B-Instruct-AWQ";

/// One request the stub got: its method and path, its GraphQL text (empty for a REST call), its
/// body as JSON and its `Authorization` header.
#[derive(Debug, Clone)]
struct Seen {
    method: String,
    path: String,
    query: String,
    body: Value,
    authorization: Option<String>,
}

/// The Runpod stub on loopback.
struct Stub {
    url: String,
    seen: Arc<Mutex<Vec<Seen>>>,
}

impl Stub {
    /// Answers a request with the bearer [`RUNPOD_KEY`]: `POST /v2/pods` (the pod create of the
    /// REST API v2) with `201` and the documented pod, and on `/graphql` by its GraphQL text the
    /// pods of the account, `podStop` and `podTerminate`; `401` to any other bearer.
    fn start() -> Self {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let record = Arc::clone(&seen);
        let address = http_json::serve("127.0.0.1:0", move |request| {
            let body: Value = serde_json::from_slice(&request.body).unwrap_or(Value::Null);
            let query = body["query"].as_str().unwrap_or_default().to_owned();
            let authorization = request.header("authorization").map(str::to_owned);
            record.lock().expect("the record locks").push(Seen {
                method: request.method.clone(),
                path: request.path.clone(),
                query: query.clone(),
                body: body.clone(),
                authorization: authorization.clone(),
            });
            if authorization.as_deref() != Some(format!("Bearer {RUNPOD_KEY}").as_str()) {
                return http_json::Response::json(
                    401,
                    &json!({"errors": [{"message": "Unauthorized"}]}),
                );
            }
            if (request.method.as_str(), request.path.as_str()) == ("POST", "/v2/pods") {
                return http_json::Response::json(
                    201,
                    &json!({
                        "id": POD_ID, "name": body["name"], "image": body["image"],
                        "status": "PROVISIONING", "cloud": "SECURE", "cost": 0.79,
                        "gpu": {"id": body["gpu"]["id"], "count": body["gpu"]["count"],
                                "vcpuCount": 16, "memory": 64}}),
                );
            }
            let answer = if query.contains("myself") && query.contains("pods") {
                json!({"data": {"myself": {"pods": [
                    {"id": "pod-a", "name": "weft-qwen", "desiredStatus": "RUNNING",
                     "gpuCount": 1, "costPerHr": 0.79,
                     "machine": {"gpuDisplayName": "RTX A6000", "secureCloud": true}},
                    {"id": "pod-b", "name": "old\tone", "desiredStatus": "EXITED",
                     "gpuCount": 2, "costPerHr": 0.4,
                     "machine": {"gpuDisplayName": "RTX 3090", "secureCloud": false}}]}}})
            } else if query.contains("podStop") {
                json!({"data": {"podStop": {"id": POD_ID, "desiredStatus": "EXITED"}}})
            } else if query.contains("podTerminate") {
                json!({"data": {"podTerminate": null}})
            } else {
                return http_json::Response::json(
                    400,
                    &json!({"errors": [{"message": "unknown query"}]}),
                );
            };
            http_json::Response::json(200, &answer)
        })
        .expect("the stub listens");
        Self {
            url: format!("http://{address}/graphql"),
            seen,
        }
    }

    fn seen(&self) -> Vec<Seen> {
        self.seen.lock().expect("the record locks").clone()
    }
}

/// A directory with the two key files.
struct Keys {
    dir: TempDir,
}

impl Keys {
    fn new() -> Self {
        let dir = TempDir::new();
        std::fs::write(dir.path().join("runpod.key"), format!("{RUNPOD_KEY}\n"))
            .expect("the key file writes");
        std::fs::write(dir.path().join("vllm.key"), format!("{VLLM_KEY}\n"))
            .expect("the key file writes");
        Self { dir }
    }

    fn runpod(&self) -> String {
        self.path("runpod.key")
    }

    fn vllm(&self) -> String {
        self.path("vllm.key")
    }

    fn path(&self, name: &str) -> String {
        let path: PathBuf = self.dir.path().join(name);
        path.display().to_string()
    }
}

/// `weft runpod <args>`, with `stdin` on standard input.
fn weft(args: &[&str], stdin: &str) -> Output {
    let mut child = Command::new(weft_testkit::control_host_binary())
        .arg("runpod")
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the binary starts");
    child
        .stdin
        .take()
        .expect("stdin is piped")
        .write_all(stdin.as_bytes())
        .expect("stdin writes");
    child.wait_with_output().expect("the binary ends")
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// Neither key is in what the command printed.
fn assert_no_key(output: &Output) {
    for stream in [text(&output.stdout), text(&output.stderr)] {
        for key in [RUNPOD_KEY, VLLM_KEY] {
            assert!(!stream.contains(key), "an output holds a key: {stream}");
        }
    }
}

/// The one request of `seen`, which must be the pod create of Runpod's REST API v2.
fn the_create(seen: &[Seen]) -> &Seen {
    assert_eq!(seen.len(), 1, "one request: {seen:?}");
    let create = &seen[0];
    assert_eq!(
        (create.method.as_str(), create.path.as_str()),
        ("POST", "/v2/pods"),
        "{create:?}"
    );
    assert_eq!(
        create.authorization.as_deref(),
        Some(format!("Bearer {RUNPOD_KEY}").as_str())
    );
    create
}

/// The container argv of a pod create: its `entrypoint`, as words.
fn entrypoint(body: &Value) -> Vec<String> {
    body["entrypoint"]
        .as_array()
        .unwrap_or_else(|| panic!("no entrypoint: {body}"))
        .iter()
        .map(|word| word.as_str().expect("a word").to_owned())
        .collect()
}

/// Acceptance 1 (`story:runpod-pod-command`, `story:runpod-pod-entrypoint`): `start` sends one
/// pod create of Runpod's REST API v2 (`POST /v2/pods`) on the secure cloud whose `entrypoint` is
/// the whole argv of the pod's vLLM server, `vllm serve <model> --host 0.0.0.0 --port 8000
/// --served-model-name <model>`, the given limits, `--generation-config vllm`, and whose `cmd` is
/// `[]`, so the image's own entrypoint and CMD take no part. The environment holds the model, the
/// CUDA allocator setting and the vLLM key (never the argv); the Runpod key is the bearer only. It
/// prints the pod id, the GPU, the cost and the proxy URL, and no key.
#[test]
fn start_sends_one_secure_create_whose_entrypoint_is_the_vllm_argv_and_the_key_in_env() {
    let stub = Stub::start();
    let keys = Keys::new();
    let output = weft(
        &[
            "start",
            "--base-url",
            &stub.url,
            "--key-file",
            &keys.runpod(),
            "--vllm-key-file",
            &keys.vllm(),
            "--gpu",
            "NVIDIA RTX A6000",
            "--model",
            MODEL,
            "--name",
            "weft-qwen",
            "--max-model-len",
            "16384",
            "--max-num-seqs",
            "8",
            "--gpu-memory-utilization",
            "0.92",
            "--volume-gb",
            "80",
            "--container-disk-gb",
            "30",
            "--image",
            "registry.example/vllm-openai:pinned",
        ],
        "",
    );
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_no_key(&output);
    assert_eq!(
        text(&output.stdout),
        format!(
            "pod {POD_ID}\ngpu NVIDIA RTX A6000\ncost_per_hr 0.79\nurl https://{POD_ID}-8000.proxy.runpod.net\n"
        )
    );

    let seen = stub.seen();
    let create = the_create(&seen);
    let argv = [
        "vllm",
        "serve",
        MODEL,
        "--host",
        "0.0.0.0",
        "--port",
        "8000",
        "--served-model-name",
        MODEL,
        "--max-model-len",
        "16384",
        "--max-num-seqs",
        "8",
        "--gpu-memory-utilization",
        "0.92",
        "--generation-config",
        "vllm",
    ];
    assert_eq!(
        create.body,
        json!({
            "name": "weft-qwen",
            "image": "registry.example/vllm-openai:pinned",
            "cloud": "SECURE",
            "gpu": {"id": "NVIDIA RTX A6000", "count": 1},
            "entrypoint": argv,
            "cmd": [],
            "env": {
                "MODEL_NAME": MODEL,
                "PYTORCH_CUDA_ALLOC_CONF": "expandable_segments:True",
                "HF_HOME": "/workspace/huggingface",
                "VLLM_API_KEY": VLLM_KEY,
            },
            "ports": ["8000/http"],
            "disk": 30,
            "mounts": {"persistent": {"size": 80, "path": "/workspace"}},
        })
    );
    let sent = create.body.to_string();
    assert_eq!(
        sent.matches(VLLM_KEY).count(),
        1,
        "the vLLM key is in env only: {sent}"
    );
    assert!(!sent.contains(RUNPOD_KEY), "{sent}");
    assert!(!sent.contains("COMMUNITY"), "{sent}");
}

/// Outcome 1 and 3 (`story:runpod-pod-entrypoint`): without the optional limits the argv is the
/// model, the host, the port, the served model name and `--generation-config vllm`; and the
/// gateway calls the started pod with the very name its `--served-model-name` gave it. The pod is
/// a stub that answers like vLLM: a chat call for any other model is `404`.
#[test]
fn the_gateway_calls_a_started_pod_by_the_name_it_was_served_under() {
    let stub = Stub::start();
    let keys = Keys::new();
    let output = weft(
        &[
            "start",
            "--base-url",
            &stub.url,
            "--key-file",
            &keys.runpod(),
            "--vllm-key-file",
            &keys.vllm(),
            "--gpu",
            "NVIDIA L40S",
            "--model",
            MODEL,
        ],
        "",
    );
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let seen = stub.seen();
    let argv = entrypoint(&the_create(&seen).body);
    assert_eq!(
        argv,
        [
            "vllm",
            "serve",
            MODEL,
            "--host",
            "0.0.0.0",
            "--port",
            "8000",
            "--served-model-name",
            MODEL,
            "--generation-config",
            "vllm",
        ]
    );
    let served = argv[argv
        .iter()
        .position(|word| word == "--served-model-name")
        .expect("a served model name")
        + 1]
    .clone();

    // The pod: vLLM serves only its served model name.
    let chat = Arc::new(LocalStub::new());
    let answered = Arc::clone(&chat);
    let known = served.clone();
    let pod = http_json::serve("127.0.0.1:0", move |request| {
        let body: Value = serde_json::from_slice(&request.body).unwrap_or(Value::Null);
        if request.path == "/v1/chat/completions" && body["model"] != json!(known) {
            return http_json::Response::json(
                404,
                &json!({"error": {"message": "The model does not exist.", "type": "NotFoundError"}}),
            );
        }
        answered.route(request)
    })
    .expect("the pod stub listens");

    let dir = TempDir::new();
    let providers = dir.path().join("providers.json");
    let entry = json!([{
        "name": "runpod", "adapter": "runpod", "contributes": ["machines"],
        "secret": "runpod-key",
        "settings": {
            "base_url": stub.url,
            "pods": [{"id": POD_ID, "model": format!("{MODEL}@1"),
                      "base_url": format!("http://{pod}/v1")}],
        },
    }]);
    std::fs::write(&providers, entry.to_string()).expect("the providers file writes");
    let members = dir.path().join("members.json");
    std::fs::write(&members, "[]").expect("the members file writes");
    let words = |words: &[&str]| -> Vec<String> { words.iter().map(|w| w.to_string()).collect() };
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
        &[("RUNPOD_KEY", RUNPOD_KEY)],
        dir.path().join("gateway.log"),
    );
    let (status, answer) = post(
        &gateway.url(),
        "/invoke",
        &json!({"model": MODEL, "version": "1", "input": "hello pod"}),
    );
    assert_eq!(status, 200, "invoke: {answer}");
    assert_eq!(answer["output"], "local:hello pod", "{answer}");
    let calls = chat.calls();
    assert_eq!(calls.len(), 1, "{calls:?}");
    assert_eq!(calls[0].model, served, "the gateway names the served model");
}

/// `story:runpod-model-on-volume` acceptance 1: a `start` without `--volume-gb` or
/// `--container-disk-gb` sends the default volume of 80 GB at `/workspace` (room for the 27B FP8
/// preset's weights and a second download), the default container disk of 20 GB, and points the
/// Hugging Face cache (`HF_HOME`) under the volume, so the model survives a stop.
#[test]
fn start_keeps_the_model_on_the_default_volume() {
    let stub = Stub::start();
    let keys = Keys::new();
    let output = weft(
        &[
            "start",
            "--base-url",
            &stub.url,
            "--key-file",
            &keys.runpod(),
            "--vllm-key-file",
            &keys.vllm(),
            "--gpu",
            "NVIDIA RTX A6000",
            "--model",
            MODEL,
        ],
        "",
    );
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_no_key(&output);
    let seen = stub.seen();
    let body = &the_create(&seen).body;
    assert_eq!(
        body["env"]["HF_HOME"],
        json!("/workspace/huggingface"),
        "{body}"
    );
    assert_eq!(
        body["mounts"],
        json!({"persistent": {"size": 80, "path": "/workspace"}}),
        "{body}"
    );
    assert_eq!(body["disk"], json!(20), "{body}");
    let sent = body.to_string();
    assert_eq!(sent.matches("HF_HOME").count(), 1, "{sent}");
    use weft_platform::providers::runpod;
    for named in [
        format!("--volume-gb <n, default {}>", runpod::DEFAULT_VOLUME_GB),
        format!(
            "--container-disk-gb <n, default {}>",
            runpod::DEFAULT_CONTAINER_DISK_GB
        ),
    ] {
        assert!(
            weft_bin::runpod::USAGE.contains(&named),
            "the usage lacks `{named}`"
        );
    }
}

/// Acceptance 1: `pods` sends the query of the account's pods and prints one row each: id, name,
/// GPU, GPU count, status, cost per hour and whether it runs on the secure cloud. The key comes
/// from standard input.
#[test]
fn pods_lists_the_accounts_pods_with_gpu_status_cost_and_cloud() {
    let stub = Stub::start();
    let output = weft(
        &["pods", "--base-url", &stub.url],
        &format!("{RUNPOD_KEY}\n"),
    );
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_no_key(&output);
    let seen = stub.seen();
    assert_eq!(seen.len(), 1, "{seen:?}");
    assert_eq!(
        seen[0].query,
        "query { myself { pods { id name desiredStatus gpuCount costPerHr machine { gpuDisplayName secureCloud } } } }"
    );
    assert_eq!(
        text(&output.stdout),
        "id\tname\tgpu\tgpu_count\tstatus\tcost_per_hr\tcloud\n\
         pod-a\tweft-qwen\tRTX A6000\t1\tRUNNING\t0.79\tsecure\n\
         pod-b\told one\tRTX 3090\t2\tEXITED\t0.4\tcommunity\n"
    );
}

/// Acceptance 1: `stop` and `terminate` send their mutation for the pod and print what Runpod
/// answered.
#[test]
fn stop_and_terminate_send_their_mutation_for_the_pod() {
    let stub = Stub::start();
    let keys = Keys::new();
    let stopped = weft(
        &[
            "stop",
            POD_ID,
            "--base-url",
            &stub.url,
            "--key-file",
            &keys.runpod(),
        ],
        "",
    );
    assert_eq!(stopped.status.code(), Some(0), "{stopped:?}");
    assert_eq!(text(&stopped.stdout), format!("pod {POD_ID} EXITED\n"));
    let terminated = weft(
        &[
            "terminate",
            POD_ID,
            "--base-url",
            &stub.url,
            "--key-file",
            &keys.runpod(),
        ],
        "",
    );
    assert_eq!(terminated.status.code(), Some(0), "{terminated:?}");
    assert_eq!(
        text(&terminated.stdout),
        format!("pod {POD_ID} terminated\n")
    );
    assert_no_key(&stopped);
    assert_no_key(&terminated);

    let seen = stub.seen();
    assert_eq!(seen.len(), 2, "{seen:?}");
    assert!(
        seen[0]
            .query
            .contains(&format!("podStop(input: {{podId: \"{POD_ID}\"}})")),
        "{seen:?}"
    );
    assert!(
        seen[1]
            .query
            .contains(&format!("podTerminate(input: {{podId: \"{POD_ID}\"}})")),
        "{seen:?}"
    );
}

/// Outcome 1 and 2: no argument chooses another cloud, a key is never an argument, `start` needs
/// the vLLM key, and an empty key or a pod id that is not one is refused; each exits 2 before any
/// request, and no refusal echoes a key.
#[test]
fn no_argument_chooses_another_cloud_and_a_refused_start_sends_nothing() {
    let stub = Stub::start();
    let keys = Keys::new();
    let empty = keys.path("empty.key");
    std::fs::write(&empty, "\n").expect("the key file writes");
    fn start_with<'a>(url: &'a str, extra: &[&'a str]) -> Vec<&'a str> {
        let mut args = vec![
            "start",
            "--base-url",
            url,
            "--gpu",
            "NVIDIA RTX A6000",
            "--model",
            MODEL,
        ];
        args.extend_from_slice(extra);
        args
    }
    let url = stub.url.as_str();
    let runpod_key = keys.runpod();
    let vllm_key = keys.vllm();
    let both = [
        "--key-file",
        runpod_key.as_str(),
        "--vllm-key-file",
        vllm_key.as_str(),
    ];
    let mut refused: Vec<Vec<&str>> = Vec::new();
    for extra in [
        &["--cloud-type", "COMMUNITY"][..],
        &["--cloud-type", "SECURE"],
        &["--cloud", "ALL"],
        &["--community"],
        &["--key", RUNPOD_KEY],
        &["--vllm-key", VLLM_KEY],
        &["--gpu-memory-utilization", "1.5"],
        &["--max-model-len", "0"],
        &["--name", "a\"b"],
    ] {
        let mut args = start_with(url, &both);
        args.extend_from_slice(extra);
        refused.push(args);
    }
    refused.push(start_with(url, &["--key-file", runpod_key.as_str()]));
    refused.push(start_with(
        url,
        &[
            "--key-file",
            runpod_key.as_str(),
            "--vllm-key-file",
            empty.as_str(),
        ],
    ));
    refused.push(start_with(
        url,
        &[
            "--key-file",
            empty.as_str(),
            "--vllm-key-file",
            vllm_key.as_str(),
        ],
    ));
    refused.push(start_with(
        url,
        &[
            "--key-file",
            runpod_key.as_str(),
            "--vllm-key-file",
            vllm_key.as_str(),
            RUNPOD_KEY,
        ],
    ));
    refused.push(vec![
        "stop",
        "pod\" ) { id } #",
        "--base-url",
        stub.url.as_str(),
        "--key-file",
        runpod_key.as_str(),
    ]);
    refused.push(vec![
        "terminate",
        "--base-url",
        stub.url.as_str(),
        "--key-file",
        runpod_key.as_str(),
    ]);
    refused.push(vec![
        "reboot",
        POD_ID,
        "--base-url",
        stub.url.as_str(),
        "--key-file",
        runpod_key.as_str(),
    ]);
    for args in &refused {
        let output = weft(args, "");
        assert_eq!(output.status.code(), Some(2), "{args:?}: {output:?}");
        assert_no_key(&output);
    }
    assert!(
        stub.seen().is_empty(),
        "a request was sent: {:?}",
        stub.seen()
    );
}

/// A key Runpod refuses: exit 1 naming the reason, and no key in the output.
#[test]
fn a_key_runpod_refuses_exits_1_and_names_the_reason_only() {
    let stub = Stub::start();
    let keys = Keys::new();
    let wrong = keys.path("wrong.key");
    std::fs::write(&wrong, "not-the-key\n").expect("the key file writes");
    let output = weft(
        &[
            "stop",
            POD_ID,
            "--base-url",
            &stub.url,
            "--key-file",
            &wrong,
        ],
        "",
    );
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(
        text(&output.stderr).contains("credential-refused"),
        "{output:?}"
    );
    assert!(!text(&output.stderr).contains("not-the-key"), "{output:?}");
    assert_eq!(text(&output.stdout), "");
}
