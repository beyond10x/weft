//! The providers of the control host (`docs/provider-registry.md`): the registry of
//! [`weft_platform::providers`] over the config file `--providers <file>` names, and the route
//! that lists them.
//!
//! `GET /weft/providers` answers `{"rows": [...]}`, one row per provider with its name, adapter,
//! contributions, secret name, state, reason and what its last passing check listed
//! ([`ProviderStatus::to_json`]). It sits under `/weft/`, which the consoles' server forwards to
//! the control host. It answers the caller `weft.actors.ClusterOperator` only (`403` for any
//! other and for no caller, so a build that trusts no caller header answers `403` to all), and
//! only `GET` (`405`). No row names a secret's value.
//!
//! The binary reads the file at start ([`Providers::open`]: a file it refuses stops the start),
//! checks every provider once it listens, and reads the file again every second
//! ([`Providers::reload`]): changed bytes are applied ([`Registry::apply`]) and checked again. A
//! changed file it refuses keeps what it held, and the refusal is written to stderr once.
//!
//! `POST /weft/providers/<name>/start` with `{"preset": "<id>"}` starts a preset of the runpod
//! provider `<name>` (`story:runpod-model-presets`, the console's "runpod, the model with its
//! cost, OK"): only a preset of the catalogue that the entry's `settings.presets` offers, as the
//! cluster operator, with the API key of the secret `settings.pod_key_secret` names. It sends one
//! deploy on Runpod's secure cloud through [`runpod::Runpod::start_preset`], on the first GPU type
//! in stock at or under the preset's ceiling, and adds the pod to the entry's `settings.pods` in
//! the providers file, which the control host reads again at once; the running model gateway
//! routes the pod's model from its next request on (`story:gateway-reloads-pods`). Answers: `201`
//! with the pod; `400` for a body that is not `{"preset": <id>}`; `403` for another caller; `404` for no runpod provider of that name or a preset it does not
//! offer; `405` for another method; `409` for a secret that does not resolve, no
//! `pod_key_secret`, or no GPU type in stock at or under the ceiling (with the prices read, and no
//! deploy sent); `502` for a call to Runpod that failed.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use serde_json::{json, Value};
use weft_platform::providers::runpod::{self, presets};
use weft_platform::providers::{
    parse_config, HttpClient, ProviderConfig, ProviderStatus, Registry, SecretSource,
};
use weft_server::http::{self, Request, Response};

/// The path of the route.
pub const PATH: &str = "/weft/providers";

/// The last segment of a preset start, `POST /weft/providers/<name>/start`.
pub const START: &str = "start";

/// Whether `path` is one of the routes of this module.
pub fn serves(path: &str) -> bool {
    path == PATH || start_target(path).is_some()
}

/// The provider name of a preset start's path.
fn start_target(path: &str) -> Option<&str> {
    path.strip_prefix(PATH)?
        .strip_prefix('/')?
        .strip_suffix(START)?
        .strip_suffix('/')
        .filter(|name| !name.is_empty() && !name.contains('/'))
}

/// A refusal of a preset start: `refused` and `reason`, and more members of `extra`.
fn refused(status: u16, reason: &str, detail: &str, extra: Value) -> Response {
    let mut body = json!({"refused": detail, "reason": reason});
    if let (Some(body), Some(extra)) = (body.as_object_mut(), extra.as_object()) {
        body.extend(extra.clone());
    }
    Response::new(status, http::JSON, body.to_string())
}

/// The one actor the route answers.
pub const READER: &str = "weft.actors.ClusterOperator";

