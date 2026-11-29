//! The provider registry (`docs/provider-registry.md`, `story:provider-registry-runpod`): a
//! provider is an outside service that contributes `machines` (instance types with their
//! devices), `offerings` (hosted endpoints of a contract, `model_endpoint` first) or both. The
//! control host reads the providers from a config file ([`parse_config`]); this module holds what
//! each one is ([`ProviderStatus`]) and moves it between the states cloudspec's draft story
//! `providers-contribute` names:
//!
//! - every provider starts [`State::Registered`], with the reason `unchecked`;
//! - [`Registry::refresh`] resolves its secret by name through a [`SecretSource`]. A secret that
//!   does not resolve keeps it Registered with the reason `secret-missing`, and nothing calls the
//!   provider;
//! - with the secret, the provider's adapter checks it and lists what it contributes: a passing
//!   check makes it [`State::Ready`], a failing one [`State::Failing`] with the reason of the
//!   failure ([`Failure`]);
//! - a provider [`Registry::apply`] no longer finds in the config is [`State::Retired`], with the
//!   reason `removed-from-config`, and is not called again.
//!
//! A secret's value lives only in a [`Secret`], which shows no value in its `Debug` and has no
//! `Display`; an adapter puts it into the one request header that needs it and nowhere else. No
//! reason, error or status names a value. The registry is not an ESS entity yet: the design file
//! says how it maps onto cloudspec's layer-2 provider.

pub mod http;
pub mod runpod;

use std::collections::HashSet;
use std::fmt;
use std::sync::Arc;

use serde_json::{json, Map, Value};

pub use http::{HttpAnswer, HttpClient, HttpRequest, PlainHttp, TransportError};

/// The reason of a provider that was never checked.
pub const UNCHECKED: &str = "unchecked";

/// The reason of a provider whose secret does not resolve.
pub const SECRET_MISSING: &str = "secret-missing";

/// The reason of a provider removed from the config.
pub const REMOVED_FROM_CONFIG: &str = "removed-from-config";

/// The reason of a provider whose config names no adapter or settings it can be called with (a
/// config made without [`parse_config`]); it is never called.
pub const INVALID_CONFIG: &str = "invalid-config";

/// The adapters a config entry may name.
pub const ADAPTERS: [&str; 1] = [runpod::ADAPTER];

/// What a provider contributes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Contribution {
    /// Instance types with their devices, for node pools.
    Machines,
    /// Hosted endpoints of a contract (`model_endpoint`).
    Offerings,
}

impl Contribution {
    /// The word of the config and of the route.
    pub fn name(self) -> &'static str {
        match self {
            Self::Machines => "machines",
            Self::Offerings => "offerings",
        }
    }

    fn from_name(word: &str) -> Option<Self> {
        [Self::Machines, Self::Offerings]
            .into_iter()
            .find(|contribution| contribution.name() == word)
    }
}

/// The state of a provider (cloudspec's draft story `providers-contribute`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// Named by the config, not (yet) shown to work.
    Registered,
    /// Its secret resolved and its check passed.
    Ready,
    /// Its check failed.
    Failing,
    /// Removed from the config.
    Retired,
}

impl State {
    /// The word of the route.
    pub fn name(self) -> &'static str {
        match self {
            Self::Registered => "Registered",
            Self::Ready => "Ready",
            Self::Failing => "Failing",
            Self::Retired => "Retired",
        }
    }
}

/// A secret's value. Its `Debug` shows no value and it has no `Display`, so neither a log line
/// nor an error can carry it by formatting.
pub struct Secret(String);

impl Secret {
    /// The secret with the value `value`.
    pub fn new(value: String) -> Self {
        Self(value)
    }

    /// The value, for the one request header an adapter puts it in.
    pub(crate) fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(<redacted>)")
    }
}

/// Where a provider's secret is resolved, by its name.
pub trait SecretSource: Send + Sync {
    /// The secret named `name`; `None` when the source holds none of that name.
    fn resolve(&self, name: &str) -> Option<Secret>;
}

/// The source of a control host with no secret store: every name is missing. Which store holds a
/// provider's key is not decided (`docs/provider-registry.md`).
#[derive(Debug, Clone, Copy, Default)]
pub struct NoSecretStore;

