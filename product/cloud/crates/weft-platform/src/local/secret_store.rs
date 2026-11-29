//! `ClusterStore`, the adapter of the port `secret-store` ([`crate::cloud::SecretStore`]) on the
//! placement `local` (cloudspec's `docs/platform-ports.md` § 8): an encrypted file in a directory
//! of the control host's state, its key in a file of mode 0600 beside it.
//!
//! - `secrets.key`: 32 random bytes from the operating system, written once with mode 0600. A key
//!   file of a wider mode, or of another length, is refused: the store then answers nothing.
//! - `secrets.store`: one JSON document, format [`FORMAT`], mode 0600, rewritten whole through a
//!   temporary file and a rename. Each entry holds a version's `secret_id` and `version_id`, its
//!   state (`Enabled`, `Disabled`) and its value sealed with ChaCha20-Poly1305 (`ring`) under a
//!   random 96-bit nonce, the pair `<secret_id>/<version_id>` as associated data, so an entry
//!   moved to another version does not open. No value is in the file in clear.
//! - A value's reference is `cluster-store:<secret_id>:<version_id>`; it names no value.
//!
//! The directory is created with mode 0700 when absent. Every error names a file and a reason,
//! never a value.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, CHACHA20_POLY1305, NONCE_LEN};
use ring::rand::{SecureRandom, SystemRandom};
use serde_json::{json, Value};

use crate::cloud::{Secret, SecretStore, StoreRefusal};

/// The format word of the store file.
pub const FORMAT: &str = "weft-cluster-store/1";

/// The file name of the key.
pub const KEY_FILE: &str = "secrets.key";

/// The file name of the store.
pub const STORE_FILE: &str = "secrets.store";

/// The prefix of every reference this store answers.
pub const REF_PREFIX: &str = "cluster-store:";

const KEY_LEN: usize = 32;

/// The encrypted file store of one control host.
pub struct ClusterStore {
    dir: PathBuf,
    key: LessSafeKey,
    random: SystemRandom,
    /// Held while the store file is read and rewritten.
    file: Mutex<()>,
}

fn unavailable(detail: impl Into<String>) -> StoreRefusal {
    StoreRefusal::BackendUnavailable {
        detail: detail.into(),
    }
}

impl ClusterStore {
    /// The store in `dir`: its key read, or made when the directory holds none.
    ///
    /// # Errors
    ///
    /// A directory that cannot be made, a key file that cannot be read or written, of a mode wider
    /// than 0600 or of another length than 32 bytes.
    pub fn open(dir: &Path) -> Result<Self, StoreRefusal> {
        if !dir.is_dir() {
            fs::create_dir_all(dir)
                .and_then(|()| fs::set_permissions(dir, fs::Permissions::from_mode(0o700)))
                .map_err(|error| unavailable(format!("{}: {error}", dir.display())))?;
        }
        let random = SystemRandom::new();
        let key_path = dir.join(KEY_FILE);
        let bytes = if key_path.exists() {
            let mode = fs::metadata(&key_path)
                .map_err(|error| unavailable(format!("{}: {error}", key_path.display())))?
                .permissions()
                .mode()
                & 0o777;
            if mode != 0o600 {
                return Err(unavailable(format!(
                    "{}: mode {mode:o}, not 600",
                    key_path.display()
                )));
            }
            fs::read(&key_path)
                .map_err(|error| unavailable(format!("{}: {error}", key_path.display())))?
        } else {
            let mut bytes = vec![0; KEY_LEN];
            random
                .fill(&mut bytes)
                .map_err(|_| unavailable("the operating system gave no random bytes"))?;
            OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&key_path)
                .and_then(|mut file| file.write_all(&bytes).and_then(|()| file.sync_all()))
                .map_err(|error| unavailable(format!("{}: {error}", key_path.display())))?;
            bytes
        };
        if bytes.len() != KEY_LEN {
            return Err(unavailable(format!(
                "{}: {} bytes, not {KEY_LEN}",
                key_path.display(),
                bytes.len()
            )));
        }
        let key = UnboundKey::new(&CHACHA20_POLY1305, &bytes)
            .map(LessSafeKey::new)
            .map_err(|_| unavailable(format!("{}: not a key", key_path.display())))?;
        Ok(Self {
            dir: dir.to_path_buf(),
            key,
            random,
            file: Mutex::new(()),
        })
    }

    /// The path of the store file.
    pub fn store_path(&self) -> PathBuf {
        self.dir.join(STORE_FILE)
    }

    /// The reference of version `version_id` of secret `secret_id`.
    pub fn value_ref(secret_id: &str, version_id: &str) -> String {
        format!("{REF_PREFIX}{secret_id}:{version_id}")
    }

    fn entries(&self) -> Result<Vec<Value>, StoreRefusal> {
        let path = self.store_path();
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(unavailable(format!("{}: {error}", path.display()))),
        };
        let document: Value = serde_json::from_str(&text)
            .map_err(|_| unavailable(format!("{}: not JSON", path.display())))?;
        if document["format"] != json!(FORMAT) {
            return Err(unavailable(format!("{}: not {FORMAT}", path.display())));
        }
        Ok(document["entries"].as_array().cloned().unwrap_or_default())
    }

    fn write(&self, entries: Vec<Value>) -> Result<(), StoreRefusal> {
        let path = self.store_path();
        let temporary = self
            .dir
            .join(format!("{STORE_FILE}.tmp.{}", std::process::id()));
        let text = json!({"format": FORMAT, "entries": entries}).to_string();
        let written = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&temporary)
            .and_then(|mut file| {
                file.write_all(text.as_bytes())
                    .and_then(|()| file.sync_all())
            })
            .and_then(|()| fs::rename(&temporary, &path));
        written.map_err(|error| {
            let _ = fs::remove_file(&temporary);
            unavailable(format!("{}: {error}", path.display()))
        })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, ()> {
        self.file
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(text.get(at..at + 2)?, 16).ok())
        .collect()
}

