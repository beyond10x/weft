//! The Claude adapter (`story:provider-claude-adapter`): `contributes: [credentials]`,
//! `[offerings]` or both; `machines` is refused by name at parse.
//!
//! - `credentials`: each entry of `settings.members` (`{secret, model, cap}` or `{secret, models,
//!   cap}`) is a member of the credential pool for each model it names: with `model` one member
//!   named by its secret, with `models` (a non-empty list) one member per model, named
//!   `<secret>.<model>` (`story:claude-provider-via-cli`). A member may name an account instead of
//!   a secret (`{account, models, cap}`, `story:claude-member-secrets`): its secret is
//!   `claude-<account>`, which the control host makes, with no value and `managed_by` the provider,
//!   when the platform has none of that name; the account is a DNS label of at most
//!   [`ACCOUNT_MAX`] characters. Its state follows its own secret only
//!   (the registry, [`super::Registry::refresh`]); no call checks a member's credential. The model
//!   gateway calls a member by running the Claude Code CLI, `settings.cli`.
//! - `offerings`: the hosted API's models, each a `model_endpoint` offering the gateway may route
//!   to. The check is `GET <base_url>/v1/models` with the provider's own secret as the header
//!   `x-api-key` and the header `anthropic-version` ([`API_VERSION`]); a `401` or `403` is
//!   [`Failure::CredentialRefused`]. Each entry of the answer's `data` is one offering: `id` as its
//!   id, `display_name` as its name.
//!
//! Settings: `base_url` (default [`DEFAULT_BASE_URL`]; tests point it at a stub on loopback),
//! `cli` (the Claude Code CLI the model gateway runs for a member, default [`DEFAULT_CLI`], looked
//! up on the gateway's `PATH`) and `members` (required with `credentials`, refused without). A
//! member's secret is a name, never a value, and is unique in the entry.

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

/// The Claude Code CLI the model gateway runs when `settings.cli` names none: `claude` on its
/// `PATH`.
pub const DEFAULT_CLI: &str = "claude";

/// The settings of a Claude entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    /// Where the calls go.
    pub base_url: String,
    /// The Claude Code CLI the model gateway runs for a member.
    pub cli: String,
    /// The members of `credentials`, in the config's order, one per model a member names.
    pub members: Vec<MemberConfig>,
}

