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

pub mod claude;
pub mod http;
pub mod runpod;
pub mod tls;

use std::collections::HashSet;
use std::fmt;
use std::sync::Arc;

use serde_json::{json, Map, Value};

pub use http::{HttpAnswer, HttpClient, HttpRequest, PlainHttp, TransportError};
pub use tls::Tls;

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
pub const ADAPTERS: [&str; 2] = [runpod::ADAPTER, claude::ADAPTER];

/// What a provider contributes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Contribution {
    /// Instance types with their devices, for node pools.
    Machines,
    /// Hosted endpoints of a contract (`model_endpoint`).
    Offerings,
    /// Members of the credential pool: each a secret with the model it serves and its cap.
    Credentials,
}

impl Contribution {
    /// Every contribution, in the order the messages name them.
    pub const ALL: [Self; 3] = [Self::Machines, Self::Offerings, Self::Credentials];

    /// The word of the config and of the route.
    pub fn name(self) -> &'static str {
        match self {
            Self::Machines => "machines",
            Self::Offerings => "offerings",
            Self::Credentials => "credentials",
        }
    }

    fn from_name(word: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|contribution| contribution.name() == word)
    }
}

/// What the adapter `adapter` may contribute; empty for a name not in [`ADAPTERS`].
pub fn contributions_of(adapter: &str) -> &'static [Contribution] {
    match adapter {
        runpod::ADAPTER => &runpod::CONTRIBUTES,
        claude::ADAPTER => &claude::CONTRIBUTES,
        _ => &[],
    }
}

fn words(contributions: &[Contribution]) -> String {
    contributions
        .iter()
        .map(|contribution| contribution.name())
        .collect::<Vec<_>>()
        .join(", ")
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

    /// The value, for a delivery only: the environment file a start reads
    /// (`story:ports-cloud-secret-store-local`). Nothing else reads it out.
    pub fn reveal_for_delivery(&self) -> &str {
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

    /// A number that changes when what the source holds may have changed (a value added), so the
    /// control host checks its providers again; a source that never changes answers 0.
    fn generation(&self) -> u64 {
        0
    }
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
/// instance holds at most, and each one's memory. A count or memory the provider does not state
/// is unknown (`None`, `null` in the route's row), not a failure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MachineType {
    /// The provider's id of the type.
    pub id: String,
    /// The provider's display name.
    pub name: String,
    /// The kind of device (the GPU model as the provider names it).
    pub device_kind: String,
    /// The most devices of the kind one instance holds; `None` when the provider does not say.
    pub count: Option<u64>,
    /// The memory of one device, in GB as the provider states it; `None` when it does not say.
    pub memory_gb: Option<u64>,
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
    /// What starting it costs, for an offering started on demand (a Runpod preset,
    /// `story:runpod-model-presets`); `None` for an endpoint that runs already.
    pub price: Option<OfferingPrice>,
}

impl Offering {
    fn to_json(&self) -> Value {
        let mut row = json!({"contract": self.contract, "id": self.id, "name": self.name});
        if let Some(price) = &self.price {
            row["price"] = price.to_json();
        }
        row
    }
}

/// An amount of US dollars, held in millionths so that a price compares exactly.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Usd(u64);

impl Usd {
    /// The amount `dollars`; `None` for a negative or non-finite number, or one too large.
    pub fn from_dollars(dollars: f64) -> Option<Self> {
        let micros = (dollars * 1_000_000.0).round();
        (dollars.is_finite() && dollars >= 0.0 && micros < 1e15).then_some(Self(micros as u64))
    }

    /// The amount in dollars.
    pub fn dollars(self) -> f64 {
        self.0 as f64 / 1_000_000.0
    }

    /// The amount `count` times.
    pub fn times(self, count: u64) -> Self {
        Self(self.0.saturating_mul(count))
    }
}

impl fmt::Display for Usd {
    /// Two decimals when the amount is whole cents (`1.09`, `2.00`), else every decimal it has.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.0.is_multiple_of(10_000) {
            write!(f, "{:.2}", self.dollars())
        } else {
            write!(f, "{}", self.dollars())
        }
    }
}

/// What an offering started on demand costs: the model it serves, the machine type it would start
/// on, that type's price per hour and the most the offering may cost per hour. No machine type
/// (`machine: None`) when none is free at or under the ceiling.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfferingPrice {
    /// The model the offering serves (a Hugging Face repository for a Runpod preset).
    pub model: String,
    /// The machine type it would start on now, when one is free at or under the ceiling.
    pub machine: Option<String>,
    /// That machine type's price per hour, in US dollars.
    pub per_hr: Option<Usd>,
    /// The most it may cost per hour, in US dollars.
    pub ceiling_per_hr: Usd,
}

