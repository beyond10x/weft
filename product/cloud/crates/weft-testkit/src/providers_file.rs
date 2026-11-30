//! The providers file of the control host (`weft --providers <file>`, `docs/provider-registry.md`),
//! as the credential pool and the model gateway read it with `--providers <file>`: for each
//! provider its id, its adapter, what it contributes, its endpoint and, for claude, the Claude Code
//! CLI the gateway runs. The file is parsed by the control host's own parser
//! ([`weft_platform::providers::parse_config`]), so a file the control host refuses is refused here
//! too, with the same message. Secrets are names in that file; none is read, and no value is in it.
//!
//! A provider's id is the entry's `name`: the registry has no other identity yet (cloudspec's
//! `weft.providers.Provider` has a `provider_id`, which the file does not carry). Its endpoint is
//! the base URL the adapter calls: claude's `settings.base_url` (default `https://api.anthropic.com`),
//! Runpod's `settings.base_url` (default its GraphQL URL). Claude's CLI is `settings.cli` (default
//! `claude`, looked up on the gateway's `PATH`). Runpod's `settings.pods` and
//! `settings.scale_down` are the gateway's pod routes (`story:runpod-idle-scale-down`).

use std::io;

use weft_platform::providers::{claude, parse_config, runpod, Contribution};

/// One provider of the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Provider {
    /// The provider's id: the entry's `name`.
    pub provider_id: String,
    /// The adapter that calls it, such as `claude`.
    pub adapter: String,
    /// What it contributes.
    pub contributes: Vec<Contribution>,
    /// The base URL its adapter calls.
    pub endpoint: String,
    /// The Claude Code CLI the model gateway runs for its members: claude's `settings.cli`; none
    /// for another adapter.
    pub cli: Option<String>,
    /// The name of the provider's own secret, when the entry names one (never a value).
    pub secret: Option<String>,
    /// The pods the model gateway routes a model to: Runpod's `settings.pods`; none for another
    /// adapter.
    pub pods: Vec<runpod::PodRoute>,
    /// When the gateway stops an idle pod: Runpod's `settings.scale_down`; disabled for another
    /// adapter.
    pub scale_down: runpod::ScaleDown,
}

impl Provider {
    /// Whether it contributes members of the credential pool.
    pub fn contributes_credentials(&self) -> bool {
        self.contributes.contains(&Contribution::Credentials)
    }
}

/// The providers of the file at `path`, in its order.
///
/// # Errors
///
/// A file that does not read, or that the control host's parser refuses (the message names the
/// file, the entry and the field).
pub fn read(path: &str) -> io::Result<Vec<Provider>> {
    let bytes = std::fs::read(path)
        .map_err(|error| io::Error::new(error.kind(), format!("{path}: {error}")))?;
    parse(path, &bytes)
}

/// The providers of `bytes`, the content of the file at `path`, in its order.
///
/// # Errors
///
/// Bytes that are not UTF-8, or that the control host's parser refuses (the message names the
/// file, the entry and the field).
pub fn parse(path: &str, bytes: &[u8]) -> io::Result<Vec<Provider>> {
    let invalid = |message: String| io::Error::new(io::ErrorKind::InvalidData, message);
    let text = std::str::from_utf8(bytes).map_err(|_| invalid(format!("{path}: not UTF-8")))?;
    let configs = parse_config(text).map_err(|error| invalid(format!("{path}: {error}")))?;
    Ok(configs
        .into_iter()
        .map(|config| {
            // The parser checked the settings, so each read passes; the defaults are never used.
            let (endpoint, cli, pods, scale_down) = match config.adapter.as_str() {
                claude::ADAPTER => {
                    let (endpoint, cli) =
                        match claude::Settings::read(0, &config.settings, &config.contributes) {
                            Ok(settings) => (settings.base_url, settings.cli),
                            Err(_) => (
                                claude::DEFAULT_BASE_URL.to_string(),
                                claude::DEFAULT_CLI.to_string(),
                            ),
                        };
                    (
                        endpoint,
                        Some(cli),
                        Vec::new(),
                        runpod::ScaleDown::default(),
                    )
                }
                _ => {
                    let settings = runpod::Settings::read(0, &config.settings).unwrap_or_default();
                    (settings.base_url, None, settings.pods, settings.scale_down)
                }
            };
            Provider {
                provider_id: config.name,
                adapter: config.adapter,
                contributes: config.contributes,
                endpoint,
                cli,
                secret: config.secret,
                pods,
                scale_down,
            }
        })
        .collect())
}
