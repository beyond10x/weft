//! The Runpod adapter: the first provider of the registry, `contributes: [machines, offerings]`.
//!
//! For the registry it sends three queries of Runpod's GraphQL API, each a `POST` of
//! `{"query": …}` to the base URL with the key as `Authorization: Bearer <key>`:
//!
//! - the check, [`CHECK`]: `myself { id }`; a `401` or `403` (or an error that says
//!   `unauthorized`) is [`Failure::CredentialRefused`];
//! - machines, [`GPU_TYPES`]: each GPU type as a [`MachineType`] (its id as the device kind,
//!   `maxGpuCount` as the count, `memoryInGb` as the memory; each unknown when Runpod answers
//!   `null`);
//! - offerings, [`ENDPOINTS`]: each serverless endpoint of the account as an [`Offering`] of
//!   `model_endpoint`.
//!
//! Besides the registry's calls, the adapter starts, stops and removes an on-demand pod that serves
//! one model with vLLM (`story:runpod-secure-pods`): [`Runpod::start_pod`] sends the pod create of
//! Runpod's REST API v2 (`POST /v2/pods`, [`Runpod::create_url`]), [`Runpod::stop_pod`] `podStop`,
//! [`Runpod::terminate_pod`] `podTerminate`. Every pod runs on Runpod's secure cloud: a
//! [`PodSpec`] has no cloud type, the create always writes [`CLOUD_TYPE`] as its `cloud`, a request
//! or a setting that names another cloud type is refused ([`StartError::CloudTypeRefused`]), and
//! [`secure_create`] checks the body once more before it is sent. Neither the gateway nor the
//! control host calls `start_pod` or `terminate_pod`.
//!
//! The operator's command `weft runpod pods|start|stop|terminate` (`story:runpod-pod-command`)
//! calls them, and [`Runpod::list_pods`] ([`PODS`]). Its `start` goes through
//! [`Runpod::start_pod_with_key`]: the container's command is the whole argv of vLLM's server
//! ([`PodSpec::argv`], `story:runpod-pod-entrypoint`), sent as the create's `entrypoint` with an
//! empty `cmd`, so the image's own `ENTRYPOINT` and `CMD` take no part. The server gets an API key
//! as the environment variable [`API_KEY_ENV`], which it reads when `--api-key` is not given; the
//! key is not in the argv. A pod of `settings.pods` may name the secret of that key
//! (`key_secret`), which the gateway sends to the pod as its bearer, and names the model the pod
//! serves as `<name>@<version>`, whose `<name>` ([`PodRoute::name`]) is the model the gateway asks
//! the pod for: a pod started for `<model>` serves it under [`PodSpec::served_model_name`],
//! `<model>` itself. Every pod keeps its model on its volume (`story:runpod-model-on-volume`): the
//! create's `env` sets [`MODEL_CACHE_ENV`] to [`MODEL_CACHE`], under [`VOLUME_MOUNT`], and the
//! default volume ([`DEFAULT_VOLUME_GB`]) holds a model of about 30 GB with room for a second.
//!
//! A preset ([`presets`], `story:runpod-model-presets`) is an approved model with its GPU types,
//! image, vLLM settings, disks and price ceiling, from the committed catalogue
//! `runpod/presets.json`. An entry's `settings.presets` lists those it offers: each is an offering
//! with the live secure price of the GPU type it would start on, and starts with
//! [`Runpod::start_preset`] on the first GPU type in stock at or under its ceiling.
//!
//! The model gateway routes a model to a pod the operator named (`story:runpod-idle-scale-down`,
//! `settings.pods`, [`PodRoute`]) and, with `settings.scale_down` enabled ([`ScaleDown`]), stops an
//! idle pod with [`Runpod::stop_pod`] and resumes it on a request with [`Runpod::resume_pod`]
//! (`podResume`, whose input is unverified). It never creates or removes a pod.
//!
//! The settings are `base_url` (default [`DEFAULT_BASE_URL`]; tests point it at a stub on
//! loopback; the pod create goes to [`CREATE_PATH`] on its scheme, host and port), `image` (default [`DEFAULT_IMAGE`]), the image a pod serves its model with, `pods`
//! and `scale_down`. The adapter is called only once the provider's secret resolved.
//!
//! The pod create follows Runpod's documentation of its REST API v2, "Create a pod"
//! (<https://docs.runpod.io/api-reference-v2/pods/create-a-pod>, read 2026-11-29): `POST /v2/pods`
//! on `https://api.runpod.io` with the key as the bearer; the body's `name`, `image`, `cloud`
//! (`SECURE` or `COMMUNITY`), `gpu: {id, count}`, `entrypoint` ("Container ENTRYPOINT in exec form,
//! overriding the image's own"), `cmd` ("Container CMD in exec form ... Send `[]` to clear"), `env`
//! (an object of strings), `ports` (a list of `"<port>/http"`), `disk` (the container disk in GB)
//! and `mounts.persistent: {size, path}`; the answer `201` with the pod (`id`, `status`, `cost`,
//! `gpu`). The GraphQL deploy weft sent before set only `dockerArgs`, documented as "Overrides the
//! container's default start command" (GraphQL SDK, "Configurations"); a live pod started that way
//! restarted again and again and never served. The argv and the environment are those of a start
//! of the same image and model that served (`github.com/beyond10x/llm-gateway`, crate
//! `llm-runpod`).
//!
//! The other pod calls follow Runpod's public GraphQL documentation (the pages "Manage Pods" and
//! "Configurations" of its GraphQL SDK, read 2026-11-29). Verified there: `podStop` and
//! `podTerminate` taking `input: {podId}`, `podStop` answering `id desiredStatus`, and
//! `podTerminate` answering no fields. [`PODS`] answered on 2026-11-29 with the fields it names.
//! Unverified: the create's answer (no live pod was started with it); that the image's vLLM reads
//! [`API_KEY_ENV`] follows vLLM's documentation and source, not a started pod; that it downloads
//! the model under [`MODEL_CACHE_ENV`] follows Hugging Face's documentation of that variable, also
//! not a started pod.

use std::sync::Arc;

use serde_json::{json, Map, Value};

use super::{
    Adapter, ConfigError, Contribution, Failure, HttpClient, HttpRequest, Listing, MachineType,
    Offering, Secret, TransportError, MODEL_ENDPOINT,
};

pub mod presets;

/// The adapter's name in a config entry.
pub const ADAPTER: &str = "runpod";

/// What Runpod may contribute.
pub const CONTRIBUTES: [Contribution; 2] = [Contribution::Machines, Contribution::Offerings];

/// Runpod's GraphQL endpoint.
pub const DEFAULT_BASE_URL: &str = "https://api.runpod.io/graphql";

/// The check: the account the key belongs to.
pub const CHECK: &str = "query { myself { id } }";

