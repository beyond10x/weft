//! The port `objects` on the placement `local` (`story:ports-cloud-objects-local`):
//! [`LocalObjects`] in a directory of its own under the build directory, and the artifact store
//! ([`ArtifactStore`]) in it, keyed by digest.

use std::path::PathBuf;
use std::sync::Arc;

use weft_platform::cloud::{
    sha256_hex, ArtifactStore, Objects, ObjectsRefusal, Put, ARTIFACT_BUCKET,
};
use weft_platform::local::objects::LocalObjects;

/// A new, empty directory under the build directory's `tmp/`, removed on drop.
struct Dir(PathBuf);

impl Dir {
    fn new(label: &str) -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.as_nanos());
        let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("objects-{label}-{}-{nanos}", std::process::id()));
        std::fs::create_dir_all(&path)
            .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        Self(path)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Acceptance 2: a first `put` of digest D into the artifact store answers `Stored`; a second
/// `put` of D answers `Existing` and leaves the object's modification time as it was; `list`
/// answers one key and `get` of D the bytes.
#[test]
fn objects_artifact_put_twice_holds_one_object() {
    let dir = Dir::new("artifact");
    let local = Arc::new(LocalObjects::open(&dir.0.join("objects")).expect("the adapter opens"));
    let store = ArtifactStore::open(local.clone()).expect("the artifact store opens");
    let bytes = b"an artifact of the test".to_vec();
    let digest = format!("sha256:{}", sha256_hex(&bytes));

    assert_eq!(store.put(&digest, &bytes), Ok(Put::Stored));
    let path = local
        .object_path(ARTIFACT_BUCKET, &digest)
        .expect("a key the adapter holds");
    let modified = std::fs::metadata(&path)
        .and_then(|meta| meta.modified())
        .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    // A rewrite inside the file system's time granularity would keep the time: wait past it.
    std::thread::sleep(std::time::Duration::from_millis(20));

    assert_eq!(store.put(&digest, &bytes), Ok(Put::Existing));
    let again = std::fs::metadata(&path)
        .and_then(|meta| meta.modified())
        .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    assert_eq!(again, modified, "the second put rewrote {}", path.display());
    assert_eq!(store.list(), Ok(vec![digest.clone()]));
    assert_eq!(local.list(ARTIFACT_BUCKET, ""), Ok(vec![digest.clone()]));
    assert_eq!(store.get(&digest), Ok(bytes.clone()));

    // Default deny: bytes that are not the digest's, and a digest of another form, are refused.
    let other = format!("sha256:{}", sha256_hex(b"other bytes"));
    assert!(matches!(
        store.put(&other, &bytes),
        Err(ObjectsRefusal::Invalid { field, .. }) if field == "digest"
    ));
    assert!(matches!(
        store.put("md5:00", &bytes),
        Err(ObjectsRefusal::Invalid { field, .. }) if field == "digest"
    ));
    assert_eq!(store.list(), Ok(vec![digest]));
}

/// The bucket operations of the port: a bucket is made once, `put` keeps the first bytes of a
/// key, `delete_bucket` is refused while the bucket holds an object, and a removed bucket answers
/// `NotFound`; a key of any characters round-trips through its file name.
#[test]
fn objects_buckets_hold_keys_and_refuse_a_delete_while_not_empty() {
    let dir = Dir::new("buckets");
    let local = LocalObjects::open(&dir.0.join("objects")).expect("the adapter opens");
    let bucket = "8a3c0e52-0d5e-4bb4-9d7a-1f0b2c3d4e5f";

    assert_eq!(local.is_empty(bucket), Err(ObjectsRefusal::NotFound));
    assert_eq!(local.put(bucket, "a", b"x"), Err(ObjectsRefusal::NotFound));
    assert_eq!(local.create_bucket(bucket), Ok(()));
    assert_eq!(local.create_bucket(bucket), Ok(()));
    assert_eq!(local.is_empty(bucket), Ok(true));

    let keys = ["logs/2026/a.txt", ".hidden", "..", "caf\u{e9} 100%", "a"];
    for key in keys {
        assert_eq!(
            local.put(bucket, key, key.as_bytes()),
            Ok(Put::Stored),
            "{key}"
        );
    }
    assert_eq!(local.put(bucket, "a", b"other"), Ok(Put::Existing));
    assert_eq!(local.get(bucket, "a"), Ok(b"a".to_vec()));
    for key in keys {
        assert_eq!(local.get(bucket, key), Ok(key.as_bytes().to_vec()), "{key}");
    }
    let mut sorted: Vec<String> = keys.iter().map(|key| (*key).to_owned()).collect();
    sorted.sort();
    assert_eq!(local.list(bucket, ""), Ok(sorted));
    assert_eq!(
        local.list(bucket, "logs/"),
        Ok(vec!["logs/2026/a.txt".to_owned()])
    );
    assert_eq!(local.get(bucket, "missing"), Err(ObjectsRefusal::NotFound));
    let entries = std::fs::read_dir(local.bucket_path(bucket).expect("a bucket path"))
        .expect("the bucket reads")
        .count();
    assert_eq!(entries, keys.len(), "one file per key, inside the bucket");

    assert_eq!(local.is_empty(bucket), Ok(false));
    assert_eq!(local.delete_bucket(bucket), Err(ObjectsRefusal::NotEmpty));
    for key in keys {
        std::fs::remove_file(local.object_path(bucket, key).expect("a path")).expect("removed");
    }
    assert_eq!(local.list(bucket, ""), Ok(Vec::new()));
    assert_eq!(local.delete_bucket(bucket), Ok(()));
    assert_eq!(local.is_empty(bucket), Err(ObjectsRefusal::NotFound));
    assert_eq!(local.delete_bucket(bucket), Err(ObjectsRefusal::NotFound));

    for refused in ["", ".", "..", "a/b", "../escape"] {
        assert!(
            matches!(
                local.create_bucket(refused),
                Err(ObjectsRefusal::Invalid { .. })
            ),
            "{refused:?}"
        );
    }
    assert!(matches!(
        local.put(ARTIFACT_BUCKET, "", b""),
        Err(ObjectsRefusal::Invalid { .. })
    ));
}
