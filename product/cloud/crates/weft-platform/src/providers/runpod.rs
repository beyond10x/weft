//! The Runpod adapter: the first provider of the registry, `contributes: [machines, offerings]`.
//!
//! It models only what the registry needs, as three queries of Runpod's GraphQL API, each a
//! `POST` of `{"query": …}` to the base URL with the key as `Authorization: Bearer <key>`:
//!
//! - the check, [`CHECK`]: `myself { id }`; a `401` or `403` (or an error that says
//!   `unauthorized`) is [`Failure::CredentialRefused`];
//! - machines, [`GPU_TYPES`]: each GPU type as a [`MachineType`] (its id as the device kind,
//!   `maxGpuCount` as the count, `memoryInGb` as the memory);
//! - offerings, [`ENDPOINTS`]: each serverless endpoint of the account as an [`Offering`] of
//!   `model_endpoint`.
//!
//! The one setting is `base_url` (default [`DEFAULT_BASE_URL`]); tests point it at a stub on
//! loopback. The adapter is called only once the provider's secret resolved.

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

/// The settings of a Runpod entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    /// Where the queries go.
    pub base_url: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            base_url: DEFAULT_BASE_URL.to_owned(),
        }
    }
}

impl Settings {
    /// The settings of entry `entry` from `settings`.
    ///
    /// # Errors
    ///
    /// A key other than `base_url`, or a `base_url` that is not an `http://` or `https://` URL.
    pub fn read(entry: usize, settings: &Map<String, Value>) -> Result<Self, ConfigError> {
        let mut read = Self::default();
        for (key, value) in settings {
            match key.as_str() {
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
                        "not a setting of runpod (base_url)",
                    ));
                }
            }
        }
        Ok(read)
    }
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
                    count: gpu["maxGpuCount"]
                        .as_u64()
                        .ok_or(Failure::UnexpectedAnswer)?,
                    memory_gb: gpu["memoryInGb"]
                        .as_u64()
                        .ok_or(Failure::UnexpectedAnswer)?,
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
