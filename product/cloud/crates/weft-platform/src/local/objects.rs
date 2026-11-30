//! `LocalObjects`, the adapter of the port `objects` ([`crate::cloud::Objects`]) on the placement
//! `local` (cloudspec's `docs/platform-ports.md` § 8): a directory of the control host.
//!
//! - `buckets/<bucket_id>/`: one directory per bucket. A bucket identity is 1 to 128 characters
//!   of ASCII letters, digits, `-`, `_` and `.`, not starting with `.`.
//! - `buckets/<bucket_id>/<key>`: one file per object, its name the key with every byte other
//!   than an ASCII letter, a digit, `-`, `_` and `.` (and a leading `.`) written `%XX`. A key is
//!   not empty and its file name at most 255 bytes. A file whose name decodes to no key is no
//!   object.
//! - `tmp/`: an object being written. A `put` writes the bytes to a file here, syncs it and links
//!   it to its key: a key is never seen half written, and two writers of one key leave the first
//!   one's bytes (the second answers `Existing`).
//!
//! The directory is created with mode 0700 when absent. Two processes may serve one directory
//! (the control host and an operator's tool): every operation reads the files again. Every
//! refusal of the file system names the path; `ENOSPC` and `EDQUOT` are `QuotaExceeded`. The
//! adapter makes no bucket of a name taken by another (`NameTaken` is never answered here).

use std::fs;
use std::io::{ErrorKind, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::cloud::{Objects, ObjectsRefusal, Put};

/// The directory of the buckets, under the adapter's directory.
pub const BUCKETS_DIR: &str = "buckets";

/// The directory of objects being written, under the adapter's directory.
pub const TMP_DIR: &str = "tmp";

/// The longest bucket identity.
const MAX_BUCKET_ID: usize = 128;

/// The longest file name of an object.
const MAX_FILE_NAME: usize = 255;

/// The objects of one control host in a directory.
pub struct LocalObjects {
    dir: PathBuf,
}

/// The refusal for what the file system answered on `path`.
fn refusal(path: &Path, error: &std::io::Error) -> ObjectsRefusal {
    let detail = format!("{}: {error}", path.display());
    match error.raw_os_error() {
        Some(libc::ENOSPC | libc::EDQUOT) => ObjectsRefusal::QuotaExceeded { detail },
        _ => ObjectsRefusal::Unavailable { detail },
    }
}

fn invalid(field: &str, reason: &str) -> ObjectsRefusal {
    ObjectsRefusal::Invalid {
        field: field.to_owned(),
        reason: reason.to_owned(),
    }
}

/// Whether `byte` stands for itself in a file name of this adapter.
fn plain(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.')
}

/// The file name of `key`.
fn encode(key: &str) -> String {
    let mut name = String::with_capacity(key.len());
    for (index, byte) in key.bytes().enumerate() {
        if plain(byte) && !(index == 0 && byte == b'.') {
            name.push(char::from(byte));
        } else {
            name.push_str(&format!("%{byte:02X}"));
        }
    }
    name
}

/// The key of the file name `name`; `None` for a name this adapter does not write.
fn decode(name: &str) -> Option<String> {
    let bytes = name.as_bytes();
    let mut key = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let byte = bytes[index];
        if byte == b'%' {
            let hex = std::str::from_utf8(bytes.get(index + 1..index + 3)?).ok()?;
            key.push(u8::from_str_radix(hex, 16).ok()?);
            index += 3;
        } else if plain(byte) && !(index == 0 && byte == b'.') {
            key.push(byte);
            index += 1;
        } else {
            return None;
        }
    }
    let key = String::from_utf8(key).ok()?;
    (!key.is_empty() && encode(&key) == name).then_some(key)
}

impl LocalObjects {
    /// The adapter in `dir`, made with mode 0700 when absent, with its `buckets/` and `tmp/`.
    ///
    /// # Errors
    ///
    /// [`ObjectsRefusal::Unavailable`] (or `QuotaExceeded`) for a directory that cannot be made.
    pub fn open(dir: &Path) -> Result<Self, ObjectsRefusal> {
        if !dir.is_dir() {
            fs::create_dir_all(dir)
                .and_then(|()| fs::set_permissions(dir, fs::Permissions::from_mode(0o700)))
                .map_err(|error| refusal(dir, &error))?;
        }
        for sub in [BUCKETS_DIR, TMP_DIR] {
            let path = dir.join(sub);
            fs::create_dir_all(&path).map_err(|error| refusal(&path, &error))?;
        }
        Ok(Self {
            dir: dir.to_path_buf(),
        })
    }

    /// The directory of the bucket `bucket_id`.
    ///
    /// # Errors
    ///
    /// [`ObjectsRefusal::Invalid`] for an identity this adapter cannot hold.
    pub fn bucket_path(&self, bucket_id: &str) -> Result<PathBuf, ObjectsRefusal> {
        let admitted = !bucket_id.is_empty()
            && bucket_id.len() <= MAX_BUCKET_ID
            && !bucket_id.starts_with('.')
            && bucket_id.bytes().all(plain);
        if !admitted {
            return Err(invalid(
                "bucket_id",
                "not 1 to 128 ASCII letters, digits, '-', '_' and '.', not starting with '.'",
            ));
        }
        Ok(self.dir.join(BUCKETS_DIR).join(bucket_id))
    }

