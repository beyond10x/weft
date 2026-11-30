//! `weft runpod pods|start|stop|terminate` (`story:runpod-pod-command`): the operator's command
//! for a pod on Runpod's secure cloud whose vLLM server takes an API key, over the Runpod adapter
//! of [`weft_platform::providers::runpod`].
//!
//! ```text
//! weft runpod pods [--key-file <file>] [--base-url <url>]
//! weft runpod start --gpu <type id> --model <hf model> --vllm-key-file <file> [--name <name>]
//!      [--max-model-len <n>] [--max-num-seqs <n>] [--gpu-memory-utilization <f>]
//!      [--volume-gb <n>] [--container-disk-gb <n>] [--image <image>] [--key-file <file>]
//!      [--base-url <url>]
//! weft runpod start --preset <id> --vllm-key-file <file> [--key-secret <name>] [--name <name>]
//!      [--key-file <file>] [--base-url <url>]
//! weft runpod presets [--key-file <file>] [--base-url <url>]
//! weft runpod stop <pod id> [--key-file <file>] [--base-url <url>]
//! weft runpod terminate <pod id> [--key-file <file>] [--base-url <url>]
//! ```
//!
//! The Runpod key is read from the file `--key-file` names, else from standard input (one line
//! without echo from a terminal); never from an argument. `--base-url` is Runpod's GraphQL URL
//! (default [`runpod::DEFAULT_BASE_URL`]; tests point it at a stub on loopback); the pod create of
//! `start` goes to [`runpod::CREATE_PATH`] on its host.
//!
//! - `pods` sends [`runpod::PODS`] and prints a header line and one line per pod, tab-separated:
//!   id, name, GPU, GPU count, status, cost per hour (US dollars), and `secure` or `community`
//!   (`-` where Runpod answers nothing).
//! - `start` sends one pod create of Runpod's REST API v2 through
//!   [`runpod::Runpod::start_pod_with_key`], so the adapter's guards hold: the pod is created on
//!   the secure cloud, and no argument names a cloud type. The container runs
//!   [`runpod::PodSpec::argv`] as its entrypoint: vLLM's server for `--model`, with
//!   `--max-model-len`, `--max-num-seqs` and `--gpu-memory-utilization` when given, and the key of
//!   the file `--vllm-key-file` (required) as its `VLLM_API_KEY` environment variable. The model is
//!   downloaded to the volume ([`runpod::MODEL_CACHE`] as the create's `env`), so a resume after a
//!   stop reads it from there; `--volume-gb` defaults to [`runpod::DEFAULT_VOLUME_GB`] and
//!   `--container-disk-gb` to [`runpod::DEFAULT_CONTAINER_DISK_GB`]. It prints four lines:
//!   `pod <id>`, `gpu <GPU>`, `cost_per_hr <dollars>` and `url <proxy URL>`.
//! - `start --preset <id>` (`story:runpod-model-presets`) starts a preset of the committed
//!   catalogue ([`presets`]) through [`runpod::Runpod::start_preset`]: it reads the secure price of
//!   each of the preset's GPU types and creates the pod on the first in stock at or under the
//!   preset's ceiling, with the preset's image, model, vLLM settings and further vLLM arguments
//!   (after the fixed ones of [`runpod::PodSpec::argv`]); it takes none of the flags the preset
//!   sets (`--gpu`, `--model`, `--max-model-len`, `--max-num-seqs`, `--gpu-memory-utilization`,
//!   `--volume-gb`, `--container-disk-gb`, `--image`). Besides the four lines it prints `preset
//!   <id>`, `model <served model>`, `chosen <GPU type> <price> USD/hr` and `pods_entry <JSON>`, the
//!   entry of `settings.pods` that routes the model to the pod (with `key_secret` when
//!   `--key-secret` names the secret that holds the vLLM key). No GPU type in stock at or under the
//!   ceiling exits 1 naming the prices read, and no deploy is sent.
//! - `presets` prints a header line and one line per preset of the catalogue, tab-separated: id,
//!   served model, model, the GPU type a start would take and its price per hour (`-` for none),
//!   and the ceiling.
//! - `stop` sends `podStop` and prints `pod <id> <desired status>`; `terminate` sends
//!   `podTerminate`, which removes the pod and its volume, and prints `pod <id> terminated`.
//!
//! No output and no message holds a key or an argument's value. Arguments that do not read exit
//! 2 before any request, and so does a start the adapter refuses before sending it; a request
//! that fails exits 1 with the adapter's reason word.

