//! The preset catalogue of the Runpod adapter (`story:runpod-model-presets`): each preset is a
//! model the owner approved, with the GPU types it runs on in order of preference and the least
//! memory each needs, the image, the vLLM settings, the disks and the most it may cost per hour.
//! The catalogue is committed data, [`CATALOGUE`] (`presets.json` beside this file, format
//! [`FORMAT`]); nothing changes it at run time.
//!
//! An entry offers the presets its `settings.presets` names ([`read_ids`]: each must be in the
//! catalogue). For each, [`Runpod::preset_offerings`] reads the secure price and stock of its GPU
//! types ([`price_query`], one query per type) and lists an [`Offering`] of `model_endpoint` whose
//! [`OfferingPrice`] names the GPU type [`choose`] picks and its price. [`Runpod::start_preset`]
//! reads the prices again and starts one pod on that type, through
//! [`Runpod::start_pod_with_key`], so the deploy is on the secure cloud like every other; when no
//! GPU type is in stock at or under the ceiling it refuses with the prices it read and sends no
//! deploy.
//!
//! Prices are US dollars per hour, as Runpod states them. The price query answered on 2026-11-29
//! in this shape: `lowestPrice(input: {gpuCount, secureCloud: true})` with `uninterruptablePrice`
//! (the on-demand price) and `stockStatus` (`High`, `Low`, or `null` when none is free). A type's
//! price is that `uninterruptablePrice`, else its `securePrice`, times the preset's GPU count; that
//! the price is per GPU is inferred, not checked with a count above 1.
//!
//! A preset's pod serves its model under the model's own name ([`PodSpec::served_model_name`],
//! `story:runpod-pod-entrypoint`), so its `served_model` is `<model>@<version>`: the gateway calls
//! the pod with the `<name>` of it ([`PodRoute::name`]), which is the model. Its `vllm_args`
//! follow the fixed arguments of [`PodSpec::argv`]; they may hold quotes (a JSON value), since the
//! argv runs without a shell.

use std::sync::{Arc, OnceLock};

use serde_json::{json, Value};

use super::{
    argv_word, dns_label, literal, plain, Pod, PodRoute, PodSpec, Runpod, Settings, StartError,
};
use crate::providers::{
    parse_config, ConfigError, Failure, Offering, OfferingPrice, Secret, Usd, MODEL_ENDPOINT,
};

/// The committed catalogue.
pub const CATALOGUE: &str = include_str!("presets.json");

/// The format the catalogue names.
pub const FORMAT: &str = "weft-runpod-presets/1";

/// The fields of a preset in the catalogue.
const FIELDS: [&str; 16] = [
    "id",
    "approved",
    "model",
    "served_model",
    "gpu_types",
    "gpu_count",
    "min_gpu_memory_gb",
    "image",
    "max_model_len",
    "max_num_seqs",
    "gpu_memory_utilization",
    "vllm_args",
    "volume_gb",
    "container_disk_gb",
    "max_price_per_hr_usd",
    "notes",
];

/// The arguments of `vllm serve` weft sets itself, which `vllm_args` may not name.
const RESERVED_ARGS: [&str; 8] = [
    "--port",
    "--api-key",
    "--max-model-len",
    "--max-num-seqs",
    "--gpu-memory-utilization",
    "--served-model-name",
    "--host",
    "--generation-config",
];

/// One approved model and how it is started.
#[derive(Debug, Clone, PartialEq)]
pub struct Preset {
    /// The preset's id: lower-case letters, digits, `.` and `-`.
    pub id: String,
    /// The day the owner approved it, `YYYY-MM-DD`.
    pub approved: String,
    /// The Hugging Face model the pod serves.
    pub model: String,
    /// The model as the gateway routes it, `<model>@<version>`: its `<name>` is [`Preset::model`],
    /// the name the pod's vLLM server serves it under ([`PodSpec::served_model_name`]).
    pub served_model: String,
    /// The GPU types it runs on, in order of preference (ids of `gpuTypes`).
    pub gpu_types: Vec<String>,
    /// How many GPUs of the type.
    pub gpu_count: u64,
    /// The least memory of one GPU, in GB; a type Runpod states less for is not chosen.
    pub min_gpu_memory_gb: u64,
    /// The image the pod runs.
    pub image: String,
    /// vLLM's `--max-model-len`.
    pub max_model_len: u64,
    /// vLLM's `--max-num-seqs`, when the preset names it; else vLLM's own.
    pub max_num_seqs: Option<u64>,
    /// vLLM's `--gpu-memory-utilization`.
    pub gpu_memory_utilization: f64,
    /// More arguments of `vllm serve`, after the fixed ones of [`PodSpec::argv`].
    pub vllm_args: Vec<String>,
    /// The persistent volume, in GB.
    pub volume_gb: u64,
    /// The container disk, in GB.
    pub container_disk_gb: u64,
    /// The most the pod may cost per hour, in US dollars.
    pub max_price_per_hr: Usd,
}