impl SecretSource for NoSecretStore {
    fn resolve(&self, _name: &str) -> Option<Secret> {
        None
    }
}

/// One instance type a provider of `machines` offers: its devices' kind, how many of them one
/// instance holds at most, and each one's memory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MachineType {
    /// The provider's id of the type.
    pub id: String,
    /// The provider's display name.
    pub name: String,
    /// The kind of device (the GPU model as the provider names it).
    pub device_kind: String,
    /// The most devices of the kind one instance holds.
    pub count: u64,
    /// The memory of one device, in GB as the provider states it.
    pub memory_gb: u64,
}

impl MachineType {
    fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "name": self.name,
            "device_kind": self.device_kind,
            "count": self.count,
            "memory_gb": self.memory_gb,
        })
    }
}

/// The contract of every offering listed today.
pub const MODEL_ENDPOINT: &str = "model_endpoint";

/// One hosted offering of a provider of `offerings`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offering {
    /// The contract it serves: [`MODEL_ENDPOINT`].
    pub contract: &'static str,
    /// The provider's id of the offering.
    pub id: String,
    /// Its name.
    pub name: String,
}

impl Offering {
    fn to_json(&self) -> Value {
        json!({"contract": self.contract, "id": self.id, "name": self.name})
    }
}

/// What a passing check listed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Listing {
    pub machines: Vec<MachineType>,
    pub offerings: Vec<Offering>,
}

/// Why a provider's check or listing failed: the reason of [`State::Failing`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    /// The provider refused the secret (`401`, `403`, or its own word for it).
    CredentialRefused,
    /// The provider did not answer.
    Unreachable,
    /// The provider's address uses a scheme this build's client does not speak (`https`).
    TransportUnsupported,
    /// The provider answered something the adapter does not read.
    UnexpectedAnswer,
}

impl Failure {
    /// The reason word.
    pub fn reason(self) -> &'static str {
        match self {
            Self::CredentialRefused => "credential-refused",
            Self::Unreachable => "unreachable",
            Self::TransportUnsupported => "transport-unsupported",
            Self::UnexpectedAnswer => "unexpected-answer",
        }
    }
}

/// One provider's calls: its check, then the listing of what it contributes.
pub trait Adapter: Send + Sync {
    /// Checks `secret` with the provider, then lists what `contributes` names.
    ///
    /// # Errors
    ///
    /// The [`Failure`] of the first call that failed.
    fn verify(&self, contributes: &[Contribution], secret: &Secret) -> Result<Listing, Failure>;
}

/// One entry of the config.
#[derive(Debug, Clone, PartialEq)]
pub struct ProviderConfig {
    /// The provider's name, unique in the config.
    pub name: String,
    /// The adapter that calls it: one of [`ADAPTERS`].
    pub adapter: String,
    /// What it contributes, in the config's order, without repeats.
    pub contributes: Vec<Contribution>,
    /// The name of its secret, never a value.
    pub secret: String,
    /// The adapter's own settings, checked by the adapter.
    pub settings: Map<String, Value>,
}

/// A config the registry refuses: the entry (by its index) and the field, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigError {
    /// The index of the entry; `None` for the file as a whole.
    pub entry: Option<usize>,
    /// The field: `providers` for the file as a whole, `settings.<key>` for a setting.
    pub field: String,
    /// Why.
    pub reason: String,
}

impl ConfigError {
    fn file(reason: impl Into<String>) -> Self {
        Self {
            entry: None,
            field: "providers".to_owned(),
            reason: reason.into(),
        }
    }

    pub(crate) fn field(entry: usize, field: impl Into<String>, reason: impl Into<String>) -> Self {
        Self {
            entry: Some(entry),
            field: field.into(),
            reason: reason.into(),
        }
    }
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.entry {
            Some(entry) => write!(f, "providers[{entry}].{}: {}", self.field, self.reason),
            None => write!(f, "{}: {}", self.field, self.reason),
        }
    }
}

impl std::error::Error for ConfigError {}

/// The keys an entry may have.
const KEYS: [&str; 5] = ["name", "adapter", "contributes", "secret", "settings"];

