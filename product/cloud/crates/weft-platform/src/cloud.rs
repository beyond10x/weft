//! The cloud-layer ports of cloudspec's
//! [`docs/platform-ports.md`](https://github.com/beyond10x/cloudspec/blob/2ed72c2866bbd165da2de75250b2bfcb340a96ae/docs/platform-ports.md)
//! that weft serves. Two so far:
//!
//! - C6 `secret-store` ([`SecretStore`], `story:ports-cloud-secret-store-local`), the backend of
//!   `weft.secrets.SecretBackendKind` `ClusterStore`. Its adapter of the placement `local` is
//!   [`crate::local::secret_store::ClusterStore`]. The model holds references only: a value is
//!   written once ([`SecretStore::put`]), read only for a delivery ([`SecretStore::get`]) and
//!   never returned by the API, a log line or an event. A value lives in a [`Secret`], which
//!   formats as `<redacted>`.
//! - C5 `objects` ([`Objects`], `story:ports-cloud-objects-local`): the buckets of
//!   `weft.resources.Bucket`, keyed by `bucket_id`, and the artifact store ([`ArtifactStore`]), a
//!   bucket of weft's own keyed by digest. Its adapter of the placement `local` is
//!   [`crate::local::objects::LocalObjects`], a directory of the control host.

use std::fmt;
use std::sync::Arc;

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

/// Why the port `objects` refused an operation (§ 6 C5, and the shared refusals of § 3.4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ObjectsRefusal {
    /// The bucket holds objects: [`Objects::delete_bucket`] removes an empty bucket only.
    NotEmpty,
    /// The place holds a bucket of that identity it did not make for weft.
    NameTaken,
    /// No bucket of that identity, or no object of that key in it.
    NotFound,
    /// The place has no room for the bucket or the object.
    QuotaExceeded { detail: String },
    /// This placement's adapter does not serve the operation.
    NotServed { operation: String },
    /// The place did not answer; transient, the step tries again on its next tick.
    Unavailable { detail: String },
    /// The input breaks a bound the place states (a bucket identity or key it cannot hold, an
    /// artifact whose bytes are not its digest's).
    Invalid { field: String, reason: String },
}

impl fmt::Display for ObjectsRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotEmpty => f.write_str("the bucket holds objects"),
            Self::NameTaken => f.write_str("the bucket's name is taken"),
            Self::NotFound => f.write_str("not found"),
            Self::QuotaExceeded { detail } => write!(f, "quota exceeded: {detail}"),
            Self::NotServed { operation } => write!(f, "{operation} is not served here"),
            Self::Unavailable { detail } => write!(f, "unavailable: {detail}"),
            Self::Invalid { field, reason } => write!(f, "invalid {field}: {reason}"),
        }
    }
}

impl std::error::Error for ObjectsRefusal {}

/// What a [`Objects::put`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Put {
    /// The bytes were written under the key.
    Stored,
    /// The key held an object already: nothing was written (§ 3.1, a repeat with the same key
    /// changes nothing).
    Existing,
}

/// The port `objects`: buckets keyed by `bucket_id`, their objects keyed by `(bucket_id, key)`.
/// Every operation is keyed (§ 3.1): a repeat answers the first outcome and changes nothing.
pub trait Objects: Send + Sync {
    /// Makes the bucket `bucket_id`; a bucket of that identity made before answers `Ok` again.
    ///
    /// # Errors
    ///
    /// [`ObjectsRefusal::NameTaken`], [`ObjectsRefusal::QuotaExceeded`],
    /// [`ObjectsRefusal::Invalid`] for an identity the place cannot hold,
    /// [`ObjectsRefusal::Unavailable`].
    fn create_bucket(&self, bucket_id: &str) -> Result<(), ObjectsRefusal>;

    /// Removes the empty bucket `bucket_id`.
    ///
    /// # Errors
    ///
    /// [`ObjectsRefusal::NotEmpty`] while it holds an object, [`ObjectsRefusal::NotFound`] for no
    /// such bucket, [`ObjectsRefusal::Unavailable`].
    fn delete_bucket(&self, bucket_id: &str) -> Result<(), ObjectsRefusal>;

    /// Whether the bucket `bucket_id` holds no object.
    ///
    /// # Errors
    ///
    /// [`ObjectsRefusal::NotFound`] for no such bucket, [`ObjectsRefusal::Unavailable`].
    fn is_empty(&self, bucket_id: &str) -> Result<bool, ObjectsRefusal>;

