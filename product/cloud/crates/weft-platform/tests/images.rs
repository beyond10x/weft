//! The port `images` on the placement `local` (`story:ports-node-images-local`):
//! [`LocalImages`] over the artifact store of [`LocalObjects`] in a directory of its own under the
//! build directory. It serves kind `Snippet` and checks the digest of the bytes on the node.

use std::path::PathBuf;
use std::sync::Arc;

use weft_platform::cloud::{sha256_hex, ArtifactStore, Objects, ARTIFACT_BUCKET};
use weft_platform::local::images::LocalImages;
use weft_platform::local::objects::LocalObjects;
use weft_platform::node::{ImageRefusal, Images, SNIPPET};

/// A new, empty directory under the build directory's `tmp/`, removed on drop.
struct Dir(PathBuf);

impl Dir {
    fn new(label: &str) -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.as_nanos());
        let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("images-{label}-{}-{nanos}", std::process::id()));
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

/// The adapter over the objects in `dir`, with the raw `objects` port beside it.
fn adapter(dir: &Dir) -> (Arc<LocalObjects>, LocalImages) {
    let objects = Arc::new(LocalObjects::open(&dir.0.join("objects")).expect("the adapter opens"));
    let store = ArtifactStore::open(objects.clone()).expect("the artifact store opens");
    (objects, LocalImages::new(store))
}

/// Acceptance 4: with bytes under D in the `local` `objects` port whose sha256 is not D,
/// `prepare(D, Snippet)` answers `DigestMismatch`; with bytes whose sha256 is D, `prepare`
/// answers a root reference, which `observe(D)` reads back.
#[test]
fn local_images_prepare_checks_the_digest() {
    let bytes = b"echo a snippet of the test".to_vec();
    let digest = format!("sha256:{}", sha256_hex(&bytes));

    let wrong = Dir::new("wrong");
    let (objects, images) = adapter(&wrong);
    // Written past the artifact store, which refuses bytes of another digest.
    objects
        .put(ARTIFACT_BUCKET, &digest, b"other bytes")
        .expect("the raw port holds the bytes");
    match images.prepare(&digest, SNIPPET) {
        Err(ImageRefusal::DigestMismatch {
            digest: named,
            found,
        }) => {
            assert_eq!(named, digest);
            assert_eq!(found, format!("sha256:{}", sha256_hex(b"other bytes")));
        }
        other => panic!("prepare of bytes of another digest answered {other:?}"),
    }
    assert_eq!(images.observe(&digest), Ok(None));

    let right = Dir::new("right");
    let (objects, images) = adapter(&right);
    ArtifactStore::open(objects)
        .expect("the artifact store opens")
        .put(&digest, &bytes)
        .expect("the store holds the bytes");
    let root = images
        .prepare(&digest, SNIPPET)
        .expect("prepare of the digest's own bytes answers a root");
    assert_eq!(images.observe(&digest), Ok(Some(root.clone())));
    assert_eq!(images.prepare(&digest, SNIPPET), Ok(root.clone()));
    assert_eq!(images.release(&root), Ok(()));
    assert_eq!(images.observe(&digest), Ok(None));
    assert_eq!(images.release(&root), Err(ImageRefusal::NotFound));

    assert_eq!(
        images.prepare(&digest, "Image"),
        Err(ImageRefusal::KindNotServed {
            kind: "Image".to_owned()
        })
    );
}