/// The entries of a config file: a YAML list (JSON is YAML too) of objects with `name`,
/// `adapter`, `contributes` (`machines`, `offerings` or both), `secret` (a name) and, optionally,
/// the adapter's `settings`.
///
/// # Errors
///
/// A file that is not a list, an entry that lacks a field or has one this function does not know,
/// an adapter not in [`ADAPTERS`], an empty or repeated contribution or one of another word, a
/// name used twice, or a setting the adapter refuses.
pub fn parse_config(text: &str) -> Result<Vec<ProviderConfig>, ConfigError> {
    let value: Value = serde_norway::from_str(text)
        .map_err(|error| ConfigError::file(format!("not YAML or JSON: {error}")))?;
    let entries = value
        .as_array()
        .ok_or_else(|| ConfigError::file("not a list of providers"))?;
    let mut names = HashSet::new();
    let mut configs = Vec::with_capacity(entries.len());
    for (index, entry) in entries.iter().enumerate() {
        let config = parse_entry(index, entry)?;
        if !names.insert(config.name.clone()) {
            return Err(ConfigError::field(
                index,
                "name",
                format!("`{}` names an earlier entry too", config.name),
            ));
        }
        configs.push(config);
    }
    Ok(configs)
}

fn parse_entry(index: usize, entry: &Value) -> Result<ProviderConfig, ConfigError> {
    let object = entry
        .as_object()
        .ok_or_else(|| ConfigError::field(index, "providers", "an entry is not an object"))?;
    if let Some(key) = object.keys().find(|key| !KEYS.contains(&key.as_str())) {
        return Err(ConfigError::field(
            index,
            key.clone(),
            format!("not a field of an entry ({})", KEYS.join(", ")),
        ));
    }
    let text = |field: &str| {
        object
            .get(field)
            .and_then(Value::as_str)
            .filter(|text| !text.is_empty())
            .map(str::to_owned)
            .ok_or_else(|| ConfigError::field(index, field, "required, a non-empty string"))
    };
    let name = text("name")?;
    let adapter = text("adapter")?;
    if !ADAPTERS.contains(&adapter.as_str()) {
        return Err(ConfigError::field(
            index,
            "adapter",
            format!("`{adapter}` is none of {}", ADAPTERS.join(", ")),
        ));
    }
    let words = object
        .get("contributes")
        .and_then(Value::as_array)
        .filter(|words| !words.is_empty())
        .ok_or_else(|| {
            ConfigError::field(
                index,
                "contributes",
                "required, a non-empty list of machines and offerings",
            )
        })?;
    let mut contributes = Vec::with_capacity(words.len());
    for word in words {
        let contribution = word
            .as_str()
            .and_then(Contribution::from_name)
            .ok_or_else(|| {
                ConfigError::field(
                    index,
                    "contributes",
                    format!("{word} is neither machines nor offerings"),
                )
            })?;
        if contributes.contains(&contribution) {
            return Err(ConfigError::field(
                index,
                "contributes",
                format!("{} is named twice", contribution.name()),
            ));
        }
        contributes.push(contribution);
    }
    let secret = text("secret")?;
    let settings = match object.get("settings") {
        None | Some(Value::Null) => Map::new(),
        Some(Value::Object(settings)) => settings.clone(),
        Some(_) => {
            return Err(ConfigError::field(
                index,
                "settings",
                "an object of settings",
            ));
        }
    };
    // Only one adapter exists; its settings are checked here, so a bad one is refused at start.
    runpod::Settings::read(index, &settings)?;
    Ok(ProviderConfig {
        name,
        adapter,
        contributes,
        secret,
        settings,
    })
}

/// What the registry holds of one provider: its config, its state and reason, and what its last
/// passing check listed. Names its secret, never the value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderStatus {
    pub name: String,
    pub adapter: String,
    pub contributes: Vec<Contribution>,
    /// The secret's name.
    pub secret: String,
    pub state: State,
    /// Why it is in its state; `None` for Ready.
    pub reason: Option<String>,
    pub machines: Vec<MachineType>,
    pub offerings: Vec<Offering>,
}

impl ProviderStatus {
    /// The row of the route: every field, the state and contributions as their words.
    pub fn to_json(&self) -> Value {
        json!({
            "name": self.name,
            "adapter": self.adapter,
            "contributes": self.contributes.iter().map(|c| c.name()).collect::<Vec<_>>(),
            "secret": self.secret,
            "state": self.state.name(),
            "reason": self.reason,
            "machines": self.machines.iter().map(MachineType::to_json).collect::<Vec<_>>(),
            "offerings": self.offerings.iter().map(Offering::to_json).collect::<Vec<_>>(),
        })
    }