use std::time::Duration;

use serde_json::{json, Map, Value};
use weft_platform::providers::runpod::presets::{self, PresetError};
use weft_platform::providers::runpod::{self, PodSpec, Runpod, Settings, StartError};
use weft_platform::providers::{PlainHttp, Secret};

/// The usage of [`cli`].
pub const USAGE: &str = "usage: weft runpod pods [--key-file <file>] [--base-url <url>]
       weft runpod start --gpu <type id> --model <hf model> --vllm-key-file <file> [--name <name>]
            [--max-model-len <n>] [--max-num-seqs <n>] [--gpu-memory-utilization <f>]
            [--volume-gb <n, default 80>] [--container-disk-gb <n, default 20>] [--image <image>]
            [--key-file <file>] [--base-url <url>]
       weft runpod start --preset <id> --vllm-key-file <file> [--key-secret <name>] [--name <name>]
            [--key-file <file>] [--base-url <url>]
       weft runpod presets [--key-file <file>] [--base-url <url>]
       weft runpod stop <pod id> [--key-file <file>] [--base-url <url>]
       weft runpod terminate <pod id> [--key-file <file>] [--base-url <url>]
The Runpod key is read from --key-file, else from standard input.";

/// How long one request to Runpod waits to connect, and for each read and write.
const TIMEOUT: Duration = Duration::from_secs(30);

/// The options every subcommand takes.
const COMMON: [&str; 2] = ["--base-url", "--key-file"];

/// The options `start` takes besides [`COMMON`].
const START: [&str; 12] = [
    "--gpu",
    "--model",
    "--name",
    "--max-model-len",
    "--max-num-seqs",
    "--gpu-memory-utilization",
    "--volume-gb",
    "--container-disk-gb",
    "--image",
    "--vllm-key-file",
    "--preset",
    "--key-secret",
];

/// The options of `start` a preset sets, which `start --preset` refuses.
const PRESET_SETS: [&str; 8] = [
    "--gpu",
    "--model",
    "--max-model-len",
    "--max-num-seqs",
    "--gpu-memory-utilization",
    "--volume-gb",
    "--container-disk-gb",
    "--image",
];

/// Why [`cli`] did not answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliError {
    /// The arguments, a key file, or a start the adapter refused before sending it: nothing was
    /// sent (exit 2).
    Usage(String),
    /// A request to Runpod failed (exit 1).
    Failed(String),
}

impl CliError {
    /// The exit code: 2 for [`CliError::Usage`], 1 for [`CliError::Failed`].
    pub fn code(&self) -> u8 {
        match self {
            Self::Usage(_) => 2,
            Self::Failed(_) => 1,
        }
    }
}

impl std::fmt::Display for CliError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Usage(message) | Self::Failed(message) => f.write_str(message),
        }
    }
}

fn usage(message: impl Into<String>) -> CliError {
    CliError::Usage(message.into())
}

/// The arguments after the subcommand: options by name, and the positional words.
struct Arguments {
    options: Vec<(String, String)>,
    positional: Vec<String>,
}

impl Arguments {
    /// Reads `words`, taking the options `allowed`.
    ///
    /// # Errors
    ///
    /// An option not in `allowed` (named when it is made of letters and `-` only), one without a
    /// value or given twice. No message holds a value.
    fn read(words: &[String], allowed: &[&str]) -> Result<Self, CliError> {
        let mut options: Vec<(String, String)> = Vec::new();
        let mut positional = Vec::new();
        let mut words = words.iter();
        while let Some(word) = words.next() {
            if !word.starts_with("--") {
                positional.push(word.clone());
                continue;
            }
            if !allowed.contains(&word.as_str()) {
                let named = word.chars().all(|c| c.is_ascii_lowercase() || c == '-');
                return Err(usage(if named {
                    format!("unknown argument {word}")
                } else {
                    "an unknown argument".to_owned()
                }));
            }
            let value = words
                .next()
                .ok_or_else(|| usage(format!("{word} needs a value")))?;
            if options.iter().any(|(name, _)| name == word) {
                return Err(usage(format!("{word} is given twice")));
            }
            options.push((word.clone(), value.clone()));
        }
        Ok(Self {
            options,
            positional,
        })
    }

    fn get(&self, name: &str) -> Option<&str> {
        self.options
            .iter()
            .find(|(option, _)| option == name)
            .map(|(_, value)| value.as_str())
    }