/// The GPU types Runpod offers.
pub const GPU_TYPES: &str = "query { gpuTypes { id displayName memoryInGb maxGpuCount } }";

/// The serverless endpoints of the account.
pub const ENDPOINTS: &str = "query { myself { endpoints { id name } } }";

/// The image a pod serves its model with when the entry names none: vLLM's OpenAI-compatible
/// server, whose entrypoint is `vllm serve`.
pub const DEFAULT_IMAGE: &str = "vllm/vllm-openai:v0.29.0";

/// The one cloud type a pod is deployed on: Runpod's secure cloud (its own data centers and
/// vetted partners). There is no other: no setting, request field or argument chooses
/// `COMMUNITY` or `ALL`.
pub const CLOUD_TYPE: &str = "SECURE";

/// The port of vLLM's OpenAI-compatible API in the pod, exposed as `8000/http`.
pub const MODEL_PORT: u16 = 8000;

/// The environment variable that names the model in the pod.
pub const MODEL_ENV: &str = "MODEL_NAME";

/// The environment variable that holds the API key of the pod's vLLM server: vLLM's OpenAI server
/// takes the key from `--api-key` or, when that is not given, from this variable, and then answers
/// `401` to a request under `/v1` without `Authorization: Bearer <key>`.
pub const API_KEY_ENV: &str = "VLLM_API_KEY";

/// The path of the pod create of Runpod's REST API v2, served on the host of its GraphQL API
/// (`https://api.runpod.io/v2/pods`).
pub const CREATE_PATH: &str = "/v2/pods";

/// The environment variable of PyTorch's CUDA allocator settings, and the value a pod gets:
/// segments that grow, so less of the GPU's memory is left unused between them.
pub const CUDA_ALLOC_ENV: &str = "PYTORCH_CUDA_ALLOC_CONF";

/// The value of [`CUDA_ALLOC_ENV`] in a pod.
pub const CUDA_ALLOC: &str = "expandable_segments:True";

/// The pods of the account (answered on 2026-11-29 by Runpod's GraphQL API).
pub const PODS: &str = "query { myself { pods { id name desiredStatus gpuCount costPerHr machine { gpuDisplayName secureCloud } } } }";

/// Where the pod's volume is mounted.
pub const VOLUME_MOUNT: &str = "/workspace";

/// The environment variable of the Hugging Face cache, where vLLM downloads the model
/// (`story:runpod-model-on-volume`).
pub const MODEL_CACHE_ENV: &str = "HF_HOME";

/// The Hugging Face cache of every pod, under [`VOLUME_MOUNT`]: Runpod resets the container disk
/// when a pod stops and keeps the volume, so a resume reads the model from here.
pub const MODEL_CACHE: &str = "/workspace/huggingface";

/// The volume of a start request that names none, in GB: the weights of `Qwen/Qwen3.8-27B-FP8`
/// (about 30 GB) with room for a second download.
pub const DEFAULT_VOLUME_GB: u64 = 80;

/// The container disk of a start request that names none, in GB. The model is on the volume.
pub const DEFAULT_CONTAINER_DISK_GB: u64 = 20;

/// The settings of a Runpod entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    /// Where the queries go.
    pub base_url: String,
    /// The image a pod serves its model with.
    pub image: String,
    /// The pods the operator named, each with the model the gateway routes to it.
    pub pods: Vec<PodRoute>,
    /// Whether and when the gateway stops an idle pod and resumes it on a request.
    pub scale_down: ScaleDown,
    /// The presets of the catalogue the entry offers ([`presets`], `story:runpod-model-presets`),
    /// by id: each is listed as an offering with its price, and only these start from the console.
    pub presets: Vec<String>,
    /// The name of the secret whose value is the API key of a pod started from a preset; never a
    /// value.
    pub pod_key_secret: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            base_url: DEFAULT_BASE_URL.to_owned(),
            image: DEFAULT_IMAGE.to_owned(),
            pods: Vec::new(),
            scale_down: ScaleDown::default(),
            presets: Vec::new(),
            pod_key_secret: None,
        }
    }
}

/// The seconds a request waits for a resumed pod when `scale_down` names none.
pub const DEFAULT_RESUME_SECONDS: u64 = 300;

/// One pod the operator named (`settings.pods`): its id, the model the gateway routes to it, and
/// where its OpenAI-compatible endpoint is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PodRoute {
    /// Runpod's id of the pod.
    pub id: String,
    /// The model it serves, `<name>@<version>`.
    pub model: String,
    /// Its endpoint's base URL, when the entry names one; else [`PodRoute::endpoint`] is Runpod's
    /// proxy.
    pub base_url: Option<String>,
    /// The GPUs a resume asks for (default 1).
    pub gpu_count: u64,
    /// The name of the secret that holds the API key of the pod's vLLM server, when the entry
    /// names one (`key_secret`, `story:runpod-pod-command`): the gateway sends it as
    /// `Authorization: Bearer <key>`. Never a value.
    pub key_secret: Option<String>,
}

impl PodRoute {
    /// The base URL of the pod's OpenAI-compatible API: `base_url`, else Runpod's proxy of
    /// [`MODEL_PORT`], `https://<pod id>-8000.proxy.runpod.net/v1`.
    pub fn endpoint(&self) -> String {
        self.base_url
            .clone()
            .unwrap_or_else(|| format!("https://{}-{MODEL_PORT}.proxy.runpod.net/v1", self.id))
    }

    /// The model's `<name>`, the name the pod's server knows it by.
    pub fn name(&self) -> &str {
        self.model
            .rsplit_once('@')
            .map_or(self.model.as_str(), |(name, _)| name)
    }
}

/// The keys a pod of `settings.pods` may have.
const POD_ROUTE_KEYS: [&str; 5] = ["id", "model", "base_url", "gpu_count", "key_secret"];