/// The registry of one control host, its config file, and what the route shows.
pub struct Providers {
    file: Option<PathBuf>,
    /// What the file gave when last read: its bytes, applied or refused, or why it did not read.
    last: Mutex<Option<Result<Vec<u8>, String>>>,
    /// Held while providers are checked, which may call them.
    registry: Mutex<Registry>,
    /// What the route shows: the statuses after the last apply or check.
    shown: Mutex<Vec<ProviderStatus>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl Providers {
    /// A registry of `configs`, each Registered and unchecked, with no file.
    pub fn new(
        configs: Vec<ProviderConfig>,
        secrets: Arc<dyn SecretSource>,
        http: Arc<dyn HttpClient>,
    ) -> Self {
        let mut registry = Registry::new(secrets, http);
        registry.apply(configs);
        let shown = registry.statuses();
        Self {
            file: None,
            last: Mutex::new(None),
            registry: Mutex::new(registry),
            shown: Mutex::new(shown),
        }
    }

    /// The registry of the config file `file`, each provider Registered and unchecked.
    ///
    /// # Errors
    ///
    /// A file that does not read, or one [`parse_config`] refuses: the message names the file.
    pub fn open(
        file: &Path,
        secrets: Arc<dyn SecretSource>,
        http: Arc<dyn HttpClient>,
    ) -> Result<Self, String> {
        let bytes = std::fs::read(file)
            .map_err(|error| format!("--providers {}: {error}", file.display()))?;
        let configs = parse(file, &bytes)?;
        let mut providers = Self::new(configs, secrets, http);
        providers.file = Some(file.to_path_buf());
        *lock(&providers.last) = Some(Ok(bytes));
        Ok(providers)
    }

    /// Checks every provider that is not Retired ([`Registry::refresh`]) and shows the result.
    pub fn refresh(&self) {
        let mut registry = lock(&self.registry);
        registry.refresh();
        *lock(&self.shown) = registry.statuses();
    }

    /// Reads the config file again. Bytes unlike the last read are applied and checked
    /// ([`Providers::refresh`]); `Ok(true)` then. Unchanged bytes, or no file, are `Ok(false)`.
    ///
    /// # Errors
    ///
    /// A file that does not read, or changed bytes [`parse_config`] refuses; the registry keeps
    /// what it held. The same bytes, or the same read error, are not reported again.
    pub fn reload(&self) -> Result<bool, String> {
        let Some(file) = &self.file else {
            return Ok(false);
        };
        let read =
            std::fs::read(file).map_err(|error| format!("--providers {}: {error}", file.display()));
        {
            let mut last = lock(&self.last);
            if last.as_ref() == Some(&read) {
                return Ok(false);
            }
            *last = Some(read.clone());
        }
        let configs = parse(file, &read?)?;
        let mut registry = lock(&self.registry);
        registry.apply(configs);
        *lock(&self.shown) = registry.statuses();
        registry.refresh();
        *lock(&self.shown) = registry.statuses();
        Ok(true)
    }

    /// What the route shows.
    pub fn statuses(&self) -> Vec<ProviderStatus> {
        lock(&self.shown).clone()
    }

    /// The answer to a request on [`PATH`], as the caller [`crate::authenticate`] finds with
    /// `trust_callers`.
    pub fn answer(&self, request: &Request, trust_callers: bool) -> Response {
        if let Some(name) = start_target(&request.path) {
            return self.start_preset(name, request, trust_callers);
        }
        if request.method != "GET" {
            return http::method_not_allowed("GET");
        }
        let (caller, _) = crate::authenticate(request, trust_callers);
        if caller.map(|caller| caller.actor.name()) != Some(READER) {
            return Response::refusal(403, &format!("not granted: only {READER} reads {PATH}"));
        }
        let rows: Vec<_> = self
            .statuses()
            .iter()
            .map(ProviderStatus::to_json)
            .collect();
        Response::new(200, http::JSON, json!({ "rows": rows }).to_string())
    }

    /// `POST /weft/providers/<name>/start` (the module's documentation).
    fn start_preset(&self, name: &str, request: &Request, trust_callers: bool) -> Response {
        if request.method != "POST" {
            return http::method_not_allowed("POST");
        }
        let (caller, _) = crate::authenticate(request, trust_callers);
        if caller.map(|caller| caller.actor.name()) != Some(READER) {
            return Response::refusal(403, &format!("not granted: only {READER} starts a preset"));
        }
        let body: Option<Value> = serde_json::from_slice(&request.body).ok();
        let Some(id) = body
            .as_ref()
            .and_then(Value::as_object)
            .filter(|object| object.len() == 1)
            .and_then(|object| object.get("preset"))
            .and_then(Value::as_str)
        else {
            return refused(
                400,
                "invalid-request",
                "the body is {\"preset\": <id>}",
                json!({}),
            );
        };
        let (config, registry_secret, pod_key, http) = {
            let registry = lock(&self.registry);
            let config = registry
                .config(name)
                .filter(|config| config.adapter == runpod::ADAPTER);
            let resolve = |secret: Option<&str>| secret.and_then(|name| registry.resolve(name));
            let settings = config
                .as_ref()
                .and_then(|config| runpod::Settings::read(0, &config.settings).ok());
            (
                config.clone().zip(settings.clone()),
                resolve(config.as_ref().and_then(|config| config.secret.as_deref())),
                resolve(settings.as_ref().and_then(|s| s.pod_key_secret.as_deref())),
                registry.http(),
            )
        };
        let Some((config, settings)) = config else {
            return refused(
                404,
                "no-such-provider",
                &format!("no runpod provider {name}"),
                json!({}),
            );
        };
        let Some(preset) = presets::find(id).filter(|_| settings.presets.iter().any(|p| p == id))
        else {
            return refused(
                404,
                "preset-not-offered",
                &format!(
                    "{name} offers no preset of that id: only {}",
                    settings.presets.join(", ")
                ),
                json!({"offered": settings.presets}),
            );
        };
        let Some(secret) = registry_secret else {
            return refused(
                409,
                "secret-missing",
                &format!("the secret of {name} does not resolve"),
                json!({}),
            );
        };
        let Some(key_name) = settings.pod_key_secret.clone() else {
            return refused(
                409,
                "pod-key-secret-missing",
                &format!(
                    "{name} names no settings.pod_key_secret: the secret of the pod's API key"
                ),
                json!({}),
            );
        };
        let Some(pod_key) = pod_key else {
            return refused(
                409,
                "secret-missing",
                &format!("the secret {key_name} does not resolve"),
                json!({}),
            );
        };
        let adapter = runpod::Runpod::new(settings, http);
        let started = match adapter.start_preset(preset, Some(&pod_key), None, &secret) {
            Ok(started) => started,
            Err(error) => {
                let (status, extra) = match &error {
                    presets::PresetError::NoGpuUnderCeiling { prices, .. } => {
                        let prices: Vec<Value> = prices
                            .iter()
                            .map(|price| {
                                json!({
                                    "gpu": price.gpu,
                                    "per_hr_usd": price.per_hr.map(|p| p.dollars()),
                                    "stock": price.stock,
                                    "memory_gb": price.memory_gb,
                                })
                            })
                            .collect();
                        (409, json!({"prices": prices}))
                    }
                    presets::PresetError::Prices(_)
                    | presets::PresetError::Start(runpod::StartError::Failed(_)) => {
                        (502, json!({}))
                    }
                    presets::PresetError::Start(_) => (422, json!({})),
                };
                return refused(status, error.reason(), &error.to_string(), extra);
            }
        };
        let entry = presets::pod_entry(&started.route);
        let written = self.add_pod(&config.name, &started.route);
        if let Err(error) = &written {
            eprintln!(
                "weft: the pod {} of {name} was started and not written: {error}",
                started.pod.id
            );
        }
        let answer = json!({
            "provider": config.name,
            "preset": preset.id,
            "model": preset.served_model,
            "pod": started.pod.id,
            "gpu": started.gpu,
            "per_hr_usd": started.per_hr.dollars(),
            "cost_per_hr_usd": started.pod.cost_per_hr,
            "url": format!("https://{}-{}.proxy.runpod.net", started.pod.id, runpod::MODEL_PORT),
            "pods_entry": entry,
            "written": written.is_ok(),
        });
        Response::new(201, http::JSON, answer.to_string())
    }

    /// Adds `route` to `settings.pods` of `provider` in the providers file and reads the file
    /// again; with no file, nothing is written.
    fn add_pod(&self, provider: &str, route: &runpod::PodRoute) -> Result<(), String> {
        let Some(file) = &self.file else {
            return Err("the control host has no providers file".to_owned());
        };
        let text = std::fs::read_to_string(file)
            .map_err(|error| format!("--providers {}: {error}", file.display()))?;
        let written = presets::add_pod_entry(&text, provider, route)?;
        let mut temporary = file.clone().into_os_string();
        temporary.push(".weft-new");
        let temporary = PathBuf::from(temporary);
        std::fs::write(&temporary, written)
            .and_then(|()| std::fs::rename(&temporary, file))
            .map_err(|error| format!("--providers {}: {error}", file.display()))?;
        self.reload().map(|_| ())
    }
}

fn parse(file: &Path, bytes: &[u8]) -> Result<Vec<ProviderConfig>, String> {
    let text = std::str::from_utf8(bytes)
        .map_err(|_| format!("--providers {}: not UTF-8", file.display()))?;
    parse_config(text).map_err(|error| format!("--providers {}: {error}", file.display()))
}