    /// Writes `bytes` under `key` in the bucket `bucket_id`, once: a key that holds an object
    /// already answers [`Put::Existing`] and writes nothing.
    ///
    /// # Errors
    ///
    /// [`ObjectsRefusal::NotFound`] for no such bucket, [`ObjectsRefusal::Invalid`] for a key the
    /// place cannot hold, [`ObjectsRefusal::QuotaExceeded`], [`ObjectsRefusal::Unavailable`].
    fn put(&self, bucket_id: &str, key: &str, bytes: &[u8]) -> Result<Put, ObjectsRefusal>;

    /// The bytes under `key` in the bucket `bucket_id`.
    ///
    /// # Errors
    ///
    /// [`ObjectsRefusal::NotFound`] for no such bucket or key, [`ObjectsRefusal::Unavailable`].
    fn get(&self, bucket_id: &str, key: &str) -> Result<Vec<u8>, ObjectsRefusal>;

    /// The keys of the bucket `bucket_id` that start with `prefix`, sorted.
    ///
    /// # Errors
    ///
    /// [`ObjectsRefusal::NotFound`] for no such bucket, [`ObjectsRefusal::Unavailable`].
    fn list(&self, bucket_id: &str, prefix: &str) -> Result<Vec<String>, ObjectsRefusal>;
}

/// The identity of the artifact store's bucket: weft's own, no `weft.resources.Bucket` (whose
/// identities are UUIDs, so none is this word).
pub const ARTIFACT_BUCKET: &str = "weft-artifacts";

/// The artifact store: a bucket of weft's own in the port `objects`, keyed by digest
/// (`sha256:<64 lower-case hex digits>`, the form of `weft.shared.ArtifactDigest` weft writes).
/// A digest is written once: the bytes of a `put` are checked against their digest, and a `put`
/// of a digest the store holds is a no-op that answers [`Put::Existing`].
#[derive(Clone)]
pub struct ArtifactStore {
    objects: Arc<dyn Objects>,
}

impl ArtifactStore {
    /// The artifact store in `objects`, its bucket made when absent.
    ///
    /// # Errors
    ///
    /// What [`Objects::create_bucket`] refuses.
    pub fn open(objects: Arc<dyn Objects>) -> Result<Self, ObjectsRefusal> {
        objects.create_bucket(ARTIFACT_BUCKET)?;
        Ok(Self { objects })
    }

    /// Writes the artifact `bytes` under `digest`: [`Put::Stored`] the first time,
    /// [`Put::Existing`] for a digest the store holds, which writes nothing.
    ///
    /// # Errors
    ///
    /// [`ObjectsRefusal::Invalid`] on field `digest` for a digest not of the form above or one
    /// the bytes do not have; what [`Objects::put`] refuses.
    pub fn put(&self, digest: &str, bytes: &[u8]) -> Result<Put, ObjectsRefusal> {
        let hex = digest
            .strip_prefix("sha256:")
            .filter(|hex| {
                hex.len() == 64
                    && hex
                        .bytes()
                        .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
            })
            .ok_or_else(|| ObjectsRefusal::Invalid {
                field: "digest".to_owned(),
                reason: "not sha256: and 64 lower-case hex digits".to_owned(),
            })?;
        if sha256_hex(bytes) != hex {
            return Err(ObjectsRefusal::Invalid {
                field: "digest".to_owned(),
                reason: "the bytes have another digest".to_owned(),
            });
        }
        self.objects.put(ARTIFACT_BUCKET, digest, bytes)
    }

    /// The bytes of the artifact `digest`.
    ///
    /// # Errors
    ///
    /// What [`Objects::get`] refuses: [`ObjectsRefusal::NotFound`] for a digest not stored.
    pub fn get(&self, digest: &str) -> Result<Vec<u8>, ObjectsRefusal> {
        self.objects.get(ARTIFACT_BUCKET, digest)
    }

    /// The digests the store holds, sorted.
    ///
    /// # Errors
    ///
    /// What [`Objects::list`] refuses.
    pub fn list(&self) -> Result<Vec<String>, ObjectsRefusal> {
        self.objects.list(ARTIFACT_BUCKET, "")
    }
}

/// The SHA-256 of `bytes` in lower-case hex.
pub fn sha256_hex(bytes: &[u8]) -> String {
    ring::digest::digest(&ring::digest::SHA256, bytes)
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}