    /// The file of the object `key` in the bucket `bucket_id`, whether or not it exists.
    ///
    /// # Errors
    ///
    /// [`ObjectsRefusal::Invalid`] for a bucket identity or key this adapter cannot hold.
    pub fn object_path(&self, bucket_id: &str, key: &str) -> Result<PathBuf, ObjectsRefusal> {
        let bucket = self.bucket_path(bucket_id)?;
        if key.is_empty() {
            return Err(invalid("key", "empty"));
        }
        let name = encode(key);
        if name.len() > MAX_FILE_NAME {
            return Err(invalid("key", "its file name is longer than 255 bytes"));
        }
        Ok(bucket.join(name))
    }

    /// The directory of the bucket `bucket_id`, which exists.
    fn existing_bucket(&self, bucket_id: &str) -> Result<PathBuf, ObjectsRefusal> {
        let path = self.bucket_path(bucket_id)?;
        match fs::metadata(&path) {
            Ok(meta) if meta.is_dir() => Ok(path),
            Ok(_) => Err(ObjectsRefusal::NotFound),
            Err(error) if error.kind() == ErrorKind::NotFound => Err(ObjectsRefusal::NotFound),
            Err(error) => Err(refusal(&path, &error)),
        }
    }

    /// The keys of the objects in the bucket directory `path`.
    fn keys(path: &Path) -> Result<Vec<String>, ObjectsRefusal> {
        let entries = match fs::read_dir(path) {
            Ok(entries) => entries,
            Err(error) if error.kind() == ErrorKind::NotFound => {
                return Err(ObjectsRefusal::NotFound)
            }
            Err(error) => return Err(refusal(path, &error)),
        };
        let mut keys = Vec::new();
        for entry in entries {
            let entry = entry.map_err(|error| refusal(path, &error))?;
            if let Some(key) = entry.file_name().to_str().and_then(decode) {
                keys.push(key);
            }
        }
        keys.sort();
        Ok(keys)
    }

    /// A new file name under `tmp/`.
    fn tmp_path(&self) -> PathBuf {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.as_nanos());
        self.dir.join(TMP_DIR).join(format!(
            "{}-{}-{nanos}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::SeqCst)
        ))
    }
}

impl Objects for LocalObjects {
    fn create_bucket(&self, bucket_id: &str) -> Result<(), ObjectsRefusal> {
        let path = self.bucket_path(bucket_id)?;
        match fs::create_dir(&path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == ErrorKind::AlreadyExists && path.is_dir() => Ok(()),
            Err(error) => Err(refusal(&path, &error)),
        }
    }

    fn delete_bucket(&self, bucket_id: &str) -> Result<(), ObjectsRefusal> {
        let path = self.existing_bucket(bucket_id)?;
        if fs::read_dir(&path)
            .map_err(|error| refusal(&path, &error))?
            .next()
            .is_some()
        {
            return Err(ObjectsRefusal::NotEmpty);
        }
        match fs::remove_dir(&path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == ErrorKind::NotFound => Err(ObjectsRefusal::NotFound),
            Err(error) if error.kind() == ErrorKind::DirectoryNotEmpty => {
                Err(ObjectsRefusal::NotEmpty)
            }
            Err(error) => Err(refusal(&path, &error)),
        }
    }

    fn is_empty(&self, bucket_id: &str) -> Result<bool, ObjectsRefusal> {
        let path = self.existing_bucket(bucket_id)?;
        Ok(fs::read_dir(&path)
            .map_err(|error| refusal(&path, &error))?
            .next()
            .is_none())
    }

    fn put(&self, bucket_id: &str, key: &str, bytes: &[u8]) -> Result<Put, ObjectsRefusal> {
        let target = self.object_path(bucket_id, key)?;
        self.existing_bucket(bucket_id)?;
        if target.exists() {
            return Ok(Put::Existing);
        }
        let tmp = self.tmp_path();
        let written = fs::File::create(&tmp)
            .and_then(|mut file| file.write_all(bytes).and_then(|()| file.sync_all()))
            .map_err(|error| refusal(&tmp, &error));
        let linked = written.and_then(|()| match fs::hard_link(&tmp, &target) {
            Ok(()) => Ok(Put::Stored),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => Ok(Put::Existing),
            Err(error) if error.kind() == ErrorKind::NotFound => Err(ObjectsRefusal::NotFound),
            Err(error) => Err(refusal(&target, &error)),
        });
        let _ = fs::remove_file(&tmp);
        linked
    }

    fn get(&self, bucket_id: &str, key: &str) -> Result<Vec<u8>, ObjectsRefusal> {
        let path = self.object_path(bucket_id, key)?;
        self.existing_bucket(bucket_id)?;
        match fs::read(&path) {
            Ok(bytes) => Ok(bytes),
            Err(error) if error.kind() == ErrorKind::NotFound => Err(ObjectsRefusal::NotFound),
            Err(error) => Err(refusal(&path, &error)),
        }
    }

    fn list(&self, bucket_id: &str, prefix: &str) -> Result<Vec<String>, ObjectsRefusal> {
        let path = self.existing_bucket(bucket_id)?;
        let mut keys = Self::keys(&path)?;
        keys.retain(|key| key.starts_with(prefix));
        Ok(keys)
    }
}
