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
//! one model with vLLM (`story:runpod-secure-pods`): [`Runpod::start_pod`] sends
//! `podFindAndDeployOnDemand`, [`Runpod::stop_pod`] `podStop`, [`Runpod::terminate_pod`]
//! `podTerminate`. Every pod runs on Runpod's secure cloud: a [`PodSpec`] has no cloud type, the
//! deploy always writes [`CLOUD_TYPE`], a request or a setting that names another cloud type is
//! refused ([`StartError::CloudTypeRefused`]), and [`secure_only`] checks the mutation text once
//! more before it is sent. Nothing here is called by the gateway or the control host yet.
//!
//! The settings are `base_url` (default [`DEFAULT_BASE_URL`]; tests point it at a stub on
//! loopback) and `image` (default [`DEFAULT_IMAGE`]), the image a pod serves its model with. The
//! adapter is called only once the provider's secret resolved.
//!
//! The pod mutations follow Runpod's public GraphQL documentation (the pages "Manage Pods" and
//! "Configurations" of its GraphQL SDK, read 2026-11-29). Verified there: the mutation names, the
//! input fields `cloudType`, `gpuTypeId`, `gpuCount`, `name`, `imageName`, `dockerArgs`, `env`
//! (a list of `{key, value}`), `ports` (`"<port>/http"`), `volumeInGb`, `containerDiskInGb` and
//! `volumeMountPath`, `podStop` and `podTerminate` taking `input: {podId}`, `podStop` answering
//! `id desiredStatus`, and `podTerminate` answering no fields. Unverified: the enum value `SECURE`
//! of `cloudType` in GraphQL (the GraphQL examples show only `ALL`; Runpod's REST APIs and its
//! migration guide name `SECURE` and `COMMUNITY`, and its schema reference did not load), and that
//! `dockerArgs` reaches the image's entrypoint as its arguments (documented as "overrides the
//! container's default start command"; vLLM's image runs `vllm serve` with them). No live pod was
//! started to check either.

use std::sync::Arc;

use serde_json::{json, Map, Value};

use super::{
    Adapter, ConfigError, Contribution, Failure, HttpClient, HttpRequest, Listing, MachineType,
    Offering, Secret, TransportError, MODEL_ENDPOINT,
};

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

/// Where the pod's volume is mounted.
pub const VOLUME_MOUNT: &str = "/workspace";

/// The settings of a Runpod entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    /// Where the queries go.
    pub base_url: String,
    /// The image a pod serves its model with.
    pub image: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            base_url: DEFAULT_BASE_URL.to_owned(),
            image: DEFAULT_IMAGE.to_owned(),
        }
    }
}

impl Settings {
    /// The settings of entry `entry` from `settings`.
    ///
    /// # Errors
    ///
    /// A key other than `base_url`, `image` and `cloud_type`, a `base_url` that is not an
    /// `http://` or `https://` URL, an `image` that is empty or holds a space, a quote or a
    /// control character, or a `cloud_type` other than `SECURE`.
    pub fn read(entry: usize, settings: &Map<String, Value>) -> Result<Self, ConfigError> {
        let mut read = Self::default();
        for (key, value) in settings {
            match key.as_str() {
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
                        .filter(|url| url.starts_with("http://") || url.starts_with("https://"))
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
                        "not a setting of runpod (base_url, image, cloud_type)",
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
const POD_FIELDS: [&str; 7] = [
    "name",
    "gpu_type_id",
    "gpu_count",
    "model",
    "volume_gb",
    "container_disk_gb",
    "cloud_type",
];

/// One pod to start: a model served by the entry's image on a chosen GPU type. It has no cloud
/// type: every pod is deployed on [`CLOUD_TYPE`].
#[derive(Debug, Clone, PartialEq, Eq)]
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
}

impl PodSpec {
    /// The pod a start request (a JSON object) names: `gpu_type_id` and `model` (required),
    /// `name` (default `weft-model`), `gpu_count` (default 1), `volume_gb` (default 50),
    /// `container_disk_gb` (default 20). `cloud_type` may be given only as `"SECURE"`, and then
    /// means what its absence means.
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
                 container_disk_gb, cloud_type)",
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
        let spec = Self {
            name: text("name", Some("weft-model"))?,
            gpu_type_id: text("gpu_type_id", None)?,
            gpu_count: number("gpu_count", 1)?,
            model: text("model", None)?,
            volume_gb: number("volume_gb", 50)?,
            container_disk_gb: number("container_disk_gb", 20)?,
        };
        spec.check()?;
        Ok(spec)
    }

    /// Checks the values the deploy sends.
    ///
    /// # Errors
    ///
    /// [`StartError::Invalid`] for an empty name, GPU type id or model, a name or GPU type id
    /// with a quote, a backslash or a control character, a model with a space, a quote or a
    /// control character (it is an argument of the start command), a GPU count or container disk
    /// of 0.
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
        Ok(())
    }
}