impl OfferingPrice {
    fn to_json(&self) -> Value {
        json!({
            "model": self.model,
            "machine": self.machine,
            "per_hr_usd": self.per_hr.map(Usd::dollars),
            "ceiling_per_hr_usd": self.ceiling_per_hr.dollars(),
        })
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
    /// The provider did not answer, or its `https://` certificate does not verify.
    Unreachable,
    /// The provider's address uses a scheme this build's client does not speak (neither `http` nor
    /// `https`).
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
    /// Checks `secret` (the provider's own, when its config names one) with the provider, then
    /// lists what `contributes` names.
    ///
    /// # Errors
    ///
    /// The [`Failure`] of the first call that failed.
    fn verify(
        &self,
        contributes: &[Contribution],
        secret: Option<&Secret>,
    ) -> Result<Listing, Failure>;
}

/// One member of a provider of `credentials`, as its config names it: a secret by name, the model
/// the credential serves and the live sessions it takes at most.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemberConfig {
    /// The member's id: its secret's name, or `<secret>.<model>` for each model of a config
    /// member that names a list of models (Claude's `models`).
    pub member_id: String,
    /// The secret that holds the credential, by name; never a value.
    pub secret: String,
    /// The model the credential serves.
    pub model: String,
    /// The live sessions the member takes at most.
    pub cap: u64,
    /// The account the member names instead of a secret (Claude's `account`,
    /// `story:claude-member-secrets`): its secret is `claude-<account>`, which the provider
    /// manages; `None` for a member that names its secret.
    pub account: Option<String>,
}

/// What the registry holds of one member: its config, and its state and reason, which follow its
/// own secret only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemberStatus {
    pub member: MemberConfig,
    /// Registered while its secret does not resolve (`secret-missing`), Ready once it does.
    pub state: State,
    pub reason: Option<String>,
}

impl MemberStatus {
    fn to_json(&self) -> Value {
        json!({
            "member_id": self.member.member_id,
            "secret": self.member.secret,
            "model": self.member.model,
            "cap": self.member.cap,
            "account": self.member.account,
            "managed": self.member.account.is_some(),
            "state": self.state.name(),
            "reason": self.reason,
        })
    }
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
    /// The name of its own secret, never a value. Runpod needs one; Claude needs one with
    /// `offerings` (the hosted API's key).
    pub secret: Option<String>,
    /// The adapter's own settings, checked by the adapter.
    pub settings: Map<String, Value>,
}

impl ProviderConfig {
    /// The members its settings name (Claude's `settings.members`); none for another adapter.
    pub fn members(&self) -> Vec<MemberConfig> {
        match self.adapter.as_str() {
            claude::ADAPTER => claude::Settings::read(0, &self.settings, &self.contributes)
                .map(|settings| settings.members)
                .unwrap_or_default(),
            _ => Vec::new(),
        }
    }

    /// The secrets the provider manages (`story:claude-member-secrets`): the secret of each member
    /// named by account, each once, in the config's order.
    pub fn managed_secrets(&self) -> Vec<String> {
        let mut names: Vec<String> = Vec::new();
        for member in self.members() {
            if member.account.is_some() && !names.contains(&member.secret) {
                names.push(member.secret);
            }
        }
        names
    }