/// The catalogue, read once from [`CATALOGUE`].
///
/// # Panics
///
/// When the committed catalogue does not read ([`parse`]); a test reads it.
pub fn catalogue() -> &'static [Preset] {
    static PRESETS: OnceLock<Vec<Preset>> = OnceLock::new();
    PRESETS.get_or_init(|| match parse(CATALOGUE) {
        Ok(presets) => presets,
        Err(error) => panic!("the committed Runpod preset catalogue does not read: {error}"),
    })
}

/// The preset `id` of the catalogue.
pub fn find(id: &str) -> Option<&'static Preset> {
    catalogue().iter().find(|preset| preset.id == id)
}

/// Whether `id` is a preset id: lower-case letters, digits, `.` and `-`, not at either end.
fn preset_id(id: &str) -> bool {
    !id.is_empty()
        && !id.starts_with(['-', '.'])
        && !id.ends_with(['-', '.'])
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '.')
}

/// The presets of a catalogue text.
///
/// # Errors
///
/// A text that is not JSON, a `format` other than [`FORMAT`], a preset that is not an object, a
/// field not in the list or missing (only `notes` and `max_num_seqs` may be left out), or a value
/// out of its range: an id that is not a preset id, a model, served model or image with a space, a
/// quote or a control character, an argument with a space or a control character, a served model
/// not `<model>@<version>` of the preset's own model, no GPU type, a GPU count, model length,
/// sequence count or container disk of 0, a memory share not above 0 and at most 1, an argument
/// weft sets itself ([`RESERVED_ARGS`]), a ceiling not above 0, or an id or served model an
/// earlier preset names. The message names the preset and the field.
pub fn parse(text: &str) -> Result<Vec<Preset>, String> {
    let value: Value = serde_json::from_str(text).map_err(|error| format!("not JSON: {error}"))?;
    if value["format"].as_str() != Some(FORMAT) {
        return Err(format!("format: not {FORMAT}"));
    }
    let list = value["presets"]
        .as_array()
        .ok_or_else(|| "presets: not a list".to_owned())?;
    let mut presets: Vec<Preset> = Vec::with_capacity(list.len());
    for (index, entry) in list.iter().enumerate() {
        let preset = read_preset(entry).map_err(|field| format!("presets[{index}].{field}"))?;
        if presets.iter().any(|earlier| earlier.id == preset.id) {
            return Err(format!("presets[{index}].id: an earlier preset has it"));
        }
        if presets
            .iter()
            .any(|earlier| earlier.served_model == preset.served_model)
        {
            return Err(format!(
                "presets[{index}].served_model: an earlier preset has it"
            ));
        }
        presets.push(preset);
    }
    Ok(presets)
}

