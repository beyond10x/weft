//! `story:runpod-pod-command`: `weft runpod pods|start|stop|terminate`, the operator's command for
//! a secure Runpod pod whose vLLM server takes an API key.
//!
//! Runpod's GraphQL API is a stub of this test process on loopback ([`Stub`]): it records the
//! GraphQL text and the `Authorization` header of every request and answers the documented shapes.
//! No request leaves loopback; no pod is started anywhere.

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};
use weft_testkit::http_json;
use weft_testkit::TempDir;

/// The Runpod key of these tests: only in a file or on standard input, never in an output.
const RUNPOD_KEY: &str = "rp-test-key-91d0";

/// The vLLM key of these tests: in the deploy's `env` only, never in an output.
const VLLM_KEY: &str = "vllm-test-key-4be2";

/// The pod id the stub answers.
const POD_ID: &str = "pod-x1";

/// The model the start tests serve.
const MODEL: &str = "Qwen/Qwen2.5-32B-Instruct-AWQ";

/// One request the stub got: its GraphQL text and its `Authorization` header.
#[derive(Debug, Clone)]
struct Seen {
    query: String,
    authorization: Option<String>,
}

/// The Runpod stub on loopback.
struct Stub {
    url: String,
    seen: Arc<Mutex<Vec<Seen>>>,
}

impl Stub {
    /// Answers a request with the bearer [`RUNPOD_KEY`] by its GraphQL text: the deploy, the pods
    /// of the account, `podStop` and `podTerminate`; `401` to any other bearer.
    fn start() -> Self {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let record = Arc::clone(&seen);
        let address = http_json::serve("127.0.0.1:0", move |request| {
            let body: Value = serde_json::from_slice(&request.body).unwrap_or(Value::Null);
            let query = body["query"].as_str().unwrap_or_default().to_owned();
            let authorization = request.header("authorization").map(str::to_owned);
            record.lock().expect("the record locks").push(Seen {
                query: query.clone(),
                authorization: authorization.clone(),
            });
            if authorization.as_deref() != Some(format!("Bearer {RUNPOD_KEY}").as_str()) {
                return http_json::Response::json(
                    401,
                    &json!({"errors": [{"message": "Unauthorized"}]}),
                );
            }
            let answer = if query.contains("podFindAndDeployOnDemand") {
                json!({"data": {"podFindAndDeployOnDemand": {
                    "id": POD_ID, "desiredStatus": "RUNNING", "imageName": "recorded-image",
                    "machineId": "m4x8q2", "costPerHr": 0.79,
                    "machine": {"gpuDisplayName": "RTX A6000"}}}})
            } else if query.contains("myself") && query.contains("pods") {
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

/// Acceptance 1: `start` sends one `podFindAndDeployOnDemand` with cloudType SECURE, the GPU, the
/// model, the vLLM arguments and the vLLM key in `env` (not in `dockerArgs`), with the Runpod key
/// as the bearer; it prints the pod id, the GPU, the cost and the proxy URL, and no key.
#[test]
fn start_sends_one_secure_deploy_with_the_vllm_arguments_and_the_key_in_env() {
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
            "pod {POD_ID}\ngpu RTX A6000\ncost_per_hr 0.79\nurl https://{POD_ID}-8000.proxy.runpod.net\n"
        )
    );

    let seen = stub.seen();
    assert_eq!(seen.len(), 1, "one request: {seen:?}");
    let mutation = &seen[0].query;
    assert_eq!(
        seen[0].authorization.as_deref(),
        Some(format!("Bearer {RUNPOD_KEY}").as_str())
    );
    let args = format!("{MODEL} --port 8000 --max-model-len 16384 --gpu-memory-utilization 0.92");
    for part in [
        "podFindAndDeployOnDemand(input: {",
        "cloudType: SECURE",
        "gpuTypeId: \"NVIDIA RTX A6000\"",
        "gpuCount: 1",
        "name: \"weft-qwen\"",
        "imageName: \"registry.example/vllm-openai:pinned\"",
        &format!("dockerArgs: {}", json!(args)),
        &format!("{{key: \"MODEL_NAME\", value: {}}}", json!(MODEL)),
        &format!("{{key: \"VLLM_API_KEY\", value: {}}}", json!(VLLM_KEY)),
        "volumeInGb: 80",
        "containerDiskInGb: 30",
        "costPerHr",
        "gpuDisplayName",
    ] {
        assert!(mutation.contains(part), "lacks `{part}`: {mutation}");
    }
    assert_eq!(mutation.matches("cloudType").count(), 1, "{mutation}");
    assert_eq!(
        mutation.matches(VLLM_KEY).count(),
        1,
        "the vLLM key is in env only: {mutation}"
    );
    assert!(!mutation.contains(RUNPOD_KEY), "{mutation}");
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
    assert_eq!(seen.len(), 1, "one request: {seen:?}");
    let mutation = &seen[0].query;
    for part in [
        "{key: \"HF_HOME\", value: \"/workspace/huggingface\"}",
        "volumeInGb: 80,",
        "containerDiskInGb: 20,",
        "volumeMountPath: \"/workspace\"",
    ] {
        assert!(mutation.contains(part), "lacks `{part}`: {mutation}");
    }
    assert_eq!(mutation.matches("HF_HOME").count(), 1, "{mutation}");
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