/// Whether `name` is a DNS label, the form of a secret name the local weft grants: lower-case
/// letters, digits and `-`, not at either end, not empty.
fn dns_label(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('-')
        && !name.ends_with('-')
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// The keys of `settings.scale_down`.
const SCALE_DOWN_KEYS: [&str; 3] = ["enabled", "idle_seconds", "resume_seconds"];

/// Whether `url` is an `http://` or `https://` URL.
fn http_url(url: &str) -> bool {
    url.starts_with("http://") || url.starts_with("https://")
}

/// Whether `id` is a pod id: letters, digits, `-` and `_`, not empty.
fn pod_id_text(id: &str) -> bool {
    !id.is_empty()
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// The pods of `settings.pods` of entry `entry`.
///
/// # Errors
///
/// A value that is not a list of objects, a key not in [`POD_ROUTE_KEYS`], an id that is not a pod
/// id, a model that is not `<name>@<version>` (both parts non-empty, no space, quote or control
/// character), a `base_url` that is not `http://` or `https://`, a `gpu_count` that is not a
/// positive whole number, a `key_secret` that is not a DNS label ([`dns_label`]), or an id or
/// model an earlier pod names.
fn read_pods(entry: usize, value: &Value) -> Result<Vec<PodRoute>, ConfigError> {
    let list = value.as_array().ok_or_else(|| {
        ConfigError::field(
            entry,
            "settings.pods",
            "a list of pods {id, model, base_url, gpu_count, key_secret}",
        )
    })?;
    let mut pods: Vec<PodRoute> = Vec::with_capacity(list.len());
    for (index, pod) in list.iter().enumerate() {
        let at = |key: &str| format!("settings.pods[{index}].{key}");
        let object = pod.as_object().ok_or_else(|| {
            ConfigError::field(
                entry,
                format!("settings.pods[{index}]"),
                "an object {id, model, base_url, gpu_count, key_secret}",
            )
        })?;
        if let Some(key) = object
            .keys()
            .find(|key| !POD_ROUTE_KEYS.contains(&key.as_str()))
        {
            return Err(ConfigError::field(
                entry,
                at(key),
                "not a field of a pod (id, model, base_url, gpu_count, key_secret)",
            ));
        }
        let id = object
            .get("id")
            .and_then(Value::as_str)
            .filter(|id| pod_id_text(id))
            .ok_or_else(|| {
                ConfigError::field(
                    entry,
                    at("id"),
                    "required, a pod id of letters, digits, - and _",
                )
            })?
            .to_owned();
        let model = object
            .get("model")
            .and_then(Value::as_str)
            .filter(|model| {
                model.chars().all(plain)
                    && model
                        .rsplit_once('@')
                        .is_some_and(|(name, version)| !name.is_empty() && !version.is_empty())
            })
            .ok_or_else(|| {
                ConfigError::field(
                    entry,
                    at("model"),
                    "required, <name>@<version> without spaces, quotes or control characters",
                )
            })?
            .to_owned();
        let base_url = match object.get("base_url") {
            None | Some(Value::Null) => None,
            Some(url) => Some(
                url.as_str()
                    .filter(|url| http_url(url))
                    .ok_or_else(|| {
                        ConfigError::field(entry, at("base_url"), "an http:// or https:// URL")
                    })?
                    .to_owned(),
            ),
        };
        let gpu_count = match object.get("gpu_count") {
            None => 1,
            Some(count) => count.as_u64().filter(|count| *count > 0).ok_or_else(|| {
                ConfigError::field(entry, at("gpu_count"), "a positive whole number")
            })?,
        };
        let key_secret = match object.get("key_secret") {
            None | Some(Value::Null) => None,
            Some(name) => Some(
                name.as_str()
                    .filter(|name| dns_label(name))
                    .ok_or_else(|| {
                        ConfigError::field(
                            entry,
                            at("key_secret"),
                            "a secret name: lower-case letters, digits and - inside",
                        )
                    })?
                    .to_owned(),
            ),
        };
        if pods.iter().any(|earlier| earlier.id == id) {
            return Err(ConfigError::field(
                entry,
                at("id"),
                format!("`{id}` names an earlier pod too"),
            ));
        }
        if pods.iter().any(|earlier| earlier.model == model) {
            return Err(ConfigError::field(
                entry,
                at("model"),
                format!("`{model}` is served by an earlier pod"),
            ));
        }
        pods.push(PodRoute {
            id,
            model,
            base_url,
            gpu_count,
            key_secret,
        });
    }
    Ok(pods)
}

impl ScaleDown {
    /// `settings.scale_down` of entry `entry`.
    ///
    /// # Errors
    ///
    /// A value that is not an object, a key not in [`SCALE_DOWN_KEYS`], an `enabled` that is not a
    /// boolean, an `idle_seconds` or `resume_seconds` that is not a positive whole number, or
    /// `enabled: true` without `idle_seconds`.
    fn read(entry: usize, value: &Value) -> Result<Self, ConfigError> {
        let object = value.as_object().ok_or_else(|| {
            ConfigError::field(
                entry,
                "settings.scale_down",
                "an object {enabled, idle_seconds, resume_seconds}",
            )
        })?;
        let mut read = Self::default();
        let seconds = |key: &str, value: &Value| {
            value
                .as_u64()
                .filter(|seconds| *seconds > 0)
                .ok_or_else(|| {
                    ConfigError::field(
                        entry,
                        format!("settings.scale_down.{key}"),
                        "a positive whole number of seconds",
                    )
                })
        };
        for (key, value) in object {
            match key.as_str() {
                "enabled" => {
                    read.enabled = value.as_bool().ok_or_else(|| {
                        ConfigError::field(entry, "settings.scale_down.enabled", "true or false")
                    })?;
                }
                "idle_seconds" => read.idle_seconds = Some(seconds(key, value)?),
                "resume_seconds" => read.resume_seconds = seconds(key, value)?,
                other => {
                    return Err(ConfigError::field(
                        entry,
                        format!("settings.scale_down.{other}"),
                        format!(
                            "not a setting of scale_down ({})",
                            SCALE_DOWN_KEYS.join(", ")
                        ),
                    ));
                }
            }
        }
        if read.enabled && read.idle_seconds.is_none() {
            return Err(ConfigError::field(
                entry,
                "settings.scale_down.idle_seconds",
                "required when enabled: the seconds without a request before a pod is stopped",
            ));
        }
        Ok(read)
    }

    /// The idle time and the resume wait, when enabled; `None` when the gateway never stops or
    /// resumes a pod.
    pub fn active(&self) -> Option<(u64, u64)> {
        match (self.enabled, self.idle_seconds) {
            (true, Some(idle)) => Some((idle, self.resume_seconds)),
            _ => None,
        }
    }
}

/// When the gateway stops an idle pod (`settings.scale_down`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScaleDown {
    /// Whether the gateway stops and resumes pods at all (default false).
    pub enabled: bool,
    /// The seconds without a request after which a pod is stopped; required when enabled.
    pub idle_seconds: Option<u64>,
    /// The seconds a request waits for a resumed pod to answer (default
    /// [`DEFAULT_RESUME_SECONDS`]).
    pub resume_seconds: u64,
}

impl Default for ScaleDown {
    fn default() -> Self {
        Self {
            enabled: false,
            idle_seconds: None,
            resume_seconds: DEFAULT_RESUME_SECONDS,
        }
    }
}

impl Settings {
    /// The settings of entry `entry` from `settings`.
    ///
    /// # Errors
    ///
    /// A key other than `base_url`, `image`, `cloud_type`, `pods` and `scale_down`, a `base_url`
    /// that is not an `http://` or `https://` URL, an `image` that is empty or holds a space, a
    /// quote or a control character, a `cloud_type` other than `SECURE`, a pod [`read_pods`]
    /// refuses, a `scale_down` [`ScaleDown::read`] refuses (`enabled: true` without
    /// `idle_seconds` among them), `presets` [`presets::read_ids`] refuses, or a
    /// `pod_key_secret` that is not a secret name.
    pub fn read(entry: usize, settings: &Map<String, Value>) -> Result<Self, ConfigError> {
        let mut read = Self::default();
        for (key, value) in settings {
            match key.as_str() {
                "pods" => read.pods = read_pods(entry, value)?,
                "scale_down" => read.scale_down = ScaleDown::read(entry, value)?,
                "presets" => read.presets = presets::read_ids(entry, value)?,
                "pod_key_secret" => {
                    read.pod_key_secret = Some(
                        value
                            .as_str()
                            .filter(|name| dns_label(name))
                            .ok_or_else(|| {
                                ConfigError::field(
                                    entry,
                                    "settings.pod_key_secret",
                                    "a secret name: lower-case letters, digits and - inside",
                                )
                            })?
                            .to_owned(),
                    );
                }
                "image" => {
                    read.image = value
                        .as_str()
                        .filter(|image| !image.is_empty() && image.chars().all(plain))
                        .ok_or_else(|| {
                            ConfigError::field(
                                entry,
                                "settings.image",
                                "an image name without spaces, quotes or control characters",
                            )
                        })?
                        .to_owned();
                }
                "cloud_type" if value.as_str() == Some(CLOUD_TYPE) => {}
                "cloud_type" => {
                    return Err(ConfigError::field(
                        entry,
                        "settings.cloud_type",
                        "only SECURE: weft deploys pods on Runpod's secure cloud only",
                    ));
                }
                "base_url" => {
                    read.base_url = value
                        .as_str()
                        .filter(|url| http_url(url))
                        .ok_or_else(|| {
                            ConfigError::field(
                                entry,
                                "settings.base_url",
                                "an http:// or https:// URL",
                            )
                        })?
                        .to_owned();
                }
                other => {
                    return Err(ConfigError::field(
                        entry,
                        format!("settings.{other}"),
                        "not a setting of runpod (base_url, image, cloud_type, pods, scale_down, \
                         presets, pod_key_secret)",
                    ));
                }
            }
        }
        Ok(read)
    }
}

/// A character an image name, a model name or a pod id may hold in the start command: no space, no
/// quote, no backslash, no control character.
fn plain(c: char) -> bool {
    !(c.is_whitespace() || c.is_control() || matches!(c, '"' | '\'' | '\\' | '`' | '$'))
}

/// A character a further argument of `vllm serve` ([`PodSpec::extra_args`]) may hold: no space and
/// no control character. Quotes are allowed: the argv is the create's `entrypoint` in exec form,
/// run without a shell, so a JSON value such as `{"enable_thinking":false}` reaches vLLM as it is.
fn argv_word(c: char) -> bool {
    !(c.is_whitespace() || c.is_control())
}

/// Why a pod was not started, stopped or removed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartError {
    /// The request named a cloud type other than [`CLOUD_TYPE`], or a mutation about to be sent
    /// did not name exactly that one. Nothing was sent.
    CloudTypeRefused {
        /// What was named, as JSON or as the mutation's text after `cloudType`.
        named: String,
    },
    /// A field of the request is missing or has a value the adapter does not send. Nothing was
    /// sent.
    Invalid { field: String, reason: String },
    /// Runpod's answer: the failure of the call ([`Failure`]).
    Failed(Failure),
}

