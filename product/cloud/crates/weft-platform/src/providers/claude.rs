//! The Claude adapter (`story:provider-claude-adapter`): `contributes: [credentials]`,
//! `[offerings]` or both; `machines` is refused by name at parse.
//!
//! - `credentials`: each entry of `settings.members` (`{secret, model, cap}`) is a member of the
//!   credential pool, named by its secret. Its state follows its own secret only (the registry,
//!   [`super::Registry::refresh`]); no call checks a member's credential.
//! - `offerings`: the hosted API's models, each a `model_endpoint` offering the gateway may route
//!   to. The check is `GET <base_url>/v1/models` with the provider's own secret as the header
//!   `x-api-key` and the header `anthropic-version` ([`API_VERSION`]); a `401` or `403` is
//!   [`Failure::CredentialRefused`]. Each entry of the answer's `data` is one offering: `id` as its
//!   id, `display_name` as its name.
//!
//! Settings: `base_url` (default [`DEFAULT_BASE_URL`]; tests point it at a stub on loopback) and
//! `members` (required with `credentials`, refused without). A member's secret is a name, never a
//! value, and is unique in the entry.

use std::collections::HashSet;
use std::sync::Arc;

use serde_json::{Map, Value};

use super::{
    Adapter, ConfigError, Contribution, Failure, HttpClient, HttpRequest, Listing, MemberConfig,
    Offering, Secret, TransportError, MODEL_ENDPOINT,
};

/// The adapter's name in a config entry.
pub const ADAPTER: &str = "claude";

/// What Claude may contribute.
pub const CONTRIBUTES: [Contribution; 2] = [Contribution::Credentials, Contribution::Offerings];

/// The hosted API.
pub const DEFAULT_BASE_URL: &str = "https://api.anthropic.com";

/// The value of the header `anthropic-version` every call sends.
pub const API_VERSION: &str = "2023-06-01";

/// The path of the check and of the offerings.
pub const MODELS: &str = "/v1/models";

/// The settings of a Claude entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    /// Where the calls go.
    pub base_url: String,
    /// The members of `credentials`, in the config's order.
    pub members: Vec<MemberConfig>,
}

impl Settings {
    /// The settings of entry `entry` from `settings`, for an entry contributing `contributes`.
    ///
    /// # Errors
    ///
    /// A key other than `base_url` and `members`; a `base_url` that is not an `http://` or
    /// `https://` URL; `members` missing or empty with `credentials`, or given without it; a
    /// member that is not an object of a non-empty `secret` and `model` and a positive `cap`, has
    /// another key, or names a secret an earlier member names.
    pub fn read(
        entry: usize,
        settings: &Map<String, Value>,
        contributes: &[Contribution],
    ) -> Result<Self, ConfigError> {
        let mut base_url = DEFAULT_BASE_URL.to_owned();
        let mut members = None;
        for (key, value) in settings {
            match key.as_str() {
                "base_url" => {
                    base_url = value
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
                "members" => members = Some(read_members(entry, value)?),
                other => {
                    return Err(ConfigError::field(
                        entry,
                        format!("settings.{other}"),
                        "not a setting of claude (base_url, members)",
                    ));
                }
            }
        }
        let credentials = contributes.contains(&Contribution::Credentials);
        let members = match (credentials, members) {
            (true, Some(members)) if !members.is_empty() => members,
            (true, _) => {
                return Err(ConfigError::field(
                    entry,
                    "settings.members",
                    "required with credentials: a non-empty list of {secret, model, cap}",
                ));
            }
            (false, Some(_)) => {
                return Err(ConfigError::field(
                    entry,
                    "settings.members",
                    "only with credentials",
                ));
            }
            (false, None) => Vec::new(),
        };
        Ok(Self { base_url, members })
    }
}

fn read_members(entry: usize, value: &Value) -> Result<Vec<MemberConfig>, ConfigError> {
    let list = value.as_array().ok_or_else(|| {
        ConfigError::field(entry, "settings.members", "a list of {secret, model, cap}")
    })?;
    let mut secrets = HashSet::new();
    let mut members = Vec::with_capacity(list.len());
    for (at, member) in list.iter().enumerate() {
        let field = |name: &str| format!("settings.members[{at}].{name}");
        let object = member.as_object().ok_or_else(|| {
            ConfigError::field(
                entry,
                format!("settings.members[{at}]"),
                "an object of secret, model and cap",
            )
        })?;
        if let Some(key) = object
            .keys()
            .find(|key| !["secret", "model", "cap"].contains(&key.as_str()))
        {
            return Err(ConfigError::field(
                entry,
                field(key),
                "not a field of a member (secret, model, cap)",
            ));
        }
        let text = |name: &str| {
            object
                .get(name)
                .and_then(Value::as_str)
                .filter(|text| !text.is_empty())
                .map(str::to_owned)
                .ok_or_else(|| {
                    ConfigError::field(entry, field(name), "required, a non-empty string")
                })
        };
        let secret = text("secret")?;
        let model = text("model")?;
        let cap = object
            .get("cap")
            .and_then(Value::as_u64)
            .filter(|cap| *cap > 0)
            .ok_or_else(|| {
                ConfigError::field(entry, field("cap"), "required, a positive integer")
            })?;
        if !secrets.insert(secret.clone()) {
            return Err(ConfigError::field(
                entry,
                field("secret"),
                format!("`{secret}` is named twice"),
            ));
        }
        members.push(MemberConfig {
            member_id: secret.clone(),
            secret,
            model,
            cap,
        });
    }
    Ok(members)
}

/// The Claude adapter over an HTTP client.
pub struct Claude {
    settings: Settings,
    http: Arc<dyn HttpClient>,
}

impl Claude {
    /// The adapter with `settings`, calling through `http`.
    pub fn new(settings: Settings, http: Arc<dyn HttpClient>) -> Self {
        Self { settings, http }
    }

    /// The hosted models, read with `key`.
    fn models(&self, key: &Secret) -> Result<Vec<Offering>, Failure> {
        let request = HttpRequest {
            method: "GET",
            url: format!("{}{MODELS}", self.settings.base_url.trim_end_matches('/')),
            headers: vec![
                ("x-api-key".to_owned(), key.expose().to_owned()),
                ("anthropic-version".to_owned(), API_VERSION.to_owned()),
            ],
            body: Vec::new(),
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
        body["data"]
            .as_array()
            .ok_or(Failure::UnexpectedAnswer)?
            .iter()
            .map(|model| {
                let id = model["id"].as_str().ok_or(Failure::UnexpectedAnswer)?;
                Ok(Offering {
                    contract: MODEL_ENDPOINT,
                    id: id.to_owned(),
                    name: model["display_name"].as_str().unwrap_or(id).to_owned(),
                })
            })
            .collect()
    }
}

impl Adapter for Claude {
    fn verify(
        &self,
        contributes: &[Contribution],
        secret: Option<&Secret>,
    ) -> Result<Listing, Failure> {
        let mut listing = Listing::default();
        if contributes.contains(&Contribution::Offerings) {
            // The registry builds a Claude adapter with offerings only for a config that names
            // the hosted API's key.
            let key = secret.ok_or(Failure::CredentialRefused)?;
            listing.offerings = self.models(key)?;
        }
        Ok(listing)
    }
}