/// One preset; the error is the field and why.
fn read_preset(entry: &Value) -> Result<Preset, String> {
    let object = entry
        .as_object()
        .ok_or_else(|| "(entry): not an object".to_owned())?;
    if let Some(key) = object.keys().find(|key| !FIELDS.contains(&key.as_str())) {
        return Err(format!("{key}: not a field of a preset"));
    }
    let text = |field: &str, ok: &dyn Fn(&str) -> bool| {
        object
            .get(field)
            .and_then(Value::as_str)
            .filter(|text| ok(text))
            .map(str::to_owned)
            .ok_or_else(|| format!("{field}: required, a string of its form"))
    };
    let whole = |field: &str, least: u64| {
        object
            .get(field)
            .and_then(Value::as_u64)
            .filter(|number| *number >= least)
            .ok_or_else(|| format!("{field}: required, a whole number of at least {least}"))
    };
    let words = |field: &str| -> Result<Vec<String>, String> {
        object
            .get(field)
            .and_then(Value::as_array)
            .ok_or_else(|| format!("{field}: required, a list of strings"))?
            .iter()
            .map(|word| {
                word.as_str()
                    .map(str::to_owned)
                    .ok_or_else(|| format!("{field}: a list of strings"))
            })
            .collect()
    };
    let label = |text: &str| {
        !text.is_empty()
            && !text
                .chars()
                .any(|c| c.is_control() || matches!(c, '"' | '\\'))
    };
    let word = |text: &str| !text.is_empty() && text.chars().all(plain);
    let served = |text: &str| {
        word(text)
            && text
                .rsplit_once('@')
                .is_some_and(|(name, version)| !name.is_empty() && !version.is_empty())
    };
    let gpu_types = words("gpu_types")?;
    if gpu_types.is_empty() || !gpu_types.iter().all(|gpu| label(gpu)) {
        return Err(
            "gpu_types: one or more GPU type ids without quotes or control characters".to_owned(),
        );
    }
    let vllm_args = words("vllm_args")?;
    if !vllm_args
        .iter()
        .all(|arg| !arg.is_empty() && arg.chars().all(argv_word))
    {
        return Err(
            "vllm_args: non-empty arguments without spaces or control characters".to_owned(),
        );
    }
    if let Some(arg) = vllm_args.iter().find(|arg| {
        RESERVED_ARGS
            .iter()
            .any(|reserved| arg.as_str() == *reserved || arg.starts_with(&format!("{reserved}=")))
    }) {
        return Err(format!("vllm_args: {arg} is set by weft"));
    }
    let share = object
        .get("gpu_memory_utilization")
        .and_then(Value::as_f64)
        .filter(|share| *share > 0.0 && *share <= 1.0)
        .ok_or_else(|| "gpu_memory_utilization: required, above 0 and at most 1".to_owned())?;
    let ceiling = object
        .get("max_price_per_hr_usd")
        .and_then(Value::as_f64)
        .filter(|price| *price > 0.0)
        .and_then(Usd::from_dollars)
        .ok_or_else(|| "max_price_per_hr_usd: required, US dollars above 0".to_owned())?;
    if object.get("notes").is_some_and(|notes| !notes.is_string()) {
        return Err("notes: a string".to_owned());
    }
    let approved = text("approved", &|day: &str| {
        day.len() == 10
            && day.chars().enumerate().all(|(at, c)| {
                if at == 4 || at == 7 {
                    c == '-'
                } else {
                    c.is_ascii_digit()
                }
            })
    })?;
    let model = text("model", &word)?;
    let served_model = text("served_model", &|text: &str| {
        served(text) && text.rsplit_once('@').is_some_and(|(name, _)| name == model)
    })?;
    let max_num_seqs = match object.get("max_num_seqs") {
        None => None,
        Some(_) => Some(whole("max_num_seqs", 1)?),
    };
    Ok(Preset {
        id: text("id", &preset_id)?,
        approved,
        model,
        served_model,
        gpu_types,
        gpu_count: whole("gpu_count", 1)?,
        min_gpu_memory_gb: whole("min_gpu_memory_gb", 1)?,
        image: text("image", &word)?,
        max_model_len: whole("max_model_len", 1)?,
        max_num_seqs,
        gpu_memory_utilization: share,
        vllm_args,
        volume_gb: whole("volume_gb", 0)?,
        container_disk_gb: whole("container_disk_gb", 1)?,
        max_price_per_hr: ceiling,
    })
}

/// `settings.presets` of entry `entry`: preset ids of the catalogue, each once.
///
/// # Errors
///
/// A value that is not a list of strings, an id the catalogue does not hold, or one named twice.
pub fn read_ids(entry: usize, value: &Value) -> Result<Vec<String>, ConfigError> {
    let list = value.as_array().ok_or_else(|| {
        ConfigError::field(
            entry,
            "settings.presets",
            "a list of preset ids of the catalogue",
        )
    })?;
    let mut ids: Vec<String> = Vec::with_capacity(list.len());
    for (index, id) in list.iter().enumerate() {
        let at = format!("settings.presets[{index}]");
        let id = id.as_str().filter(|id| find(id).is_some()).ok_or_else(|| {
            let known: Vec<&str> = catalogue().iter().map(|p| p.id.as_str()).collect();
            ConfigError::field(
                entry,
                at.clone(),
                format!("not a preset of the catalogue ({})", known.join(", ")),
            )
        })?;
        if ids.iter().any(|earlier| earlier == id) {
            return Err(ConfigError::field(
                entry,
                at,
                format!("`{id}` is named twice"),
            ));
        }
        ids.push(id.to_owned());
    }
    Ok(ids)
}