impl StartError {
    fn invalid(field: &str, reason: &str) -> Self {
        Self::Invalid {
            field: field.to_owned(),
            reason: reason.to_owned(),
        }
    }

    /// The reason word.
    pub fn reason(&self) -> &'static str {
        match self {
            Self::CloudTypeRefused { .. } => "cloud-type-refused",
            Self::Invalid { .. } => "invalid-request",
            Self::Failed(failure) => failure.reason(),
        }
    }
}

impl std::fmt::Display for StartError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::CloudTypeRefused { named } => write!(
                f,
                "cloud type {named} refused: weft deploys pods on Runpod's secure cloud only"
            ),
            Self::Invalid { field, reason } => write!(f, "{field}: {reason}"),
            Self::Failed(failure) => f.write_str(failure.reason()),
        }
    }
}

impl std::error::Error for StartError {}

/// The fields a start request may have ([`PodSpec::read`]).
const POD_FIELDS: [&str; 10] = [
    "name",
    "gpu_type_id",
    "gpu_count",
    "model",
    "volume_gb",
    "container_disk_gb",
    "max_model_len",
    "max_num_seqs",
    "gpu_memory_utilization",
    "cloud_type",
];

/// One pod to start: a model served by the entry's image on a chosen GPU type. It has no cloud
/// type: every pod is deployed on [`CLOUD_TYPE`].
#[derive(Debug, Clone, PartialEq)]
pub struct PodSpec {
    /// The pod's name in the account.
    pub name: String,
    /// Runpod's id of the GPU type (the `id` of `gpuTypes`, a machine type's id).
    pub gpu_type_id: String,
    /// How many GPUs of the type, at least 1.
    pub gpu_count: u64,
    /// The model the image serves: a Hugging Face repository or a path in the pod.
    pub model: String,
    /// The persistent volume, in GB, mounted at [`VOLUME_MOUNT`].
    pub volume_gb: u64,
    /// The container disk, in GB, at least 1.
    pub container_disk_gb: u64,
    /// vLLM's `--max-model-len`, the longest context it serves, when given; at least 1.
    pub max_model_len: Option<u64>,
    /// vLLM's `--max-num-seqs`, the most sequences it runs at once, when given; at least 1.
    pub max_num_seqs: Option<u64>,
    /// vLLM's `--gpu-memory-utilization`, the share of GPU memory it takes, when given; above 0
    /// and at most 1.
    pub gpu_memory_utilization: Option<f64>,
    /// More arguments of `vllm serve`, after the others: those of a preset
    /// ([`presets::Preset::pod_spec`]); none for a start request.
    pub extra_args: Vec<String>,
}