impl Settings {
    /// The settings of entry `entry` from `settings`, for an entry contributing `contributes`.
    ///
    /// # Errors
    ///
    /// A key other than `base_url`, `cli` and `members`; a `base_url` that is not an `http://` or
    /// `https://` URL; a `cli` that is not a non-empty string; `members` missing or empty with
    /// `credentials`, or given without it; a member that is not an object of either a non-empty
    /// `secret` or an `account` ([`is_account_label`]), either a non-empty `model` or a non-empty
    /// list `models` of distinct non-empty models, and a positive `cap`, has another key, or names a
    /// secret an earlier member names.
    pub fn read(
        entry: usize,
        settings: &Map<String, Value>,
        contributes: &[Contribution],
    ) -> Result<Self, ConfigError> {
        let mut base_url = DEFAULT_BASE_URL.to_owned();
        let mut cli = DEFAULT_CLI.to_owned();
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
                "cli" => {
                    cli = value
                        .as_str()
                        .filter(|path| !path.is_empty())
                        .ok_or_else(|| {
                            ConfigError::field(
                                entry,
                                "settings.cli",
                                "a non-empty string: the Claude Code CLI",
                            )
                        })?
                        .to_owned();
                }
                "members" => members = Some(read_members(entry, value)?),
                other => {
                    return Err(ConfigError::field(
                        entry,
                        format!("settings.{other}"),
                        "not a setting of claude (base_url, cli, members)",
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
        Ok(Self {
            base_url,
            cli,
            members,
        })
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
                "an object of secret, model (or models) and cap",
            )
        })?;
        if let Some(key) = object
            .keys()
            .find(|key| !["secret", "account", "model", "models", "cap"].contains(&key.as_str()))
        {
            return Err(ConfigError::field(
                entry,
                field(key),
                "not a field of a member (secret, account, model, models, cap)",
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
        let (secret, account) = secret_of(entry, at, object)?;
        // `model`: one member named by its secret; `models`: one member per model, named
        // `<secret>.<model>`.
        let served: Vec<(String, String)> = match (object.get("model"), object.get("models")) {
            (Some(_), Some(_)) => {
                return Err(ConfigError::field(
                    entry,
                    field("models"),
                    "either model or models, not both",
                ));
            }
            (_, Some(models)) => {
                let models = models
                    .as_array()
                    .filter(|models| !models.is_empty())
                    .ok_or_else(|| {
                        ConfigError::field(entry, field("models"), "a non-empty list of models")
                    })?;
                let mut seen = HashSet::new();
                let mut served = Vec::with_capacity(models.len());
                for (index, model) in models.iter().enumerate() {
                    let model = model
                        .as_str()
                        .filter(|model| !model.is_empty())
                        .ok_or_else(|| {
                            ConfigError::field(
                                entry,
                                field(&format!("models[{index}]")),
                                "a non-empty string",
                            )
                        })?;
                    if !seen.insert(model) {
                        return Err(ConfigError::field(
                            entry,
                            field(&format!("models[{index}]")),
                            format!("`{model}` is named twice"),
                        ));
                    }
                    served.push((format!("{secret}.{model}"), model.to_owned()));
                }
                served
            }
            (_, None) => vec![(secret.clone(), text("model")?)],
        };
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
        for (member_id, model) in served {
            members.push(MemberConfig {
                member_id,
                secret: secret.clone(),
                model,
                cap,
                account: account.clone(),
            });
        }
    }
    Ok(members)
}

/// The longest account label: its secret `claude-<label>` is a secret name of at most 63
/// characters.
pub const ACCOUNT_MAX: usize = 63 - ACCOUNT_PREFIX.len();

/// The prefix of the secret of a member named by account.
pub const ACCOUNT_PREFIX: &str = "claude-";

/// The secret a member names, and its account when it names one (`story:claude-member-secrets`):
/// `secret`, or `account` as the secret `claude-<account>`; exactly one of the two.
fn secret_of(
    entry: usize,
    at: usize,
    object: &Map<String, Value>,
) -> Result<(String, Option<String>), ConfigError> {
    let field = |name: &str| format!("settings.members[{at}].{name}");
    match (object.get("secret"), object.get("account")) {
        (Some(_), Some(_)) => Err(ConfigError::field(
            entry,
            field("account"),
            "either secret or account, not both",
        )),
        (None, None) => Err(ConfigError::field(
            entry,
            field("secret"),
            "required: either secret or account, a non-empty string",
        )),
        (Some(secret), None) => secret
            .as_str()
            .filter(|secret| !secret.is_empty())
            .map(|secret| (secret.to_owned(), None))
            .ok_or_else(|| {
                ConfigError::field(entry, field("secret"), "required, a non-empty string")
            }),
        (None, Some(account)) => {
            let label = account
                .as_str()
                .filter(|label| is_account_label(label))
                .ok_or_else(|| {
                    ConfigError::field(
                        entry,
                        field("account"),
                        format!("a DNS label of 1 to {ACCOUNT_MAX} characters (a-z, 0-9, - inside): its secret is {ACCOUNT_PREFIX}<account>"),
                    )
                })?;
            Ok((format!("{ACCOUNT_PREFIX}{label}"), Some(label.to_owned())))
        }
    }
}

/// Whether `label` is a DNS label short enough for the secret `claude-<label>`: 1 to
/// [`ACCOUNT_MAX`] of `a-z`, `0-9` and `-`, with no `-` at either end.
pub fn is_account_label(label: &str) -> bool {
    (1..=ACCOUNT_MAX).contains(&label.len())
        && label
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
        && !label.starts_with('-')
        && !label.ends_with('-')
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
                    price: None,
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