    /// Every secret name the provider needs: its own, then each member's, each once.
    pub fn secret_names(&self) -> Vec<String> {
        let mut names: Vec<String> = self.secret.iter().cloned().collect();
        for member in self.members() {
            if !names.contains(&member.secret) {
                names.push(member.secret);
            }
        }
        names
    }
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
/// `adapter`, `contributes` (what the adapter may contribute: `machines`, `offerings`,
/// `credentials`), `secret` (a name; required by Runpod, and by Claude with `offerings`) and,
/// optionally, the adapter's `settings`.
///
/// # Errors
///
/// A file that is not a list, an entry that lacks a field or has one this function does not know,
/// an adapter not in [`ADAPTERS`], an empty or repeated contribution, one of another word or one
/// the adapter does not make (named in the message), a missing secret the adapter needs, a name
/// used twice, or a setting the adapter refuses.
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
                format!(
                    "required, a non-empty list of what {adapter} contributes ({})",
                    self::words(contributions_of(&adapter))
                ),
            )
        })?;
    let allowed = contributions_of(&adapter);
    let mut contributes = Vec::with_capacity(words.len());
    for word in words {
        let contribution = word
            .as_str()
            .and_then(Contribution::from_name)
            .ok_or_else(|| {
                ConfigError::field(
                    index,
                    "contributes",
                    format!("{word} is none of {}", self::words(&Contribution::ALL)),
                )
            })?;
        if !allowed.contains(&contribution) {
            return Err(ConfigError::field(
                index,
                "contributes",
                format!(
                    "{} is not a contribution of {adapter} ({})",
                    contribution.name(),
                    self::words(allowed)
                ),
            ));
        }
        if contributes.contains(&contribution) {
            return Err(ConfigError::field(
                index,
                "contributes",
                format!("{} is named twice", contribution.name()),
            ));
        }
        contributes.push(contribution);
    }
    let secret = match object.get("secret") {
        None | Some(Value::Null) => None,
        Some(_) => Some(text("secret")?),
    };
    let needs_secret = match adapter.as_str() {
        runpod::ADAPTER => Some("required, a non-empty string"),
        claude::ADAPTER if contributes.contains(&Contribution::Offerings) => {
            Some("required with offerings: the name of the hosted API's key")
        }
        _ => None,
    };
    if let (None, Some(reason)) = (&secret, needs_secret) {
        return Err(ConfigError::field(index, "secret", reason));
    }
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
    // The adapter's settings are checked here, so a bad one is refused at start.
    match adapter.as_str() {
        runpod::ADAPTER => {
            runpod::Settings::read(index, &settings)?;
        }
        _ => {
            claude::Settings::read(index, &settings, &contributes)?;
        }
    }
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
    /// The name of its own secret, when its config names one.
    pub secret: Option<String>,
    pub state: State,
    /// Why it is in its state; `None` for Ready.
    pub reason: Option<String>,
    pub machines: Vec<MachineType>,
    pub offerings: Vec<Offering>,
    /// The members of a provider of `credentials`, in the config's order.
    pub members: Vec<MemberStatus>,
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
            "members": self.members.iter().map(MemberStatus::to_json).collect::<Vec<_>>(),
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
                for member in &mut entry.status.members {
                    member.state = State::Retired;
                    member.reason = Some(REMOVED_FROM_CONFIG.to_owned());
                }
            }
            entries.push(entry);
        }
        self.entries = entries;
    }

    fn entry(&self, config: ProviderConfig) -> Entry {
        let adapter = match config.adapter.as_str() {
            runpod::ADAPTER if config.secret.is_some() => {
                runpod::Settings::read(0, &config.settings)
                    .ok()
                    .map(|settings| {
                        Box::new(runpod::Runpod::new(settings, Arc::clone(&self.http)))
                            as Box<dyn Adapter>
                    })
            }
            claude::ADAPTER => claude::Settings::read(0, &config.settings, &config.contributes)
                .ok()
                .filter(|_| {
                    config.secret.is_some()
                        || !config.contributes.contains(&Contribution::Offerings)
                })
                .map(|settings| {
                    Box::new(claude::Claude::new(settings, Arc::clone(&self.http)))
                        as Box<dyn Adapter>
                }),
            _ => None,
        };
        let members = config
            .members()
            .into_iter()
            .map(|member| MemberStatus {
                member,
                state: State::Registered,
                reason: Some(UNCHECKED.to_owned()),
            })
            .collect();
        let status = ProviderStatus {
            name: config.name.clone(),
            adapter: config.adapter.clone(),
            contributes: config.contributes.clone(),
            secret: config.secret.clone(),
            state: State::Registered,
            reason: Some(UNCHECKED.to_owned()),
            machines: Vec::new(),
            offerings: Vec::new(),
            members,
        };
        Entry {
            config,
            adapter,
            status,
        }
    }

    /// Checks every provider that is not Retired. Each member is Registered (`secret-missing`)
    /// while its own secret does not resolve and Ready once it does. A provider any of whose
    /// secrets (its own, its members') does not resolve is Registered (`secret-missing`) and is
    /// not called; otherwise its adapter checks it and lists what it contributes, Ready on
    /// success and Failing with the failure's reason otherwise.
    pub fn refresh(&mut self) {
        for entry in &mut self.entries {
            if entry.status.state == State::Retired {
                continue;
            }
            let mut missing = false;
            for member in &mut entry.status.members {
                if self.secrets.resolve(&member.member.secret).is_some() {
                    member.state = State::Ready;
                    member.reason = None;
                } else {
                    missing = true;
                    member.state = State::Registered;
                    member.reason = Some(SECRET_MISSING.to_owned());
                }
            }
            let secret = match &entry.config.secret {
                Some(name) => match self.secrets.resolve(name) {
                    Some(secret) => Some(secret),
                    None => {
                        missing = true;
                        None
                    }
                },
                None => None,
            };
            if missing {
                entry
                    .status
                    .set(State::Registered, Some(SECRET_MISSING), Listing::default());
                continue;
            }
            let Some(adapter) = &entry.adapter else {
                entry
                    .status
                    .set(State::Failing, Some(INVALID_CONFIG), Listing::default());
                continue;
            };
            match adapter.verify(&entry.config.contributes, secret.as_ref()) {
                Ok(listing) => entry.status.set(State::Ready, None, listing),
                Err(failure) => {
                    entry
                        .status
                        .set(State::Failing, Some(failure.reason()), Listing::default());
                }
            }
        }
    }

    /// The config of the provider `name` that is not Retired, when the registry holds one.
    pub fn config(&self, name: &str) -> Option<ProviderConfig> {
        self.entries
            .iter()
            .find(|entry| entry.config.name == name && entry.status.state != State::Retired)
            .map(|entry| entry.config.clone())
    }

    /// The secret named `name`, through the registry's secret source.
    pub fn resolve(&self, name: &str) -> Option<Secret> {
        self.secrets.resolve(name)
    }

    /// The HTTP client the registry calls providers through.
    pub fn http(&self) -> Arc<dyn HttpClient> {
        Arc::clone(&self.http)
    }

    /// Every provider held, the configured ones in the config's order, then the Retired ones.
    pub fn statuses(&self) -> Vec<ProviderStatus> {
        self.entries
            .iter()
            .map(|entry| entry.status.clone())
            .collect()
    }
}