impl PodSpec {
    /// The pod a start request (a JSON object) names: `gpu_type_id` and `model` (required),
    /// `name` (default `weft-model`), `gpu_count` (default 1), `volume_gb` (default
    /// [`DEFAULT_VOLUME_GB`]; 0 asks for no volume), `container_disk_gb` (default
    /// [`DEFAULT_CONTAINER_DISK_GB`]), `max_model_len`, `max_num_seqs` and
    /// `gpu_memory_utilization` (default: vLLM's own). `cloud_type` may be given only as
    /// `"SECURE"`, and then means what its absence means.
    ///
    /// # Errors
    ///
    /// [`StartError::CloudTypeRefused`] for a `cloud_type` other than the string `SECURE`, checked
    /// first; [`StartError::Invalid`] for a request that is not an object, a field not in the
    /// list, or a value [`PodSpec::check`] refuses.
    pub fn read(request: &Value) -> Result<Self, StartError> {
        let object = request
            .as_object()
            .ok_or_else(|| StartError::invalid("request", "a JSON object"))?;
        if let Some(named) = object.get("cloud_type") {
            if named.as_str() != Some(CLOUD_TYPE) {
                return Err(StartError::CloudTypeRefused {
                    named: named.to_string(),
                });
            }
        }
        if let Some(key) = object
            .keys()
            .find(|key| !POD_FIELDS.contains(&key.as_str()))
        {
            return Err(StartError::invalid(
                key,
                "not a field of a pod start (name, gpu_type_id, gpu_count, model, volume_gb, \
                 container_disk_gb, max_model_len, max_num_seqs, gpu_memory_utilization, \
                 cloud_type)",
            ));
        }
        let text = |field: &str, default: Option<&str>| match object.get(field) {
            None => default
                .map(str::to_owned)
                .ok_or_else(|| StartError::invalid(field, "required, a string")),
            Some(value) => value
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| StartError::invalid(field, "a string")),
        };
        let number = |field: &str, default: u64| match object.get(field) {
            None => Ok(default),
            Some(value) => value
                .as_u64()
                .ok_or_else(|| StartError::invalid(field, "a whole number")),
        };
        let spec =
            Self {
                name: text("name", Some("weft-model"))?,
                gpu_type_id: text("gpu_type_id", None)?,
                gpu_count: number("gpu_count", 1)?,
                model: text("model", None)?,
                volume_gb: number("volume_gb", DEFAULT_VOLUME_GB)?,
                container_disk_gb: number("container_disk_gb", DEFAULT_CONTAINER_DISK_GB)?,
                max_model_len: match object.get("max_model_len") {
                    None | Some(Value::Null) => None,
                    Some(value) => {
                        Some(value.as_u64().ok_or_else(|| {
                            StartError::invalid("max_model_len", "a whole number")
                        })?)
                    }
                },
                max_num_seqs: match object.get("max_num_seqs") {
                    None | Some(Value::Null) => None,
                    Some(value) => Some(
                        value
                            .as_u64()
                            .ok_or_else(|| StartError::invalid("max_num_seqs", "a whole number"))?,
                    ),
                },
                gpu_memory_utilization: match object.get("gpu_memory_utilization") {
                    None | Some(Value::Null) => None,
                    Some(value) => Some(value.as_f64().ok_or_else(|| {
                        StartError::invalid("gpu_memory_utilization", "a number")
                    })?),
                },
                extra_args: Vec::new(),
            };
        spec.check()?;
        Ok(spec)
    }

    /// Checks the values the create sends.
    ///
    /// # Errors
    ///
    /// [`StartError::Invalid`] for an empty name, GPU type id or model, a name or GPU type id
    /// with a quote, a backslash or a control character, a model with a space, a quote or a
    /// control character (it is an argument of the start command), a GPU count, container disk,
    /// `max_model_len` or `max_num_seqs` of 0, a `gpu_memory_utilization` that is not above 0 and
    /// at most 1.
    pub fn check(&self) -> Result<(), StartError> {
        let label = |c: char| !(c.is_control() || matches!(c, '"' | '\\'));
        if self.name.is_empty() || !self.name.chars().all(label) {
            return Err(StartError::invalid(
                "name",
                "a non-empty name without quotes or control characters",
            ));
        }
        if self.gpu_type_id.is_empty() || !self.gpu_type_id.chars().all(label) {
            return Err(StartError::invalid(
                "gpu_type_id",
                "a non-empty GPU type id without quotes or control characters",
            ));
        }
        if self.model.is_empty() || !self.model.chars().all(plain) {
            return Err(StartError::invalid(
                "model",
                "a non-empty model name without spaces, quotes or control characters",
            ));
        }
        if self.gpu_count == 0 {
            return Err(StartError::invalid("gpu_count", "at least 1"));
        }
        if self.container_disk_gb == 0 {
            return Err(StartError::invalid("container_disk_gb", "at least 1"));
        }
        if self.max_model_len == Some(0) {
            return Err(StartError::invalid("max_model_len", "at least 1"));
        }
        if self.max_num_seqs == Some(0) {
            return Err(StartError::invalid("max_num_seqs", "at least 1"));
        }
        if self
            .gpu_memory_utilization
            .is_some_and(|share| !(share > 0.0 && share <= 1.0))
        {
            return Err(StartError::invalid(
                "gpu_memory_utilization",
                "a share above 0 and at most 1",
            ));
        }
        if self
            .extra_args
            .iter()
            .any(|arg| arg.is_empty() || !arg.chars().all(argv_word))
        {
            return Err(StartError::invalid(
                "extra_args",
                "non-empty arguments without spaces or control characters",
            ));
        }
        Ok(())
    }

    /// The name the pod's vLLM server serves the model under (`--served-model-name`): the model
    /// itself. The gateway calls a pod of `settings.pods` with the `<name>` of its
    /// `<name>@<version>` ([`PodRoute::name`]), so the pod started for `model` is named
    /// `model: <model>@<version>` there.
    pub fn served_model_name(&self) -> &str {
        &self.model
    }

    /// The container's whole command, the create's `entrypoint` (`story:runpod-pod-entrypoint`):
    /// `vllm serve <model> --host 0.0.0.0 --port 8000 --served-model-name <served>`, then
    /// `--max-model-len`, `--max-num-seqs` and `--gpu-memory-utilization` when given, then
    /// `--generation-config vllm` (vLLM's own sampling defaults, not the model's
    /// `generation_config.json`), then [`PodSpec::extra_args`], a preset's further arguments
    /// (`story:runpod-model-presets`). The form is that of a start of the same image and model
    /// that served. The API key is not among them: it is the environment variable [`API_KEY_ENV`],
    /// which vLLM's server reads, so the command shows no key.
    pub fn argv(&self) -> Vec<String> {
        let port = MODEL_PORT.to_string();
        let mut argv: Vec<String> = [
            "vllm",
            "serve",
            &self.model,
            "--host",
            "0.0.0.0",
            "--port",
            &port,
            "--served-model-name",
            self.served_model_name(),
        ]
        .into_iter()
        .map(str::to_owned)
        .collect();
        let mut option = |name: &str, value: String| {
            argv.push(name.to_owned());
            argv.push(value);
        };
        if let Some(length) = self.max_model_len {
            option("--max-model-len", length.to_string());
        }
        if let Some(seqs) = self.max_num_seqs {
            option("--max-num-seqs", seqs.to_string());
        }
        if let Some(share) = self.gpu_memory_utilization {
            option("--gpu-memory-utilization", share.to_string());
        }
        option("--generation-config", "vllm".to_owned());
        argv.extend(self.extra_args.iter().cloned());
        argv
    }
}

