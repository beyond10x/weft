//! `story:runpod-model-presets`: the committed preset catalogue of the Runpod adapter, each preset
//! an offering with its live secure price, `weft runpod start --preset`, and the control host's
//! `POST /weft/providers/<name>/start` that the console sends.
//!
//! Runpod's GraphQL API is a stub of this test process on loopback ([`Stub`]): it answers the
//! price query of each GPU type from the table a test gives it (the shape Runpod answered on
//! 2026-11-29: `lowestPrice { uninterruptablePrice stockStatus }`, `stockStatus` `null` when none
//! is free), and records every GraphQL text. No request leaves loopback; no pod is started.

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
            let query = body["query"].as_str().unwrap_or_default().to_owned();
            record.lock().expect("the record locks").push(query.clone());
            if request.header("authorization") != Some(format!("Bearer {RUNPOD_KEY}").as_str()) {
                return http_json::Response::json(
                    401,
                    &json!({"errors": [{"message": "Unauthorized"}]}),
                );
            }
            let answer = if query.contains("podFindAndDeployOnDemand") {
                json!({"data": {"podFindAndDeployOnDemand": {
                    "id": POD_ID, "desiredStatus": "RUNNING", "imageName": "recorded-image",
                    "machineId": "m9", "costPerHr": 1.09,
                    "machine": {"gpuDisplayName": "L40S"}}}})
            } else if query.contains("gpuTypes(input:") {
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

    fn deploys(&self) -> Vec<String> {
        self.seen()
            .into_iter()
            .filter(|query| query.contains("podFindAndDeployOnDemand"))
            .collect()
    }
}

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
    assert_eq!(first.served_model, "qwen3.8-27b@fp8");
    assert_eq!(first.gpu_types, ["NVIDIA L40S", "NVIDIA A40"]);
    assert_eq!(first.gpu_count, 1);
    assert_eq!(first.min_gpu_memory_gb, 48);
    assert_eq!(first.image, "vllm/vllm-openai:v0.27.1");
    assert_eq!(first.max_model_len, 65536);
    assert_eq!(first.max_price_per_hr.to_string(), "2.00");
    assert!(first.volume_gb > 0 && first.container_disk_gb > 0);

    // The catalogue's own checks: an argument weft sets, a wrong format, a repeated id.
    let text = presets::CATALOGUE;
    for (broken, field) in [
        (
            text.replace("\"vllm_args\": []", "\"vllm_args\": [\"--port\", \"9000\"]"),
            "vllm_args",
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
                "\"served_model\": \"qwen3.8-27b@fp8\"",
                "\"served_model\": \"qwen3.8-27b\"",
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
            json!([{"contract": "model_endpoint", "id": PRESET, "name": "qwen3.8-27b@fp8",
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

/// The deploy of the preset on `gpu`: one secure `podFindAndDeployOnDemand` with the preset's
/// image, model, vLLM settings, served name, disks and the pod key in `env`.
fn assert_preset_deploy(mutation: &str, gpu: &str) {
    let args = "Qwen/Qwen3.8-27B-FP8 --port 8000 --max-model-len 65536 \
                --gpu-memory-utilization 0.9 --served-model-name qwen3.8-27b";
    for part in [
        "podFindAndDeployOnDemand(input: {",
        "cloudType: SECURE",
        &format!("gpuTypeId: \"{gpu}\""),
        "gpuCount: 1",
        "imageName: \"vllm/vllm-openai:v0.27.1\"",
        &format!("dockerArgs: {}", json!(args)),
        "{key: \"MODEL_NAME\", value: \"Qwen/Qwen3.8-27B-FP8\"}",
        &format!("{{key: \"VLLM_API_KEY\", value: \"{POD_KEY}\"}}"),
        "volumeInGb: 80",
        "containerDiskInGb: 30",
    ] {
        assert!(mutation.contains(part), "lacks `{part}`: {mutation}");
    }
    assert_eq!(mutation.matches("cloudType").count(), 1, "{mutation}");
    for other in ["COMMUNITY", "ALL"] {
        assert!(!mutation.contains(other), "{mutation}");
    }
    assert!(!mutation.contains(RUNPOD_KEY), "{mutation}");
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
        let entry = json!({"id": POD_ID, "model": "qwen3.8-27b@fp8", "key_secret": POD_SECRET});
        assert_eq!(
            text(&output.stdout),
            format!(
                "pod {POD_ID}\ngpu L40S\ncost_per_hr 1.09\nurl https://{POD_ID}-8000.proxy.runpod.net\n\
                 preset {PRESET}\nmodel qwen3.8-27b@fp8\nchosen {gpu} {price} USD/hr\npods_entry {entry}\n",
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
                 {PRESET}\tqwen3.8-27b@fp8\tQwen/Qwen3.8-27B-FP8\t{gpu}\t{price}\t2.00\n"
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
    assert_eq!(body["model"], json!("qwen3.8-27b@fp8"), "{body}");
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
            model: "qwen3.8-27b@fp8".to_owned(),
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