/// A pod as Runpod answered a start or a stop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pod {
    /// Runpod's id of the pod.
    pub id: String,
    /// The state Runpod moves it to (`RUNNING`, `EXITED`), when it says.
    pub desired_status: Option<String>,
}

/// A GraphQL string literal of `text`: JSON's string escapes are GraphQL's.
fn literal(text: &str) -> String {
    Value::String(text.to_owned()).to_string()
}

/// The last check before a deploy is sent: `mutation` names `cloudType` exactly once, as the enum
/// value [`CLOUD_TYPE`] and nothing longer.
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

    /// The `data` of the answer to `query`.
    fn query(&self, query: &str, secret: &Secret) -> Result<Value, Failure> {
        let request = HttpRequest {
            method: "POST",
            url: self.settings.base_url.clone(),
            headers: vec![
                ("Content-Type".to_owned(), "application/json".to_owned()),
                (
                    "Authorization".to_owned(),
                    format!("Bearer {}", secret.expose()),
                ),
            ],
            body: json!({ "query": query }).to_string().into_bytes(),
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
        let body: Value =
            serde_json::from_slice(&answer.body).map_err(|_| Failure::UnexpectedAnswer)?;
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
        endpoints
            .iter()
            .map(|endpoint| {
                let id = endpoint["id"].as_str().ok_or(Failure::UnexpectedAnswer)?;
                Ok(Offering {
                    contract: MODEL_ENDPOINT,
                    id: id.to_owned(),
                    name: endpoint["name"].as_str().unwrap_or(id).to_owned(),
                })
            })
            .collect()
    }

    /// The `podFindAndDeployOnDemand` mutation that starts `spec` with the entry's image: on
    /// [`CLOUD_TYPE`], the model as `MODEL_NAME` and as the first argument of `vllm serve`, port
    /// [`MODEL_PORT`] exposed over HTTP, the volume at [`VOLUME_MOUNT`].
    pub fn deploy_mutation(&self, spec: &PodSpec) -> String {
        let args = format!("{} --port {MODEL_PORT}", spec.model);
        format!(
            "mutation {{ podFindAndDeployOnDemand(input: {{cloudType: {CLOUD_TYPE}, gpuTypeId: {gpu}, \
             gpuCount: {count}, name: {name}, imageName: {image}, dockerArgs: {args}, \
             env: [{{key: {env}, value: {model}}}], ports: {ports}, volumeInGb: {volume}, \
             containerDiskInGb: {disk}, volumeMountPath: {mount}}}) \
             {{ id desiredStatus imageName machineId }} }}",
            gpu = literal(&spec.gpu_type_id),
            count = spec.gpu_count,
            name = literal(&spec.name),
            image = literal(&self.settings.image),
            args = literal(&args),
            env = literal(MODEL_ENV),
            model = literal(&spec.model),
            ports = literal(&format!("{MODEL_PORT}/http")),
            volume = spec.volume_gb,
            disk = spec.container_disk_gb,
            mount = literal(VOLUME_MOUNT),
        )
    }

    /// Starts `spec` on Runpod's secure cloud: one `podFindAndDeployOnDemand`, sent only after
    /// [`PodSpec::check`] and [`secure_only`] passed. This costs money once Runpod places the pod.
    ///
    /// # Errors
    ///
    /// [`StartError::Invalid`] or [`StartError::CloudTypeRefused`] before any call;
    /// [`StartError::Failed`] for a call that failed or an answer without the pod's id (Runpod
    /// answers an error when no machine of the type is free).
    pub fn start_pod(&self, spec: &PodSpec, secret: &Secret) -> Result<Pod, StartError> {
        spec.check()?;
        let mutation = self.deploy_mutation(spec);
        secure_only(&mutation)?;
        let data = self.query(&mutation, secret).map_err(StartError::Failed)?;
        pod(&data["podFindAndDeployOnDemand"])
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

/// The pod of an answer's `podFindAndDeployOnDemand` or `podStop`.
fn pod(answer: &Value) -> Result<Pod, StartError> {
    let id = answer["id"]
        .as_str()
        .ok_or(StartError::Failed(Failure::UnexpectedAnswer))?;
    Ok(Pod {
        id: id.to_owned(),
        desired_status: answer["desiredStatus"].as_str().map(str::to_owned),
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
