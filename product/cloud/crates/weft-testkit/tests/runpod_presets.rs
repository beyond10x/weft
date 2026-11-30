//! `story:runpod-model-presets`: the committed preset catalogue of the Runpod adapter, each preset
//! an offering with its live secure price, `weft runpod start --preset`, and the control host's
//! `POST /weft/providers/<name>/start` that the console sends.
//!
//! Runpod's GraphQL API is a stub of this test process on loopback ([`Stub`]): it answers the
//! price query of each GPU type from the table a test gives it (the shape Runpod answered on
//! 2026-11-29: `lowestPrice { uninterruptablePrice stockStatus }`, `stockStatus` `null` when none
//! is free), and the pod create of Runpod's REST API v2 (`POST /v2/pods`) with `201`, and records
//! every GraphQL text and every create's body. No request leaves loopback; no pod is started.

use std::io::Write;
use std::process::{Command, Output, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{json, Value};
use weft_bin::providers::Providers;
use weft_platform::providers::runpod::{self, presets};
use weft_platform::providers::{parse_config, PlainHttp, Secret, SecretSource};
use weft_server::http::Request;
use weft_testkit::http_json;
use weft_testkit::providers_file;
use weft_testkit::TempDir;

/// The Runpod key of these tests.
const RUNPOD_KEY: &str = "rp-preset-key-5c1e";

/// The API key of the pods these tests start.
const POD_KEY: &str = "pod-preset-key-8a7d";

/// The secret names of the entry.
const RUNPOD_SECRET: &str = "runpod-api-key";
const POD_SECRET: &str = "runpod-pod-key";

/// The preset the owner approved on 2026-11-29.
const PRESET: &str = "qwen3.8-27b-fp8";

/// The preset's model as the gateway routes it: `<model>@<version>`, whose `<name>` is the name
/// the pod's vLLM server serves (the model itself).
const SERVED: &str = "Qwen/Qwen3.8-27B-FP8@fp8";

/// The pod id the stub answers a deploy with.
const POD_ID: &str = "podpreset01";

const OPERATOR: &str = "weft.actors.ClusterOperator";

/// One GPU type's answer to the price query: memory, `uninterruptablePrice`, `stockStatus`.
type PriceRow = (&'static str, u64, f64, Option<&'static str>);

/// The Runpod stub on loopback.
struct Stub {
    url: String,
    seen: Arc<Mutex<Vec<String>>>,
}

impl Stub {
    /// Answers a request with the bearer [`RUNPOD_KEY`]: the check, the GPU types, the endpoints
    /// (none), the price query of a type in `prices` (an empty list for any other type), and a
    /// deploy; `401` to another bearer.
    fn start(prices: &[PriceRow]) -> Self {
        let prices: Vec<PriceRow> = prices.to_vec();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let record = Arc::clone(&seen);
        let address = http_json::serve("127.0.0.1:0", move |request| {
            let body: Value = serde_json::from_slice(&request.body).unwrap_or(Value::Null);
            let create = (request.method.as_str(), request.path.as_str()) == ("POST", CREATE_PATH);
            let query = if create {
                format!("{CREATE} {body}")
            } else {
                body["query"].as_str().unwrap_or_default().to_owned()
            };
            record.lock().expect("the record locks").push(query.clone());
            if request.header("authorization") != Some(format!("Bearer {RUNPOD_KEY}").as_str()) {
                return http_json::Response::json(
                    401,
                    &json!({"errors": [{"message": "Unauthorized"}]}),
                );
            }
            if create {
                return http_json::Response::json(
                    201,
                    &json!({"id": POD_ID, "name": body["name"], "status": "RUNNING",
                            "cloud": "SECURE", "cost": 1.09,
                            "gpu": {"id": body["gpu"]["id"], "count": body["gpu"]["count"]}}),
                );
            }
            let answer = if query.contains("gpuTypes(input:") {
                let rows: Vec<Value> = prices
                    .iter()
                    .filter(|(gpu, ..)| query.contains(&format!("id: \"{gpu}\"")))
                    .map(|(gpu, memory, price, stock)| {
                        json!({"id": gpu, "memoryInGb": memory, "securePrice": price,
                               "lowestPrice": {"uninterruptablePrice": price, "stockStatus": stock}})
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
                json!({"data": {"myself": {"id": "user_preset"}}})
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

    fn seen(&self) -> Vec<String> {
        self.seen.lock().expect("the record locks").clone()
    }

    /// The bodies of the pod creates (`POST /v2/pods`) the stub got.
    fn deploys(&self) -> Vec<Value> {
        self.seen()
            .into_iter()
            .filter_map(|seen| {
                seen.strip_prefix(&format!("{CREATE} "))
                    .map(|body| serde_json::from_str(body).expect("the create's body is JSON"))
            })
            .collect()
    }
}

/// The path of the pod create of Runpod's REST API v2, on the stub's host.
const CREATE_PATH: &str = "/v2/pods";

/// How the stub records a pod create: `POST /v2/pods` and its body.
const CREATE: &str = "POST /v2/pods";

/// L40S in stock at 1.09, A40 in stock at 0.59: the first type fits.
const BOTH_IN_STOCK: [PriceRow; 2] = [
    ("NVIDIA L40S", 48, 1.09, Some("High")),
    ("NVIDIA A40", 48, 0.59, Some("Low")),
];

/// L40S out of stock, A40 in stock: the second type fits.
const FIRST_OUT: [PriceRow; 2] = [
    ("NVIDIA L40S", 48, 1.09, None),
    ("NVIDIA A40", 48, 0.59, Some("Low")),
];

/// L40S over the ceiling, A40 out of stock: none fits.
const NONE_FITS: [PriceRow; 2] = [
    ("NVIDIA L40S", 48, 2.49, Some("High")),
    ("NVIDIA A40", 48, 0.59, None),
];

/// A secret source of two names.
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

/// A runpod entry at `base_url` that offers `offered` with the pod key secret.
fn entry(base_url: &str, offered: &[&str]) -> Value {
    json!({
        "name": "runpod",
        "adapter": "runpod",
        "contributes": ["machines", "offerings"],
        "secret": RUNPOD_SECRET,
        "settings": {"base_url": base_url, "presets": offered, "pod_key_secret": POD_SECRET},
    })
}

/// The control host's providers over the file `file` holding `entries`.
fn providers_of(file: &std::path::Path, entries: &Value) -> Providers {
    std::fs::write(file, serde_json::to_string_pretty(entries).expect("JSON")).expect("writes");
    Providers::open(
        file,
        Arc::new(Secrets),
        Arc::new(PlainHttp::new(Duration::from_secs(5))),
    )
    .expect("the providers file reads")
}

/// A request to the providers' routes as `actor`.
fn request(method: &str, path: &str, actor: Option<&str>, body: &Value) -> Request {
    let mut request = Request {
        method: method.to_owned(),
        path: path.to_owned(),
        body: body.to_string().into_bytes(),
        ..Request::default()
    };
    if let Some(actor) = actor {
        request.headers.push((
            "x-weft-caller".to_owned(),
            json!({"actor": actor, "caller": {}}).to_string(),
        ));
    }
    request
}

/// The status and JSON body of `request`; no answer holds a key.
fn answer(providers: &Providers, request: &Request) -> (u16, Value) {
    let answer = providers.answer(request, true);
    for key in [RUNPOD_KEY, POD_KEY] {
        assert!(
            !answer.body.contains(key),
            "an answer holds a key: {}",
            answer.body
        );
    }
    (
        answer.status,
        serde_json::from_str(&answer.body).unwrap_or(Value::Null),
    )
}

/// The runpod row of `GET /weft/providers`.
fn runpod_row(providers: &Providers) -> Value {
    let (status, body) = answer(
        providers,
        &request("GET", "/weft/providers", Some(OPERATOR), &json!(null)),
    );
    assert_eq!(status, 200, "{body}");
    body["rows"]
        .as_array()
        .and_then(|rows| rows.iter().find(|row| row["name"] == json!("runpod")))
        .cloned()
        .unwrap_or_else(|| panic!("no runpod row in {body}"))
}

/// Outcome 1: the committed catalogue reads, and its first preset is the one the owner approved
/// on 2026-11-29, with a ceiling of 2.00 USD per hour (the owner's bound was under 2 EUR).
#[test]
fn the_catalogue_holds_the_approved_qwen_preset() {
    let presets = presets::catalogue();
    let first = &presets[0];
    assert_eq!(first.id, PRESET);
    assert_eq!(first.approved, "2026-11-29");
    assert_eq!(first.model, "Qwen/Qwen3.8-27B-FP8");
    assert_eq!(first.served_model, SERVED);
    assert_eq!(
        first.served_name(),
        first.model,
        "served under the model's own name"
    );
    assert_eq!(first.gpu_types, ["NVIDIA L40S", "NVIDIA A40"]);
    assert_eq!(first.gpu_count, 1);
    assert_eq!(first.min_gpu_memory_gb, 48);
    assert_eq!(first.image, "vllm/vllm-openai:v0.27.1");
    assert_eq!(first.max_model_len, 32768);
    assert_eq!(first.max_num_seqs, Some(8));
    assert_eq!(first.gpu_memory_utilization, 0.9);
    assert_eq!(first.max_price_per_hr.to_string(), "2.00");
    assert_eq!((first.volume_gb, first.container_disk_gb), (80, 30));

    // The catalogue's own checks: an argument weft sets, a wrong format, a repeated id, a served
    // model whose name is not the model.
    let text = presets::CATALOGUE;
    for (broken, field) in [
        (
            text.replace(
                "\"--language-model-only\",",
                "\"--language-model-only\", \"--port\", \"9000\",",
            ),
            "vllm_args",
        ),
        (
            text.replace(
                "\"--language-model-only\",",
                "\"--generation-config\", \"auto\",",
            ),
            "vllm_args",
        ),
        (
            text.replace("\"--language-model-only\",", "\"--a b\","),
            "vllm_args",
        ),
        (
            text.replace("\"max_num_seqs\": 8", "\"max_num_seqs\": 0"),
            "max_num_seqs",
        ),
        (
            text.replace("weft-runpod-presets/1", "weft-runpod-presets/0"),
            "format",
        ),
        (
            text.replace(
                "\"gpu_types\": [\"NVIDIA L40S\", \"NVIDIA A40\"]",
                "\"gpu_types\": []",
            ),
            "gpu_types",
        ),
        (
            text.replace(
                "\"max_price_per_hr_usd\": 2.0",
                "\"max_price_per_hr_usd\": 0",
            ),
            "max_price_per_hr_usd",
        ),
        (
            text.replace(
                &format!("\"served_model\": \"{SERVED}\""),
                "\"served_model\": \"Qwen/Qwen3.8-27B-FP8\"",
            ),
            "served_model",
        ),
        (
            text.replace(
                &format!("\"served_model\": \"{SERVED}\""),
                "\"served_model\": \"qwen3.8-27b@fp8\"",
            ),
            "served_model",
        ),
    ] {
        assert_ne!(broken, text, "the case changes the text: {field}");
        let error = presets::parse(&broken).expect_err(field);
        assert!(error.contains(field), "{field}: {error}");
    }
}

/// Outcome 5 and the config: an entry may offer only presets of the catalogue, each once.
#[test]
fn an_entry_offers_only_presets_of_the_catalogue() {
    let config = |offered: Value| {
        json!([{"name": "runpod", "adapter": "runpod", "contributes": ["offerings"],
                "secret": RUNPOD_SECRET, "settings": {"presets": offered}}])
        .to_string()
    };
    assert!(parse_config(&config(json!([PRESET]))).is_ok());
    for (offered, field) in [
        (json!(["llama-unapproved"]), "settings.presets[0]"),
        (json!([PRESET, PRESET]), "settings.presets[1]"),
        (json!(PRESET), "settings.presets"),
    ] {
        let error = parse_config(&config(offered.clone())).expect_err("refused");
        assert_eq!(error.field, field, "{offered}: {error}");
    }
}

/// Acceptance 1, outcome 2: the provider lists the preset as a `model_endpoint` offering with the
/// secure price of the first GPU type in stock, and still lists the GPU types as machines.
#[test]
fn the_provider_lists_the_preset_with_the_price_of_the_first_gpu_type_in_stock() {
    let dir = TempDir::new();
    for (prices, gpu, per_hr) in [
        (&BOTH_IN_STOCK, "NVIDIA L40S", 1.09),
        (&FIRST_OUT, "NVIDIA A40", 0.59),
    ] {
        let stub = Stub::start(prices);
        let providers = providers_of(
            &dir.path().join("providers.json"),
            &json!([entry(&stub.url, &[PRESET])]),
        );
        providers.refresh();
        let row = runpod_row(&providers);
        assert_eq!(row["state"], json!("Ready"), "{row}");
        assert_eq!(
            row["offerings"],
            json!([{"contract": "model_endpoint", "id": PRESET, "name": SERVED,
                    "price": {"model": "Qwen/Qwen3.8-27B-FP8", "machine": gpu,
                              "per_hr_usd": per_hr, "ceiling_per_hr_usd": 2.0}}]),
            "{row}"
        );
        assert_eq!(row["machines"].as_array().map(Vec::len), Some(2), "{row}");
        let seen = stub.seen();
        for gpu in ["NVIDIA L40S", "NVIDIA A40"] {
            assert!(
                seen.iter().any(|query| query.contains(&format!(
                    "gpuTypes(input: {{id: \"{gpu}\"}}) {{ id memoryInGb securePrice lowestPrice(input: {{gpuCount: 1, secureCloud: true}}) {{ uninterruptablePrice stockStatus }} }}"
                ))),
                "no price query of {gpu}: {seen:?}"
            );
        }
        assert!(stub.deploys().is_empty(), "listing deploys nothing");
    }

    // None in stock at or under the ceiling: listed, with no machine and no price.
    let stub = Stub::start(&NONE_FITS);
    let providers = providers_of(
        &dir.path().join("providers.json"),
        &json!([entry(&stub.url, &[PRESET])]),
    );
    providers.refresh();
    let row = runpod_row(&providers);
    assert_eq!(
        row["offerings"][0]["price"]["machine"],
        Value::Null,
        "{row}"
    );
    assert_eq!(
        row["offerings"][0]["price"]["per_hr_usd"],
        Value::Null,
        "{row}"
    );
}

/// The whole container argv of a pod of the preset (the create's `entrypoint`): vLLM's server for
/// the model, served under the model's own name, with the fixed arguments of `PodSpec::argv` and
/// then, in the catalogue's order, the further arguments of llm-gateway's documented 48 GB profile
/// (`docs/model-profiles.md`, "Default: broad availability, 32k context"): thinking off, the model
/// card's non-thinking sampling, and the profile's flags.
const PRESET_ARGV: &[&str] = &[
    "vllm",
    "serve",
    "Qwen/Qwen3.8-27B-FP8",
    "--host",
    "0.0.0.0",
    "--port",
    "8000",
    "--served-model-name",
    "Qwen/Qwen3.8-27B-FP8",
    "--max-model-len",
    "32768",
    "--max-num-seqs",
    "8",
    "--gpu-memory-utilization",
    "0.9",
    "--generation-config",
    "vllm",
    "--default-chat-template-kwargs",
    r#"{"enable_thinking":false}"#,
    "--override-generation-config",
    r#"{"temperature":0.7,"top_p":0.8,"top_k":20,"presence_penalty":1.5}"#,
    "--language-model-only",
    "--max-num-batched-tokens",
    "1536",
    "--kv-cache-dtype",
    "fp8",
    "--mamba-ssm-cache-dtype",
    "float16",
    "--mamba-cache-dtype",
    "float16",
    "--enable-prefix-caching",
    "--mamba-cache-mode",
    "align",
    "--reasoning-parser",
    "qwen3",
    "--enable-auto-tool-choice",
    "--tool-call-parser",
    "qwen3_coder",
];

/// The create of the preset on `gpu`: exactly one secure `POST /v2/pods` body with the preset's
/// image, GPU, the argv [`PRESET_ARGV`] as its `entrypoint`, an empty `cmd`, the model, the CUDA
/// allocator setting, the Hugging Face cache on the volume and the pod key in `env`, port 8000,
/// the container disk and the 80 GB volume at `/workspace`.
fn assert_preset_deploy(body: &Value, gpu: &str) {
    assert_eq!(
        body,
        &json!({
            "name": format!("weft-{PRESET}"),
            "image": "vllm/vllm-openai:v0.27.1",
            "cloud": "SECURE",
            "gpu": {"id": gpu, "count": 1},
            "entrypoint": PRESET_ARGV,
            "cmd": [],
            "env": {
                "MODEL_NAME": "Qwen/Qwen3.8-27B-FP8",
                "PYTORCH_CUDA_ALLOC_CONF": "expandable_segments:True",
                "HF_HOME": "/workspace/huggingface",
                "VLLM_API_KEY": POD_KEY,
            },
            "ports": ["8000/http"],
            "disk": 30,
            "mounts": {"persistent": {"size": 80, "path": "/workspace"}},
        })
    );
    let sent = body.to_string();
    assert!(!sent.contains(RUNPOD_KEY), "{sent}");
    assert_eq!(sent.matches(POD_KEY).count(), 1, "the pod key in env only");
}

/// `weft runpod <args>`.
fn weft(args: &[&str]) -> Output {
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
        .write_all(b"")
        .expect("stdin writes");
    child.wait_with_output().expect("the binary ends")
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// The two key files of the command.
fn key_files(dir: &TempDir) -> (String, String) {
    let runpod = dir.path().join("runpod.key");
    let pod = dir.path().join("pod.key");
    std::fs::write(&runpod, format!("{RUNPOD_KEY}\n")).expect("writes");
    std::fs::write(&pod, format!("{POD_KEY}\n")).expect("writes");
    (runpod.display().to_string(), pod.display().to_string())
}

/// Acceptance 1, outcome 3: `start --preset` reads the prices and sends one secure deploy with the
/// preset's GPU, model and settings; it prints the pod, the GPU, the price, the URL and the
/// `settings.pods` entry, and no key.
#[test]
fn start_preset_sends_one_secure_deploy_with_the_presets_gpu_model_and_settings() {
    let dir = TempDir::new();
    let (runpod_key, pod_key) = key_files(&dir);
    for (prices, gpu) in [(&BOTH_IN_STOCK, "NVIDIA L40S"), (&FIRST_OUT, "NVIDIA A40")] {
        let stub = Stub::start(prices);
        let output = weft(&[
            "start",
            "--preset",
            PRESET,
            "--base-url",
            &stub.url,
            "--key-file",
            &runpod_key,
            "--vllm-key-file",
            &pod_key,
            "--key-secret",
            POD_SECRET,
        ]);
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        for stream in [text(&output.stdout), text(&output.stderr)] {
            assert!(
                !stream.contains(RUNPOD_KEY) && !stream.contains(POD_KEY),
                "{stream}"
            );
        }
        let entry = json!({"id": POD_ID, "model": SERVED, "key_secret": POD_SECRET});
        assert_eq!(
            text(&output.stdout),
            format!(
                "pod {POD_ID}\ngpu {gpu}\ncost_per_hr 1.09\nurl https://{POD_ID}-8000.proxy.runpod.net\n\
                 preset {PRESET}\nmodel {SERVED}\nchosen {gpu} {price} USD/hr\npods_entry {entry}\n",
                price = if gpu == "NVIDIA L40S" { "1.09" } else { "0.59" },
            )
        );
        let deploys = stub.deploys();
        assert_eq!(deploys.len(), 1, "one deploy: {:?}", stub.seen());
        assert_preset_deploy(&deploys[0], gpu);
    }
}

/// Acceptance 1, outcome 3: with every GPU type over the ceiling or out of stock, `start --preset`
/// exits 1 naming the prices it read and sends no deploy; and so does the adapter.
#[test]
fn a_preset_with_no_gpu_type_in_stock_under_the_ceiling_refuses_and_sends_no_deploy() {
    let dir = TempDir::new();
    let (runpod_key, pod_key) = key_files(&dir);
    let stub = Stub::start(&NONE_FITS);
    let output = weft(&[
        "start",
        "--preset",
        PRESET,
        "--base-url",
        &stub.url,
        "--key-file",
        &runpod_key,
        "--vllm-key-file",
        &pod_key,
    ]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert_eq!(text(&output.stdout), "");
    let stderr = text(&output.stderr);
    assert!(
        stderr.contains(&format!(
            "no GPU type of preset {PRESET} is in stock at or under 2.00 USD/hr: \
             NVIDIA L40S 2.49 USD/hr High; NVIDIA A40 out of stock"
        )),
        "{stderr}"
    );
    assert!(
        stub.deploys().is_empty(),
        "a deploy was sent: {:?}",
        stub.seen()
    );

    // The adapter: too little memory is refused too.
    let small = Stub::start(&[
        ("NVIDIA L40S", 24, 1.09, Some("High")),
        ("NVIDIA A40", 48, 2.01, Some("High")),
    ]);
    let settings = json!({"base_url": small.url});
    let adapter = runpod::Runpod::new(
        runpod::Settings::read(0, settings.as_object().expect("object")).expect("reads"),
        Arc::new(PlainHttp::new(Duration::from_secs(5))),
    );
    let preset = presets::find(PRESET).expect("the preset");
    let refused = adapter.start_preset(
        preset,
        Some(&Secret::new(POD_KEY.to_owned())),
        None,
        &Secret::new(RUNPOD_KEY.to_owned()),
    );
    assert!(
        matches!(refused, Err(presets::PresetError::NoGpuUnderCeiling { ref prices, .. }) if prices.len() == 2),
        "{refused:?}"
    );
    assert!(small.deploys().is_empty());
}

/// Outcome 2 for the operator: `presets` prints each preset of the catalogue with the GPU type a
/// start would take now, its price and the ceiling; it deploys nothing.
#[test]
fn presets_lists_the_catalogue_with_the_live_price() {
    let dir = TempDir::new();
    let (runpod_key, _) = key_files(&dir);
    for (prices, gpu, price) in [(&FIRST_OUT, "NVIDIA A40", "0.59"), (&NONE_FITS, "-", "-")] {
        let stub = Stub::start(prices);
        let output = weft(&[
            "presets",
            "--base-url",
            &stub.url,
            "--key-file",
            &runpod_key,
        ]);
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        assert_eq!(
            text(&output.stdout),
            format!(
                "id\tserved_model\tmodel\tgpu\tper_hr_usd\tceiling_usd\n\
                 {PRESET}\t{SERVED}\tQwen/Qwen3.8-27B-FP8\t{gpu}\t{price}\t2.00\n"
            )
        );
        assert!(stub.deploys().is_empty());
    }
}

/// Outcome 5: the free-flag form of `start` stays for the operator; `--preset` takes none of the
/// flags it sets, and a preset outside the catalogue is refused before any request.
#[test]
fn start_preset_takes_no_free_flags_and_no_preset_outside_the_catalogue() {
    let dir = TempDir::new();
    let (runpod_key, pod_key) = key_files(&dir);
    let stub = Stub::start(&BOTH_IN_STOCK);
    let base = [
        "start",
        "--base-url",
        stub.url.as_str(),
        "--key-file",
        runpod_key.as_str(),
        "--vllm-key-file",
        pod_key.as_str(),
    ];
    for extra in [
        &["--preset", PRESET, "--gpu", "NVIDIA H100 80GB HBM3"][..],
        &["--preset", PRESET, "--model", "Qwen/Other"],
        &["--preset", PRESET, "--max-model-len", "8192"],
        &["--preset", PRESET, "--max-num-seqs", "64"],
        &["--preset", PRESET, "--image", "registry.example/vllm:any"],
        &["--preset", PRESET, "--volume-gb", "10"],
        &["--preset", "llama-unapproved"],
        &["--preset", PRESET, "--key-secret", "Not A Name"],
    ] {
        let mut args: Vec<&str> = base.to_vec();
        args.extend_from_slice(extra);
        let output = weft(&args);
        assert_eq!(output.status.code(), Some(2), "{args:?}: {output:?}");
    }
    assert!(
        stub.seen().is_empty(),
        "a request was sent: {:?}",
        stub.seen()
    );

    // The free-flag form still starts a pod.
    let mut args: Vec<&str> = base.to_vec();
    args.extend_from_slice(&["--gpu", "NVIDIA L40S", "--model", "Qwen/Qwen3.8-27B-FP8"]);
    let output = weft(&args);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(stub.deploys().len(), 1);
}

/// Acceptance 2's control host side, outcome 4: the console's `POST /weft/providers/runpod/start`
/// with an offered preset sends one secure deploy and adds the pod to the entry's `settings.pods`
/// in the providers file, where the model gateway reads it as a pod route.
#[test]
fn the_start_route_starts_an_offered_preset_and_adds_its_pod_to_the_providers_file() {
    let dir = TempDir::new();
    let file = dir.path().join("providers.json");
    let stub = Stub::start(&FIRST_OUT);
    let providers = providers_of(&file, &json!([entry(&stub.url, &[PRESET])]));
    providers.refresh();

    let (status, body) = answer(
        &providers,
        &request(
            "POST",
            "/weft/providers/runpod/start",
            Some(OPERATOR),
            &json!({"preset": PRESET}),
        ),
    );
    assert_eq!(status, 201, "{body}");
    assert_eq!(body["pod"], json!(POD_ID), "{body}");
    assert_eq!(body["gpu"], json!("NVIDIA A40"), "{body}");
    assert_eq!(body["per_hr_usd"], json!(0.59), "{body}");
    assert_eq!(body["model"], json!(SERVED), "{body}");
    assert_eq!(body["written"], json!(true), "{body}");
    let deploys = stub.deploys();
    assert_eq!(deploys.len(), 1, "{:?}", stub.seen());
    assert_preset_deploy(&deploys[0], "NVIDIA A40");

    let read = providers_file::read(&file.display().to_string()).expect("the file reads");
    assert_eq!(read.len(), 1);
    assert_eq!(
        read[0].pods,
        vec![runpod::PodRoute {
            id: POD_ID.to_owned(),
            model: SERVED.to_owned(),
            base_url: None,
            gpu_count: 1,
            key_secret: Some(POD_SECRET.to_owned()),
        }]
    );
    let written = std::fs::read_to_string(&file).expect("reads");
    assert!(
        !written.contains(RUNPOD_KEY) && !written.contains(POD_KEY),
        "{written}"
    );
    // The control host read the file again: its entry names the pod.
    assert_eq!(
        runpod_row(&providers)["state"],
        json!("Ready"),
        "the changed entry is checked again"
    );
}

/// Outcome 5 and the refusals of the route: another caller, another method, a preset outside the
/// catalogue or one the entry does not offer, a body that is not `{"preset"}`, an unknown
/// provider, and no GPU type in stock at or under the ceiling (with the prices). None sends a
/// deploy, and none changes the file.
#[test]
fn the_start_route_refuses_what_it_does_not_offer_and_sends_no_deploy() {
    let dir = TempDir::new();
    let file = dir.path().join("providers.json");
    let stub = Stub::start(&NONE_FITS);
    let other = Stub::start(&BOTH_IN_STOCK);
    let providers = providers_of(
        &file,
        &json!([entry(&stub.url, &[PRESET]),
                {"name": "plain", "adapter": "runpod", "contributes": ["machines"],
                 "secret": RUNPOD_SECRET, "settings": {"base_url": other.url}}]),
    );
    let before = std::fs::read_to_string(&file).expect("reads");
    let path = "/weft/providers/runpod/start";
    let start = json!({"preset": PRESET});
    for (request, status, reason) in [
        (
            request("POST", path, Some("weft.actors.Deployer"), &start),
            403,
            None,
        ),
        (request("POST", path, None, &start), 403, None),
        (request("GET", path, Some(OPERATOR), &start), 405, None),
        (
            request(
                "POST",
                path,
                Some(OPERATOR),
                &json!({"preset": "llama-unapproved"}),
            ),
            404,
            Some("preset-not-offered"),
        ),
        (
            request(
                "POST",
                "/weft/providers/plain/start",
                Some(OPERATOR),
                &start,
            ),
            404,
            Some("preset-not-offered"),
        ),
        (
            request(
                "POST",
                "/weft/providers/nimbus/start",
                Some(OPERATOR),
                &start,
            ),
            404,
            Some("no-such-provider"),
        ),
        (
            request(
                "POST",
                path,
                Some(OPERATOR),
                &json!({"preset": PRESET, "gpu": "NVIDIA H100"}),
            ),
            400,
            Some("invalid-request"),
        ),
        (
            request(
                "POST",
                path,
                Some(OPERATOR),
                &json!({"model": "Qwen/Other"}),
            ),
            400,
            Some("invalid-request"),
        ),
    ] {
        let (got, body) = answer(&providers, &request);
        assert_eq!(got, status, "{} {}: {body}", request.method, request.path);
        if let Some(reason) = reason {
            assert_eq!(body["reason"], json!(reason), "{body}");
        }
    }
    let (status, body) = answer(&providers, &request("POST", path, Some(OPERATOR), &start));
    assert_eq!(status, 409, "{body}");
    assert_eq!(body["reason"], json!("no-gpu-under-ceiling"), "{body}");
    assert_eq!(
        body["prices"],
        json!([{"gpu": "NVIDIA L40S", "per_hr_usd": 2.49, "stock": "High", "memory_gb": 48},
               {"gpu": "NVIDIA A40", "per_hr_usd": 0.59, "stock": null, "memory_gb": 48}]),
        "{body}"
    );
    assert!(
        stub.deploys().is_empty() && other.deploys().is_empty(),
        "a deploy was sent"
    );
    assert_eq!(std::fs::read_to_string(&file).expect("reads"), before);
}

/// Outcome 4 for a YAML providers file: the pod is added and the file stays YAML.
#[test]
fn a_pod_is_added_to_a_yaml_providers_file_as_yaml() {
    let yaml = "- name: runpod\n  adapter: runpod\n  contributes: [machines, offerings]\n  secret: runpod-api-key\n  settings:\n    presets: [qwen3.8-27b-fp8]\n";
    let preset = presets::find(PRESET).expect("the preset");
    let route = preset.pod_route(POD_ID, Some(POD_SECRET));
    let written = presets::add_pod_entry(yaml, "runpod", &route).expect("adds");
    assert!(!written.trim_start().starts_with('['), "{written}");
    let configs = parse_config(&written).expect("reads");
    let settings = runpod::Settings::read(0, &configs[0].settings).expect("reads");
    assert_eq!(settings.pods, vec![route.clone()]);
    assert_eq!(settings.presets, vec![PRESET.to_owned()]);
    let again = presets::add_pod_entry(&written, "runpod", &route);
    assert!(again.is_err(), "the same pod twice is refused: {again:?}");
    assert!(presets::add_pod_entry(yaml, "nimbus", &route).is_err());
}