/// Checks the API key of a pod's vLLM server.
///
/// # Errors
///
/// [`StartError::Invalid`] for an empty key or one with a space, a quote, a backslash or a control
/// character; the message names no value.
fn check_api_key(key: &Secret) -> Result<(), StartError> {
    let key = key.expose();
    if key.is_empty() || !key.chars().all(plain) {
        return Err(StartError::invalid(
            "vllm_api_key",
            "a non-empty key without spaces, quotes or control characters",
        ));
    }
    Ok(())
}

/// A pod as Runpod answered a start or a stop.
#[derive(Debug, Clone, PartialEq)]
pub struct Pod {
    /// Runpod's id of the pod.
    pub id: String,
    /// The state Runpod moves it to (`RUNNING`, `EXITED`), when it says.
    pub desired_status: Option<String>,
    /// The hourly cost in US dollars, when Runpod answers `costPerHr`.
    pub cost_per_hr: Option<f64>,
    /// The GPU, when Runpod names it: the display name of a GraphQL answer's
    /// `machine { gpuDisplayName }`, the GPU type id of the create's `gpu { id }`.
    pub gpu: Option<String>,
}

/// A pod of the account as [`PODS`] answers it.
#[derive(Debug, Clone, PartialEq)]
pub struct PodListing {
    /// Runpod's id of the pod.
    pub id: String,
    /// Its name in the account.
    pub name: String,
    /// The state Runpod moves it to (`RUNNING`, `EXITED`), when it says.
    pub desired_status: Option<String>,
    /// How many GPUs it has, when Runpod says.
    pub gpu_count: Option<u64>,
    /// The hourly cost in US dollars, when Runpod says.
    pub cost_per_hr: Option<f64>,
    /// The GPU's display name, when Runpod says.
    pub gpu: Option<String>,
    /// Whether its machine is in Runpod's secure cloud, when Runpod says.
    pub secure_cloud: Option<bool>,
}

/// A GraphQL string literal of `text`: JSON's string escapes are GraphQL's.
fn literal(text: &str) -> String {
    Value::String(text.to_owned()).to_string()
}

/// The check of a GraphQL deploy mutation's text: `mutation` names `cloudType` exactly once, as
/// the enum value [`CLOUD_TYPE`] and nothing longer. The adapter sends no deploy mutation; a pod
/// create is checked by [`secure_create`].
///
/// # Errors
///
/// [`StartError::CloudTypeRefused`] for a mutation without `cloudType`, with it more than once, or
/// with any other value (`COMMUNITY`, `ALL`, a string).
pub fn secure_only(mutation: &str) -> Result<(), StartError> {
    let mut found = mutation.match_indices("cloudType");
    let refused = |named: &str| StartError::CloudTypeRefused {
        named: named.to_owned(),
    };
    let Some((at, _)) = found.next() else {
        return Err(refused("none"));
    };
    if found.next().is_some() {
        return Err(refused("more than one"));
    }
    let after = mutation[at + "cloudType".len()..].trim_start();
    let value = after
        .strip_prefix(':')
        .map(str::trim_start)
        .unwrap_or(after);
    let word: String = value
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '"')
        .collect();
    if after.starts_with(':') && word == CLOUD_TYPE {
        Ok(())
    } else {
        Err(refused(&word))
    }
}

/// The last check before a pod create is sent: `body` is an object whose `cloud` is the string
/// [`CLOUD_TYPE`], and that does not name `cloudType` besides.
///
/// # Errors
///
/// [`StartError::CloudTypeRefused`] for a body without `cloud`, with any other value (`COMMUNITY`,
/// `ALL`, a list), or with a `cloudType`.
pub fn secure_create(body: &Value) -> Result<(), StartError> {
    let refused = |named: &str| StartError::CloudTypeRefused {
        named: named.to_owned(),
    };
    if body.get("cloudType").is_some() {
        return Err(refused("cloudType besides cloud"));
    }
    match body.get("cloud") {
        Some(Value::String(cloud)) if cloud == CLOUD_TYPE => Ok(()),
        Some(other) => Err(refused(&other.to_string())),
        None => Err(refused("none")),
    }
}

/// A pod id as a mutation names it.
fn pod_id(id: &str) -> Result<String, StartError> {
    if id.is_empty()
        || !id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(StartError::invalid(
            "pod_id",
            "a non-empty pod id of letters, digits, - and _",
        ));
    }
    Ok(literal(id))
}

/// The Runpod adapter over an HTTP client.
pub struct Runpod {
    settings: Settings,
    http: Arc<dyn HttpClient>,
}

impl Runpod {
    /// The adapter with `settings`, calling through `http`.
    pub fn new(settings: Settings, http: Arc<dyn HttpClient>) -> Self {
        Self { settings, http }
    }

    /// The JSON answer of a `POST` of `body` to `url` with the key as the bearer: `401` or `403` is
    /// [`Failure::CredentialRefused`], any other status outside `2xx`, or a body that is not JSON,
    /// [`Failure::UnexpectedAnswer`].
    fn post(&self, url: String, body: &Value, secret: &Secret) -> Result<(u16, Value), Failure> {
        let request = HttpRequest {
            method: "POST",
            url,
            headers: vec![
                ("Content-Type".to_owned(), "application/json".to_owned()),
                (
                    "Authorization".to_owned(),
                    format!("Bearer {}", secret.expose()),
                ),
            ],
            body: body.to_string().into_bytes(),
        };
        let answer = self.http.send(&request).map_err(|error| match error {
            TransportError::Unsupported { .. } => Failure::TransportUnsupported,
            TransportError::Unreachable { .. } => Failure::Unreachable,
            TransportError::Malformed { .. } => Failure::UnexpectedAnswer,
        })?;
        if matches!(answer.status, 401 | 403) {
            return Err(Failure::CredentialRefused);
        }
        if !(200..300).contains(&answer.status) {
            return Err(Failure::UnexpectedAnswer);
        }
        let body = serde_json::from_slice(&answer.body).map_err(|_| Failure::UnexpectedAnswer)?;
        Ok((answer.status, body))
    }

    /// The `data` of the answer to `query`.
    fn query(&self, query: &str, secret: &Secret) -> Result<Value, Failure> {
        let (_, body) = self.post(
            self.settings.base_url.clone(),
            &json!({ "query": query }),
            secret,
        )?;
        if let Some(errors) = body["errors"]
            .as_array()
            .filter(|errors| !errors.is_empty())
        {
            let refused = errors.iter().any(|error| {
                error["message"]
                    .as_str()
                    .is_some_and(|message| message.to_ascii_lowercase().contains("unauthorized"))
            });
            return Err(if refused {
                Failure::CredentialRefused
            } else {
                Failure::UnexpectedAnswer
            });
        }
        match body.get("data") {
            Some(data) if data.is_object() => Ok(data.clone()),
            _ => Err(Failure::UnexpectedAnswer),
        }
    }