    /// The option `name` as a whole number, when given.
    fn number(&self, name: &str) -> Result<Option<u64>, CliError> {
        self.get(name)
            .map(|text| {
                text.parse::<u64>()
                    .map_err(|_| usage(format!("{name} needs a whole number")))
            })
            .transpose()
    }
}

/// `weft runpod <args>` (`args` after `runpod`): the text to print, without a final line break.
///
/// # Errors
///
/// [`CliError::Usage`] for arguments that do not read, a key file that does not read or is
/// empty, or a start the adapter refuses before sending it; [`CliError::Failed`] for a request
/// that failed, with the adapter's reason word. No message holds a key or an argument's value.
pub fn cli(args: &[String]) -> Result<String, CliError> {
    let Some((command, rest)) = args.split_first() else {
        return Err(usage("expected pods, presets, start, stop or terminate"));
    };
    match command.as_str() {
        "pods" => {
            let arguments = Arguments::read(rest, &COMMON)?;
            no_positional(&arguments)?;
            let adapter = adapter(&arguments, None)?;
            let key = runpod_key(&arguments)?;
            let pods = adapter.list_pods(&key).map_err(failed)?;
            Ok(pods_table(&pods))
        }
        "presets" => {
            let arguments = Arguments::read(rest, &COMMON)?;
            no_positional(&arguments)?;
            let adapter = adapter(&arguments, None)?;
            let key = runpod_key(&arguments)?;
            presets_table(&adapter, &key)
        }
        "start" => {
            let allowed: Vec<&str> = COMMON.iter().chain(START.iter()).copied().collect();
            let arguments = Arguments::read(rest, &allowed)?;
            no_positional(&arguments)?;
            if arguments.get("--preset").is_some() {
                start_preset(&arguments)
            } else if arguments.get("--key-secret").is_some() {
                Err(usage("--key-secret goes with --preset"))
            } else {
                start(&arguments)
            }
        }
        "stop" | "terminate" => {
            let arguments = Arguments::read(rest, &COMMON)?;
            let id = match arguments.positional.as_slice() {
                [id] => id.clone(),
                [] => return Err(usage(format!("{command} needs a pod id"))),
                _ => return Err(usage(format!("{command} takes one pod id"))),
            };
            let adapter = adapter(&arguments, None)?;
            if runpod::Runpod::status_query(&id).is_err() {
                return Err(usage("the pod id is not one: letters, digits, - and _"));
            }
            let key = runpod_key(&arguments)?;
            if command == "stop" {
                let pod = adapter.stop_pod(&id, &key).map_err(failed)?;
                Ok(format!(
                    "pod {} {}",
                    shown(&pod.id),
                    shown(pod.desired_status.as_deref().unwrap_or("unknown"))
                ))
            } else {
                adapter.terminate_pod(&id, &key).map_err(failed)?;
                Ok(format!("pod {} terminated", shown(&id)))
            }
        }
        _ => Err(usage("expected pods, presets, start, stop or terminate")),
    }
}

