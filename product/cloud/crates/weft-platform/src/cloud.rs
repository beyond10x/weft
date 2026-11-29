//! The cloud-layer ports of cloudspec's
//! [`docs/platform-ports.md`](https://github.com/beyond10x/cloudspec/blob/2ed72c2866bbd165da2de75250b2bfcb340a96ae/docs/platform-ports.md)
//! that weft serves. One so far: C6 `secret-store` ([`SecretStore`],
//! `story:ports-cloud-secret-store-local`), the backend of `weft.secrets.SecretBackendKind`
//! `ClusterStore`. Its adapter of the placement `local` is
//! [`crate::local::secret_store::ClusterStore`].
//!
//! The model holds references only: a value is written once ([`SecretStore::put`]), read only for
//! a delivery ([`SecretStore::get`]) and never returned by the API, a log line or an event. A
//! value lives in a [`Secret`], which formats as `<redacted>`.

use std::fmt;

pub use crate::providers::Secret;

/// Why the store refused an operation (§ 6 C6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoreRefusal {
    /// The store did not store, return or change the value: `weft.secrets.BackendUnavailable`.
    /// The detail names files and reasons, never a value.
    BackendUnavailable { detail: String },
    /// The value was disabled ([`SecretStore::disable`]) and is not returned.
    ValueDisabled,
    /// This adapter does not serve the operation.
    NotServed { operation: String },
}

impl fmt::Display for StoreRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BackendUnavailable { detail } => write!(f, "backend unavailable: {detail}"),
            Self::ValueDisabled => f.write_str("the value is disabled"),
            Self::NotServed { operation } => write!(f, "{operation} is not served here"),
        }
    }
}

impl std::error::Error for StoreRefusal {}

/// The port `secret-store`: values keyed by `(secret_id, version_id)`, each named by the
/// reference [`SecretStore::put`] answers.
pub trait SecretStore: Send + Sync {
    /// Whether the store answers (`weft.secrets.RegisterSecretBackend`, outcome `unreachable`).
    ///
    /// # Errors
    ///
    /// [`StoreRefusal::BackendUnavailable`] when it does not.
    fn probe(&self) -> Result<(), StoreRefusal>;

    /// Writes `value` once as version `version_id` of secret `secret_id`; answers its reference.
    ///
    /// # Errors
    ///
    /// [`StoreRefusal::BackendUnavailable`] when it was not stored, also when that version holds a
    /// value already (a value is written once).
    fn put(
        &self,
        secret_id: &str,
        version_id: &str,
        value: &Secret,
    ) -> Result<String, StoreRefusal>;

    /// The value `value_ref` names, only for a delivery.
    ///
    /// # Errors
    ///
    /// [`StoreRefusal::ValueDisabled`] for a disabled value, [`StoreRefusal::BackendUnavailable`]
    /// for one the store does not hold or cannot read.
    fn get(&self, value_ref: &str) -> Result<Secret, StoreRefusal>;

    /// Disables the value `value_ref` names: it is not returned again.
    ///
    /// # Errors
    ///
    /// [`StoreRefusal::BackendUnavailable`] for a value the store does not hold.
    fn disable(&self, value_ref: &str) -> Result<(), StoreRefusal>;
}