    fn machines(&self, secret: &Secret) -> Result<Vec<MachineType>, Failure> {
        let data = self.query(GPU_TYPES, secret)?;
        let types = data["gpuTypes"]
            .as_array()
            .ok_or(Failure::UnexpectedAnswer)?;
        types
            .iter()
            .map(|gpu| {
                let id = gpu["id"].as_str().ok_or(Failure::UnexpectedAnswer)?;
                Ok(MachineType {
                    id: id.to_owned(),
                    name: gpu["displayName"].as_str().unwrap_or(id).to_owned(),
                    device_kind: id.to_owned(),
                    count: unknown_or_count(&gpu["maxGpuCount"])?,
                    memory_gb: unknown_or_count(&gpu["memoryInGb"])?,
                })
            })
            .collect()
    }

    fn offerings(&self, secret: &Secret) -> Result<Vec<Offering>, Failure> {
        let data = self.query(ENDPOINTS, secret)?;
        let endpoints = data["myself"]["endpoints"]
            .as_array()
            .ok_or(Failure::UnexpectedAnswer)?;
        let mut offerings = endpoints
            .iter()
            .map(|endpoint| {
                let id = endpoint["id"].as_str().ok_or(Failure::UnexpectedAnswer)?;
                Ok(Offering {
                    contract: MODEL_ENDPOINT,
                    id: id.to_owned(),
                    name: endpoint["name"].as_str().unwrap_or(id).to_owned(),
                    price: None,
                })
            })
            .collect::<Result<Vec<_>, Failure>>()?;
        offerings.extend(self.preset_offerings(secret)?);
        Ok(offerings)
    }

    /// Where a pod create goes: [`CREATE_PATH`] on the scheme, host and port of `base_url`
    /// (`https://api.runpod.io/v2/pods` for the default; a stub on loopback in tests).
    pub fn create_url(&self) -> String {
        let url = &self.settings.base_url;
        let host = url.find("://").map_or(0, |at| at + 3);
        let end = url[host..].find('/').map_or(url.len(), |at| host + at);
        format!("{}{CREATE_PATH}", &url[..end])
    }

    /// The body of the pod create of Runpod's REST API v2 that starts `spec` with the entry's
    /// image (`story:runpod-pod-entrypoint`): `cloud` [`CLOUD_TYPE`], the GPU type and count,
    /// [`PodSpec::argv`] as the container's `entrypoint` and an empty `cmd`, so the image's own
    /// `ENTRYPOINT` and `CMD` take no part (Runpod, "Create a pod": `entrypoint` is the
    /// "Container ENTRYPOINT in exec form, overriding the image's own", and `cmd` `[]` clears the
    /// CMD); the environment [`MODEL_ENV`], [`CUDA_ALLOC_ENV`] and [`MODEL_CACHE_ENV`] (the
    /// Hugging Face cache [`MODEL_CACHE`] on the volume, `story:runpod-model-on-volume`); port
    /// [`MODEL_PORT`] over HTTP; the container disk; the volume at [`VOLUME_MOUNT`] unless
    /// `volume_gb` is 0. No API key.
    pub fn create_body(&self, spec: &PodSpec) -> Value {
        self.create_request(spec, None)
    }

    /// The body of [`Runpod::create_body`], with `api_key` as the pod's [`API_KEY_ENV`] when
    /// given. The body holds the key: it is sent and never kept or shown.
    fn create_request(&self, spec: &PodSpec, api_key: Option<&Secret>) -> Value {
        let mut env = Map::new();
        env.insert(MODEL_ENV.to_owned(), json!(spec.model));
        env.insert(CUDA_ALLOC_ENV.to_owned(), json!(CUDA_ALLOC));
        env.insert(MODEL_CACHE_ENV.to_owned(), json!(MODEL_CACHE));
        if let Some(key) = api_key {
            env.insert(API_KEY_ENV.to_owned(), json!(key.expose()));
        }
        let mut body = json!({
            "name": spec.name,
            "image": self.settings.image,
            "cloud": CLOUD_TYPE,
            "gpu": {"id": spec.gpu_type_id, "count": spec.gpu_count},
            "entrypoint": spec.argv(),
            "cmd": [],
            "env": env,
            "ports": [format!("{MODEL_PORT}/http")],
            "disk": spec.container_disk_gb,
        });
        if spec.volume_gb > 0 {
            body["mounts"] = json!({"persistent": {"size": spec.volume_gb, "path": VOLUME_MOUNT}});
        }
        body
    }

    /// Starts `spec` on Runpod's secure cloud: one pod create ([`Runpod::create_url`]), sent only
    /// after [`PodSpec::check`] and [`secure_create`] passed. This costs money once Runpod places
    /// the pod.
    ///
    /// # Errors
    ///
    /// [`StartError::Invalid`] or [`StartError::CloudTypeRefused`] before any call;
    /// [`StartError::Failed`] for a call that failed (Runpod answers `400` when no machine of the
    /// type is free), an answer other than `201` (`202` is a queued pod, which weft never asks
    /// for), or one without the pod's id.
    pub fn start_pod(&self, spec: &PodSpec, secret: &Secret) -> Result<Pod, StartError> {
        self.start_pod_with_key(spec, None, secret)
    }

    /// [`Runpod::start_pod`], with `api_key` as the pod's [`API_KEY_ENV`] when given, so its vLLM
    /// server answers only a request that carries the key. The same guards hold: the key is
    /// checked ([`check_api_key`]) and the body passes [`secure_create`] before it is sent.
    ///
    /// # Errors
    ///
    /// Those of [`Runpod::start_pod`]; [`StartError::Invalid`] for a key [`check_api_key`]
    /// refuses, before any call.
    pub fn start_pod_with_key(
        &self,
        spec: &PodSpec,
        api_key: Option<&Secret>,
        secret: &Secret,
    ) -> Result<Pod, StartError> {
        spec.check()?;
        if let Some(key) = api_key {
            check_api_key(key)?;
        }
        let body = self.create_request(spec, api_key);
        secure_create(&body)?;
        let (status, answer) = self
            .post(self.create_url(), &body, secret)
            .map_err(StartError::Failed)?;
        if status != 201 {
            return Err(StartError::Failed(Failure::UnexpectedAnswer));
        }
        let id = answer["id"]
            .as_str()
            .ok_or(StartError::Failed(Failure::UnexpectedAnswer))?;
        Ok(Pod {
            id: id.to_owned(),
            desired_status: answer["status"].as_str().map(str::to_owned),
            cost_per_hr: answer["cost"].as_f64(),
            gpu: answer["gpu"]["id"].as_str().map(str::to_owned),
        })
    }