impl Preset {
    /// The `<name>` of [`Preset::served_model`], the name the pod's vLLM server serves: the model
    /// ([`PodSpec::served_model_name`]), which [`parse`] checks.
    pub fn served_name(&self) -> &str {
        self.served_model
            .rsplit_once('@')
            .map_or(self.served_model.as_str(), |(name, _)| name)
    }

    /// The pod of the preset on the GPU type `gpu_type_id`, named `name` (default
    /// `weft-<preset id>`): the model, the vLLM settings, the preset's further arguments
    /// ([`PodSpec::extra_args`], after the fixed ones of [`PodSpec::argv`]), the disks.
    pub fn pod_spec(&self, gpu_type_id: &str, name: Option<&str>) -> PodSpec {
        PodSpec {
            name: name.map_or_else(|| format!("weft-{}", self.id), str::to_owned),
            gpu_type_id: gpu_type_id.to_owned(),
            gpu_count: self.gpu_count,
            model: self.model.clone(),
            volume_gb: self.volume_gb,
            container_disk_gb: self.container_disk_gb,
            max_model_len: Some(self.max_model_len),
            max_num_seqs: self.max_num_seqs,
            gpu_memory_utilization: Some(self.gpu_memory_utilization),
            extra_args: self.vllm_args.clone(),
        }
    }

    /// The `settings.pods` entry of a pod started from the preset: its id, the served model and
    /// the name of the secret that holds its API key.
    pub fn pod_route(&self, pod_id: &str, key_secret: Option<&str>) -> PodRoute {
        PodRoute {
            id: pod_id.to_owned(),
            model: self.served_model.clone(),
            base_url: None,
            gpu_count: self.gpu_count,
            key_secret: key_secret.map(str::to_owned),
        }
    }
}

/// The secure price and stock of one GPU type, as Runpod answered [`price_query`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GpuPrice {
    /// The GPU type's id.
    pub gpu: String,
    /// The memory of one GPU in GB, when Runpod says.
    pub memory_gb: Option<u64>,
    /// The price per hour of the preset's GPU count, when Runpod states one.
    pub per_hr: Option<Usd>,
    /// The stock, such as `High` or `Low`; `None` when none is free.
    pub stock: Option<String>,
}

impl GpuPrice {
    /// Whether a pod of `preset` may start on it: in stock, priced at or under the ceiling, and
    /// with the memory the preset needs when Runpod states it.
    pub fn fits(&self, preset: &Preset) -> bool {
        self.stock.is_some()
            && self
                .per_hr
                .is_some_and(|price| price <= preset.max_price_per_hr)
            && self
                .memory_gb
                .is_none_or(|memory| memory >= preset.min_gpu_memory_gb)
    }
}

impl std::fmt::Display for GpuPrice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match (&self.stock, self.per_hr) {
            (None, _) => write!(f, "{} out of stock", self.gpu),
            (Some(stock), Some(price)) => write!(f, "{} {price} USD/hr {stock}", self.gpu),
            (Some(stock), None) => write!(f, "{} no price {stock}", self.gpu),
        }
    }
}

/// The query of the secure price and stock of the GPU type `gpu` for `count` GPUs.
pub fn price_query(gpu: &str, count: u64) -> String {
    format!(
        "query {{ gpuTypes(input: {{id: {}}}) {{ id memoryInGb securePrice \
         lowestPrice(input: {{gpuCount: {count}, secureCloud: true}}) \
         {{ uninterruptablePrice stockStatus }} }} }}",
        literal(gpu)
    )
}

/// The GPU type a pod of `preset` starts on: the first of its types, in its order, that
/// [`GpuPrice::fits`].
pub fn choose<'a>(preset: &Preset, prices: &'a [GpuPrice]) -> Option<&'a GpuPrice> {
    preset.gpu_types.iter().find_map(|gpu| {
        prices
            .iter()
            .find(|price| &price.gpu == gpu && price.fits(preset))
    })
}

/// Why a preset did not start.
#[derive(Debug, Clone, PartialEq)]
pub enum PresetError {
    /// No GPU type of the preset is in stock at or under its ceiling; no deploy was sent.
    NoGpuUnderCeiling {
        /// The preset's id.
        preset: String,
        /// Its ceiling.
        ceiling: Usd,
        /// What Runpod answered for each of its GPU types.
        prices: Vec<GpuPrice>,
    },
    /// Reading the prices failed; no deploy was sent.
    Prices(Failure),
    /// The start itself: refused before sending, or failed.
    Start(StartError),
}