/// `start --preset`: the preset of the catalogue, its vLLM key, the Runpod key, the prices, one
/// deploy.
fn start_preset(arguments: &Arguments) -> Result<String, CliError> {
    if let Some(flag) = PRESET_SETS
        .iter()
        .find(|flag| arguments.get(flag).is_some())
    {
        return Err(usage(format!(
            "--preset takes no {flag}: the preset sets it"
        )));
    }
    let known: Vec<&str> = presets::catalogue()
        .iter()
        .map(|preset| preset.id.as_str())
        .collect();
    let preset = arguments
        .get("--preset")
        .and_then(presets::find)
        .ok_or_else(|| {
            usage(format!(
                "--preset: not a preset of the catalogue ({})",
                known.join(", ")
            ))
        })?;
    let key_secret = match arguments.get("--key-secret") {
        Some(name) if presets::key_secret_name(name) => Some(name),
        Some(_) => {
            return Err(usage(
                "--key-secret: a secret name, lower-case letters, digits and - inside",
            ))
        }
        None => None,
    };
    let name = arguments.get("--name");
    preset
        .pod_spec(&preset.gpu_types[0], name)
        .check()
        .map_err(refused)?;
    let mut settings = Map::new();
    if let Some(url) = arguments.get("--base-url") {
        settings.insert("base_url".to_owned(), json!(url));
    }
    if let Some(key_secret) = key_secret {
        settings.insert("pod_key_secret".to_owned(), json!(key_secret));
    }
    let settings = Settings::read(0, &settings)
        .map_err(|error| usage(format!("--base-url: {}", error.reason)))?;
    let adapter = Runpod::new(settings, std::sync::Arc::new(PlainHttp::new(TIMEOUT)));
    let vllm_key = key_file(
        "--vllm-key-file",
        arguments
            .get("--vllm-key-file")
            .ok_or_else(|| usage("--vllm-key-file <file> is required: the pod's vLLM API key"))?,
    )?;
    let key = runpod_key(arguments)?;
    let started = adapter
        .start_preset(preset, Some(&vllm_key), name, &key)
        .map_err(|error| match error {
            PresetError::Start(StartError::Failed(_)) | PresetError::Prices(_) => {
                CliError::Failed(format!("Runpod answered {}", error.reason()))
            }
            PresetError::NoGpuUnderCeiling { .. } => CliError::Failed(error.to_string()),
            PresetError::Start(before_sending) => refused(before_sending),
        })?;
    let cost = started.pod.cost_per_hr.map_or_else(
        || started.per_hr.dollars().to_string(),
        |cost| cost.to_string(),
    );
    Ok(format!(
        "pod {id}\ngpu {gpu}\ncost_per_hr {cost}\nurl https://{id}-{port}.proxy.runpod.net\n\
         preset {preset}\nmodel {model}\nchosen {chosen} {price} USD/hr\npods_entry {entry}",
        id = shown(&started.pod.id),
        gpu = shown(started.pod.gpu.as_deref().unwrap_or(&started.gpu)),
        port = runpod::MODEL_PORT,
        preset = preset.id,
        model = preset.served_model,
        chosen = shown(&started.gpu),
        price = started.per_hr,
        entry = presets::pod_entry(&started.route),
    ))
}

/// The lines of `presets`: each preset of the catalogue with the GPU type a start would take now
/// and its price.
fn presets_table(adapter: &Runpod, key: &Secret) -> Result<String, CliError> {
    let mut lines = vec!["id\tserved_model\tmodel\tgpu\tper_hr_usd\tceiling_usd".to_owned()];
    for preset in presets::catalogue() {
        let offering = adapter
            .preset_offering(preset, key)
            .map_err(|failure| CliError::Failed(format!("Runpod answered {}", failure.reason())))?;
        let price = offering.price.as_ref();
        lines.push(
            [
                preset.id.clone(),
                preset.served_model.clone(),
                preset.model.clone(),
                price
                    .and_then(|price| price.machine.as_deref())
                    .map_or_else(|| "-".to_owned(), shown),
                price
                    .and_then(|price| price.per_hr)
                    .map_or_else(|| "-".to_owned(), |price| price.to_string()),
                preset.max_price_per_hr.to_string(),
            ]
            .join("\t"),
        );
    }
    Ok(lines.join("\n"))
}

/// `start`: the pod of the arguments, its vLLM key, the Runpod key, one deploy.
fn start(arguments: &Arguments) -> Result<String, CliError> {
    let adapter = adapter(arguments, arguments.get("--image"))?;
    let mut request = Map::new();
    let gpu = arguments
        .get("--gpu")
        .ok_or_else(|| usage("--gpu <type id> is required"))?;
    request.insert("gpu_type_id".to_owned(), json!(gpu));
    let model = arguments
        .get("--model")
        .ok_or_else(|| usage("--model <hf model> is required"))?;
    request.insert("model".to_owned(), json!(model));
    if let Some(name) = arguments.get("--name") {
        request.insert("name".to_owned(), json!(name));
    }
    for (option, field) in [
        ("--max-model-len", "max_model_len"),
        ("--max-num-seqs", "max_num_seqs"),
        ("--volume-gb", "volume_gb"),
        ("--container-disk-gb", "container_disk_gb"),
    ] {
        if let Some(number) = arguments.number(option)? {
            request.insert(field.to_owned(), json!(number));
        }
    }
    if let Some(text) = arguments.get("--gpu-memory-utilization") {
        let share = text
            .parse::<f64>()
            .ok()
            .filter(|share| share.is_finite())
            .ok_or_else(|| usage("--gpu-memory-utilization needs a number"))?;
        request.insert("gpu_memory_utilization".to_owned(), json!(share));
    }
    let spec = PodSpec::read(&Value::Object(request)).map_err(refused)?;
    let vllm_key = key_file(
        "--vllm-key-file",
        arguments
            .get("--vllm-key-file")
            .ok_or_else(|| usage("--vllm-key-file <file> is required: the pod's vLLM API key"))?,
    )?;
    let key = runpod_key(arguments)?;
    let pod = adapter
        .start_pod_with_key(&spec, Some(&vllm_key), &key)
        .map_err(|error| match error {
            StartError::Failed(_) => failed(error),
            refused_before_sending => refused(refused_before_sending),
        })?;
    let cost = pod
        .cost_per_hr
        .map_or_else(|| "unknown".to_owned(), |cost| cost.to_string());
    Ok(format!(
        "pod {id}\ngpu {gpu}\ncost_per_hr {cost}\nurl https://{id}-{port}.proxy.runpod.net",
        id = shown(&pod.id),
        gpu = shown(pod.gpu.as_deref().unwrap_or(&spec.gpu_type_id)),
        port = runpod::MODEL_PORT,
    ))
}