    fn set(&mut self, state: State, reason: Option<&str>, listing: Listing) {
        self.state = state;
        self.reason = reason.map(str::to_owned);
        self.machines = listing.machines;
        self.offerings = listing.offerings;
    }
}

struct Entry {
    config: ProviderConfig,
    /// `None` for a config [`parse_config`] would refuse (made by hand): never called.
    adapter: Option<Box<dyn Adapter>>,
    status: ProviderStatus,
}

/// The providers of one control host.
pub struct Registry {
    entries: Vec<Entry>,
    secrets: Arc<dyn SecretSource>,
    http: Arc<dyn HttpClient>,
}

impl Registry {
    /// An empty registry that resolves secrets through `secrets` and calls providers through
    /// `http`.
    pub fn new(secrets: Arc<dyn SecretSource>, http: Arc<dyn HttpClient>) -> Self {
        Self {
            entries: Vec::new(),
            secrets,
            http,
        }
    }

    /// Makes the registry hold `configs`: a provider not held yet, or held with another config,
    /// or Retired, starts over Registered (`unchecked`); one held with the same config keeps its
    /// state; one held that `configs` does not name is Retired (`removed-from-config`) and lists
    /// nothing. Retired providers stay listed, after the configured ones.
    pub fn apply(&mut self, configs: Vec<ProviderConfig>) {
        let mut held: Vec<Entry> = std::mem::take(&mut self.entries);
        let mut entries = Vec::with_capacity(configs.len());
        for config in configs {
            let kept = held
                .iter()
                .position(|entry| entry.config == config && entry.status.state != State::Retired);
            match kept {
                Some(at) => entries.push(held.remove(at)),
                None => {
                    held.retain(|entry| entry.config.name != config.name);
                    entries.push(self.entry(config));
                }
            }
        }
        for mut entry in held {
            if entry.status.state != State::Retired {
                entry.status.set(
                    State::Retired,
                    Some(REMOVED_FROM_CONFIG),
                    Listing::default(),
                );
            }
            entries.push(entry);
        }
        self.entries = entries;
    }

    fn entry(&self, config: ProviderConfig) -> Entry {
        let adapter = match config.adapter.as_str() {
            runpod::ADAPTER => runpod::Settings::read(0, &config.settings)
                .ok()
                .map(|settings| {
                    Box::new(runpod::Runpod::new(settings, Arc::clone(&self.http)))
                        as Box<dyn Adapter>
                }),
            _ => None,
        };
        let status = ProviderStatus {
            name: config.name.clone(),
            adapter: config.adapter.clone(),
            contributes: config.contributes.clone(),
            secret: config.secret.clone(),
            state: State::Registered,
            reason: Some(UNCHECKED.to_owned()),
            machines: Vec::new(),
            offerings: Vec::new(),
        };
        Entry {
            config,
            adapter,
            status,
        }
    }

    /// Checks every provider that is not Retired: one whose secret does not resolve is
    /// Registered (`secret-missing`) and is not called; otherwise its adapter checks it and lists
    /// what it contributes, Ready on success and Failing with the failure's reason otherwise.
    pub fn refresh(&mut self) {
        for entry in &mut self.entries {
            if entry.status.state == State::Retired {
                continue;
            }
            let Some(secret) = self.secrets.resolve(&entry.config.secret) else {
                entry
                    .status
                    .set(State::Registered, Some(SECRET_MISSING), Listing::default());
                continue;
            };
            let Some(adapter) = &entry.adapter else {
                entry
                    .status
                    .set(State::Failing, Some(INVALID_CONFIG), Listing::default());
                continue;
            };
            match adapter.verify(&entry.config.contributes, &secret) {
                Ok(listing) => entry.status.set(State::Ready, None, listing),
                Err(failure) => {
                    entry
                        .status
                        .set(State::Failing, Some(failure.reason()), Listing::default());
                }
            }
        }
    }

    /// Every provider held, the configured ones in the config's order, then the Retired ones.
    pub fn statuses(&self) -> Vec<ProviderStatus> {
        self.entries
            .iter()
            .map(|entry| entry.status.clone())
            .collect()
    }
}