impl PresetError {
    /// The reason word.
    pub fn reason(&self) -> &'static str {
        match self {
            Self::NoGpuUnderCeiling { .. } => "no-gpu-under-ceiling",
            Self::Prices(failure) => failure.reason(),
            Self::Start(error) => error.reason(),
        }
    }
}

impl std::fmt::Display for PresetError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoGpuUnderCeiling {
                preset,
                ceiling,
                prices,
            } => {
                let read: Vec<String> = prices.iter().map(GpuPrice::to_string).collect();
                write!(
                    f,
                    "no GPU type of preset {preset} is in stock at or under {ceiling} USD/hr: {}",
                    read.join("; ")
                )
            }
            Self::Prices(failure) => write!(f, "the prices did not read: {}", failure.reason()),
            Self::Start(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for PresetError {}

/// A pod started from a preset.
#[derive(Debug, Clone, PartialEq)]
pub struct PresetStart {
    /// The pod as Runpod answered the deploy.
    pub pod: Pod,
    /// The GPU type it was started on.
    pub gpu: String,
    /// That type's price per hour, as read before the deploy.
    pub per_hr: Usd,
    /// Its `settings.pods` entry.
    pub route: PodRoute,
}

impl Runpod {
    /// The price and stock of each GPU type of `preset`, in its order: one [`price_query`] each.
    ///
    /// # Errors
    ///
    /// A call that failed, or an answer without the list.
    pub fn gpu_prices(&self, preset: &Preset, secret: &Secret) -> Result<Vec<GpuPrice>, Failure> {
        preset
            .gpu_types
            .iter()
            .map(|gpu| {
                let data = self.query(&price_query(gpu, preset.gpu_count), secret)?;
                let types = data["gpuTypes"]
                    .as_array()
                    .ok_or(Failure::UnexpectedAnswer)?;
                let Some(answer) = types
                    .iter()
                    .find(|answer| answer["id"].as_str() == Some(gpu))
                else {
                    return Ok(GpuPrice {
                        gpu: gpu.clone(),
                        memory_gb: None,
                        per_hr: None,
                        stock: None,
                    });
                };
                let lowest = &answer["lowestPrice"];
                let per_gpu = lowest["uninterruptablePrice"]
                    .as_f64()
                    .or_else(|| answer["securePrice"].as_f64())
                    .filter(|price| *price > 0.0)
                    .and_then(Usd::from_dollars);
                Ok(GpuPrice {
                    gpu: gpu.clone(),
                    memory_gb: answer["memoryInGb"].as_u64(),
                    per_hr: per_gpu.map(|price| price.times(preset.gpu_count)),
                    stock: lowest["stockStatus"]
                        .as_str()
                        .filter(|stock| !stock.is_empty())
                        .map(str::to_owned),
                })
            })
            .collect()
    }

    /// The offering of `preset`: its id, its served model, and the GPU type it would start on
    /// now with that type's price ([`choose`]); no GPU type and no price when none fits.
    ///
    /// # Errors
    ///
    /// Those of [`Runpod::gpu_prices`].
    pub fn preset_offering(&self, preset: &Preset, secret: &Secret) -> Result<Offering, Failure> {
        let prices = self.gpu_prices(preset, secret)?;
        let chosen = choose(preset, &prices);
        Ok(Offering {
            contract: MODEL_ENDPOINT,
            id: preset.id.clone(),
            name: preset.served_model.clone(),
            price: Some(OfferingPrice {
                model: preset.model.clone(),
                machine: chosen.map(|price| price.gpu.clone()),
                per_hr: chosen.and_then(|price| price.per_hr),
                ceiling_per_hr: preset.max_price_per_hr,
            }),
        })
    }

    /// The offerings of the presets `settings.presets` names, in its order.
    ///
    /// # Errors
    ///
    /// Those of [`Runpod::gpu_prices`].
    pub fn preset_offerings(&self, secret: &Secret) -> Result<Vec<Offering>, Failure> {
        self.settings
            .presets
            .iter()
            .filter_map(|id| find(id))
            .map(|preset| self.preset_offering(preset, secret))
            .collect()
    }

    /// Starts one pod of `preset` on Runpod's secure cloud: reads the prices of its GPU types,
    /// takes the first that fits ([`choose`]) and sends one deploy through
    /// [`Runpod::start_pod_with_key`] with the preset's image, model and settings, `api_key` as
    /// the pod's API key and `name` as its name (default `weft-<preset id>`). This costs money once
    /// Runpod places the pod.
    ///
    /// # Errors
    ///
    /// [`PresetError::Prices`] when the prices did not read and [`PresetError::NoGpuUnderCeiling`]
    /// when no type fits, each before any deploy; [`PresetError::Start`] for what
    /// [`Runpod::start_pod_with_key`] answers.
    pub fn start_preset(
        &self,
        preset: &Preset,
        api_key: Option<&Secret>,
        name: Option<&str>,
        secret: &Secret,
    ) -> Result<PresetStart, PresetError> {
        let prices = self
            .gpu_prices(preset, secret)
            .map_err(PresetError::Prices)?;
        let Some(chosen) = choose(preset, &prices) else {
            return Err(PresetError::NoGpuUnderCeiling {
                preset: preset.id.clone(),
                ceiling: preset.max_price_per_hr,
                prices,
            });
        };
        let per_hr = chosen
            .per_hr
            .filter(|price| *price <= preset.max_price_per_hr)
            .ok_or_else(|| StartError::invalid("price", "over the preset's ceiling"))
            .map_err(PresetError::Start)?;
        let spec = preset.pod_spec(&chosen.gpu, name);
        let adapter = Runpod {
            settings: Settings {
                image: preset.image.clone(),
                ..self.settings.clone()
            },
            http: Arc::clone(&self.http),
        };
        let pod = adapter
            .start_pod_with_key(&spec, api_key, secret)
            .map_err(PresetError::Start)?;
        let route = preset.pod_route(&pod.id, self.settings.pod_key_secret.as_deref());
        Ok(PresetStart {
            pod,
            gpu: chosen.gpu.clone(),
            per_hr,
            route,
        })
    }
}

/// The JSON of a `settings.pods` entry.
pub fn pod_entry(route: &PodRoute) -> Value {
    let mut entry = json!({"id": route.id, "model": route.model});
    if route.gpu_count != 1 {
        entry["gpu_count"] = json!(route.gpu_count);
    }
    if let Some(url) = &route.base_url {
        entry["base_url"] = json!(url);
    }
    if let Some(name) = &route.key_secret {
        entry["key_secret"] = json!(name);
    }
    entry
}

/// The providers config `text` with `route` added to `settings.pods` of the runpod entry
/// `provider` (outcome 4 of `story:runpod-model-presets`). A text that opens with `[` is written
/// back as JSON, any other as YAML; the result reads with [`parse_config`].
///
/// # Errors
///
/// A text that does not read, no runpod entry of that name, a `settings.pods` that is not a list,
/// or a result [`parse_config`] refuses (a pod of that id or model listed already): the message
/// names the entry and the field.
pub fn add_pod_entry(text: &str, provider: &str, route: &PodRoute) -> Result<String, String> {
    let mut value: Value =
        serde_norway::from_str(text).map_err(|error| format!("not YAML or JSON: {error}"))?;
    let entry = value
        .as_array_mut()
        .and_then(|entries| {
            entries.iter_mut().find(|entry| {
                entry["name"].as_str() == Some(provider)
                    && entry["adapter"].as_str() == Some(super::ADAPTER)
            })
        })
        .ok_or_else(|| format!("no runpod provider `{provider}`"))?;
    let object = entry
        .as_object_mut()
        .ok_or_else(|| format!("{provider}: not an object"))?;
    let settings = object
        .entry("settings")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .ok_or_else(|| format!("{provider}: settings is not an object"))?;
    settings
        .entry("pods")
        .or_insert_with(|| json!([]))
        .as_array_mut()
        .ok_or_else(|| format!("{provider}: settings.pods is not a list"))?
        .push(pod_entry(route));
    let written = if text.trim_start().starts_with('[') {
        let mut json = serde_json::to_string_pretty(&value).map_err(|error| error.to_string())?;
        json.push('\n');
        json
    } else {
        serde_norway::to_string(&value).map_err(|error| error.to_string())?
    };
    parse_config(&written).map_err(|error| error.to_string())?;
    Ok(written)
}

/// Whether `name` may name the secret of a pod's API key ([`dns_label`]).
pub fn key_secret_name(name: &str) -> bool {
    dns_label(name)
}