    /// The pods of the account ([`PODS`]), read-only.
    ///
    /// # Errors
    ///
    /// [`StartError::Failed`] for a call that failed, or an answer without the list or with a pod
    /// without an id.
    pub fn list_pods(&self, secret: &Secret) -> Result<Vec<PodListing>, StartError> {
        let data = self.query(PODS, secret).map_err(StartError::Failed)?;
        let unexpected = || StartError::Failed(Failure::UnexpectedAnswer);
        data["myself"]["pods"]
            .as_array()
            .ok_or_else(unexpected)?
            .iter()
            .map(|pod| {
                let id = pod["id"].as_str().ok_or_else(unexpected)?;
                Ok(PodListing {
                    id: id.to_owned(),
                    name: pod["name"].as_str().unwrap_or_default().to_owned(),
                    desired_status: pod["desiredStatus"].as_str().map(str::to_owned),
                    gpu_count: pod["gpuCount"].as_u64(),
                    cost_per_hr: pod["costPerHr"].as_f64(),
                    gpu: pod["machine"]["gpuDisplayName"].as_str().map(str::to_owned),
                    secure_cloud: pod["machine"]["secureCloud"].as_bool(),
                })
            })
            .collect()
    }

    /// Stops the pod `id` (`podStop`): its GPU is released, its volume kept.
    ///
    /// # Errors
    ///
    /// [`StartError::Invalid`] for an id that is not a pod id, before any call;
    /// [`StartError::Failed`] for a call that failed or an answer without the pod's id.
    pub fn stop_pod(&self, id: &str, secret: &Secret) -> Result<Pod, StartError> {
        let mutation = format!(
            "mutation {{ podStop(input: {{podId: {}}}) {{ id desiredStatus }} }}",
            pod_id(id)?
        );
        let data = self.query(&mutation, secret).map_err(StartError::Failed)?;
        pod(&data["podStop"])
    }

    /// The read-only query of the pod `id`'s state: `pod(input: {podId})` answering
    /// `id desiredStatus`.
    ///
    /// Unverified: the query's name, its input and the field follow Runpod's GraphQL documentation
    /// only; no live pod was read to check them. This is the one place that writes it.
    ///
    /// # Errors
    ///
    /// [`StartError::Invalid`] for an id that is not a pod id.
    pub fn status_query(id: &str) -> Result<String, StartError> {
        Ok(format!(
            "query {{ pod(input: {{podId: {}}}) {{ id desiredStatus }} }}",
            pod_id(id)?
        ))
    }

    /// The pod `id` as Runpod reads it ([`Runpod::status_query`]): its `desiredStatus`, such as
    /// `RUNNING` or `EXITED`. Changes nothing.
    ///
    /// # Errors
    ///
    /// [`StartError::Invalid`] before any call; [`StartError::Failed`] for a call that failed or
    /// an answer without the pod's id.
    pub fn pod_status(&self, id: &str, secret: &Secret) -> Result<Pod, StartError> {
        let query = Self::status_query(id)?;
        let data = self.query(&query, secret).map_err(StartError::Failed)?;
        pod(&data["pod"])
    }

    /// The `podResume` mutation that starts the stopped pod `id` again on `gpu_count` GPUs.
    ///
    /// Unverified: Runpod's GraphQL documentation shows `podResume(input: {podId, gpuCount})`
    /// answering `id desiredStatus`; no live pod was resumed to check the input or the answer.
    /// This is the one place that writes it.
    ///
    /// # Errors
    ///
    /// [`StartError::Invalid`] for an id that is not a pod id or a GPU count of 0.
    pub fn resume_mutation(id: &str, gpu_count: u64) -> Result<String, StartError> {
        if gpu_count == 0 {
            return Err(StartError::invalid("gpu_count", "at least 1"));
        }
        Ok(format!(
            "mutation {{ podResume(input: {{podId: {}, gpuCount: {gpu_count}}}) {{ id desiredStatus }} }}",
            pod_id(id)?
        ))
    }

    /// Resumes the stopped pod `id` on `gpu_count` GPUs (`podResume`, [`Runpod::resume_mutation`]):
    /// the pod and its volume exist already; nothing is created. A running pod costs money again.
    ///
    /// # Errors
    ///
    /// [`StartError::Invalid`] before any call, from [`Runpod::resume_mutation`];
    /// [`StartError::Failed`] for a call that failed or an answer without the pod's id (Runpod
    /// answers an error when the pod's machine has no free GPU).
    pub fn resume_pod(&self, id: &str, gpu_count: u64, secret: &Secret) -> Result<Pod, StartError> {
        let mutation = Self::resume_mutation(id, gpu_count)?;
        let data = self.query(&mutation, secret).map_err(StartError::Failed)?;
        pod(&data["podResume"])
    }

    /// Removes the pod `id` and its volume (`podTerminate`, which answers no fields).
    ///
    /// # Errors
    ///
    /// [`StartError::Invalid`] for an id that is not a pod id, before any call;
    /// [`StartError::Failed`] for a call that failed.
    pub fn terminate_pod(&self, id: &str, secret: &Secret) -> Result<(), StartError> {
        let mutation = format!(
            "mutation {{ podTerminate(input: {{podId: {}}}) }}",
            pod_id(id)?
        );
        self.query(&mutation, secret).map_err(StartError::Failed)?;
        Ok(())
    }
}

/// A GPU type's `maxGpuCount` or `memoryInGb`: a whole number, or unknown when Runpod answers
/// `null` or leaves it out (46 of its 47 types had `maxGpuCount: null` on 2026-11-29).
///
/// # Errors
///
/// [`Failure::UnexpectedAnswer`] for any other value, such as a string or a negative number.
fn unknown_or_count(value: &Value) -> Result<Option<u64>, Failure> {
    match value {
        Value::Null => Ok(None),
        value => value.as_u64().map(Some).ok_or(Failure::UnexpectedAnswer),
    }
}

/// The pod of an answer's `podStop`, `podResume` or `pod`.
fn pod(answer: &Value) -> Result<Pod, StartError> {
    let id = answer["id"]
        .as_str()
        .ok_or(StartError::Failed(Failure::UnexpectedAnswer))?;
    Ok(Pod {
        id: id.to_owned(),
        desired_status: answer["desiredStatus"].as_str().map(str::to_owned),
        cost_per_hr: answer["costPerHr"].as_f64(),
        gpu: answer["machine"]["gpuDisplayName"]
            .as_str()
            .map(str::to_owned),
    })
}

impl Adapter for Runpod {
    fn verify(
        &self,
        contributes: &[Contribution],
        secret: Option<&Secret>,
    ) -> Result<Listing, Failure> {
        // The registry builds a Runpod adapter only for a config that names its secret.
        let Some(secret) = secret else {
            return Err(Failure::CredentialRefused);
        };
        let account = self.query(CHECK, secret)?;
        if account["myself"]["id"].as_str().is_none() {
            return Err(Failure::UnexpectedAnswer);
        }
        let mut listing = Listing::default();
        if contributes.contains(&Contribution::Machines) {
            listing.machines = self.machines(secret)?;
        }
        if contributes.contains(&Contribution::Offerings) {
            listing.offerings = self.offerings(secret)?;
        }
        Ok(listing)
    }
}
