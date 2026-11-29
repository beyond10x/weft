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

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use serde_json::json;
use weft_platform::providers::{
    parse_config, HttpClient, ProviderConfig, ProviderStatus, Registry, SecretSource,
};
use weft_server::http::{self, Request, Response};

/// The path of the route.
pub const PATH: &str = "/weft/providers";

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
}

fn parse(file: &Path, bytes: &[u8]) -> Result<Vec<ProviderConfig>, String> {
    let text = std::str::from_utf8(bytes)
        .map_err(|_| format!("--providers {}: not UTF-8", file.display()))?;
    parse_config(text).map_err(|error| format!("--providers {}: {error}", file.display()))
}