/// The `(secret_id, version_id)` a reference names.
fn parse_ref(value_ref: &str) -> Option<(&str, &str)> {
    value_ref.strip_prefix(REF_PREFIX)?.split_once(':')
}

fn is_entry(entry: &Value, secret_id: &str, version_id: &str) -> bool {
    entry["secret_id"] == json!(secret_id) && entry["version_id"] == json!(version_id)
}

impl SecretStore for ClusterStore {
    fn probe(&self) -> Result<(), StoreRefusal> {
        let _held = self.lock();
        self.entries().map(|_| ())
    }

    fn put(
        &self,
        secret_id: &str,
        version_id: &str,
        value: &Secret,
    ) -> Result<String, StoreRefusal> {
        let _held = self.lock();
        let mut entries = self.entries()?;
        if entries
            .iter()
            .any(|entry| is_entry(entry, secret_id, version_id))
        {
            return Err(unavailable(format!(
                "version {version_id} of secret {secret_id} holds a value already"
            )));
        }
        let mut nonce = [0; NONCE_LEN];
        self.random
            .fill(&mut nonce)
            .map_err(|_| unavailable("the operating system gave no random bytes"))?;
        let mut sealed = value.expose().as_bytes().to_vec();
        let aad = format!("{secret_id}/{version_id}");
        self.key
            .seal_in_place_append_tag(
                Nonce::assume_unique_for_key(nonce),
                Aad::from(aad.as_bytes()),
                &mut sealed,
            )
            .map_err(|_| unavailable("the value could not be sealed"))?;
        entries.push(json!({
            "secret_id": secret_id,
            "version_id": version_id,
            "state": "Enabled",
            "nonce": hex(&nonce),
            "sealed": hex(&sealed),
        }));
        self.write(entries)?;
        Ok(Self::value_ref(secret_id, version_id))
    }

    fn get(&self, value_ref: &str) -> Result<Secret, StoreRefusal> {
        let (secret_id, version_id) =
            parse_ref(value_ref).ok_or_else(|| unavailable("not a reference of this store"))?;
        let _held = self.lock();
        let entries = self.entries()?;
        let entry = entries
            .iter()
            .find(|entry| is_entry(entry, secret_id, version_id))
            .ok_or_else(|| unavailable(format!("no value for {value_ref}")))?;
        if entry["state"] != json!("Enabled") {
            return Err(StoreRefusal::ValueDisabled);
        }
        let unreadable = || unavailable(format!("the entry of {value_ref} does not open"));
        let nonce: [u8; NONCE_LEN] = entry["nonce"]
            .as_str()
            .and_then(unhex)
            .and_then(|bytes| bytes.try_into().ok())
            .ok_or_else(unreadable)?;
        let mut sealed = entry["sealed"]
            .as_str()
            .and_then(unhex)
            .ok_or_else(unreadable)?;
        let aad = format!("{secret_id}/{version_id}");
        let plain = self
            .key
            .open_in_place(
                Nonce::assume_unique_for_key(nonce),
                Aad::from(aad.as_bytes()),
                &mut sealed,
            )
            .map_err(|_| unreadable())?;
        let text = std::str::from_utf8(plain).map_err(|_| unreadable())?;
        Ok(Secret::new(text.to_owned()))
    }

    fn disable(&self, value_ref: &str) -> Result<(), StoreRefusal> {
        let (secret_id, version_id) =
            parse_ref(value_ref).ok_or_else(|| unavailable("not a reference of this store"))?;
        let _held = self.lock();
        let mut entries = self.entries()?;
        let entry = entries
            .iter_mut()
            .find(|entry| is_entry(entry, secret_id, version_id))
            .ok_or_else(|| unavailable(format!("no value for {value_ref}")))?;
        entry["state"] = json!("Disabled");
        self.write(entries)
    }
}