/// A refusal before any request: the field and the reason, never a value.
fn refused(error: StartError) -> CliError {
    usage(error.to_string())
}

/// A request that failed: the reason word.
fn failed(error: StartError) -> CliError {
    match error {
        StartError::Failed(failure) => {
            CliError::Failed(format!("Runpod answered {}", failure.reason()))
        }
        other => refused(other),
    }
}

fn no_positional(arguments: &Arguments) -> Result<(), CliError> {
    if arguments.positional.is_empty() {
        Ok(())
    } else {
        Err(usage(format!(
            "unexpected argument at position {}",
            arguments.positional.len()
        )))
    }
}

/// The adapter of `--base-url` and `image`.
fn adapter(arguments: &Arguments, image: Option<&str>) -> Result<Runpod, CliError> {
    let mut settings = Map::new();
    if let Some(url) = arguments.get("--base-url") {
        settings.insert("base_url".to_owned(), json!(url));
    }
    if let Some(image) = image {
        settings.insert("image".to_owned(), json!(image));
    }
    let settings = Settings::read(0, &settings).map_err(|error| {
        let option = match error.field.as_str() {
            "settings.image" => "--image",
            _ => "--base-url",
        };
        usage(format!("{option}: {}", error.reason))
    })?;
    Ok(Runpod::new(
        settings,
        std::sync::Arc::new(PlainHttp::new(TIMEOUT)),
    ))
}

/// The Runpod key: the file `--key-file` names, else standard input.
fn runpod_key(arguments: &Arguments) -> Result<Secret, CliError> {
    match arguments.get("--key-file") {
        Some(path) => key_file("--key-file", path),
        None => {
            let text = crate::secrets::read_hidden("Runpod key").map_err(usage)?;
            if text.is_empty() {
                return Err(usage(
                    "no Runpod key on standard input (or give --key-file)",
                ));
            }
            Ok(Secret::new(text))
        }
    }
}

/// The key in the file `path`, less one trailing line break.
fn key_file(option: &str, path: &str) -> Result<Secret, CliError> {
    let mut text = std::fs::read_to_string(path)
        .map_err(|error| usage(format!("{option} {path}: {error}")))?;
    if text.ends_with('\n') {
        text.pop();
        if text.ends_with('\r') {
            text.pop();
        }
    }
    if text.is_empty() {
        return Err(usage(format!("{option} {path}: the file holds no key")));
    }
    Ok(Secret::new(text))
}

/// `text` with each control character (a tab, a line break among them) as a space, so a value
/// Runpod answers stays in its column and line.
fn shown(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

/// The lines of `pods`.
fn pods_table(pods: &[runpod::PodListing]) -> String {
    let mut lines = vec!["id\tname\tgpu\tgpu_count\tstatus\tcost_per_hr\tcloud".to_owned()];
    for pod in pods {
        let cloud = match pod.secure_cloud {
            Some(true) => "secure",
            Some(false) => "community",
            None => "-",
        };
        lines.push(
            [
                shown(&pod.id),
                shown(&pod.name),
                shown(pod.gpu.as_deref().unwrap_or("-")),
                pod.gpu_count
                    .map_or_else(|| "-".to_owned(), |n| n.to_string()),
                shown(pod.desired_status.as_deref().unwrap_or("-")),
                pod.cost_per_hr
                    .map_or_else(|| "-".to_owned(), |cost| cost.to_string()),
                cloud.to_owned(),
            ]
            .join("\t"),
        );
    }
    lines.join("\n")
}
