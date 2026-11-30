//! `LocalImages`, the adapter of the port `images` ([`crate::node::Images`]) on the placement
//! `local` (cloudspec's `docs/platform-ports.md` § 8, `story:ports-node-images-local`). It serves
//! kind `Snippet` only: a snippet runs as the command of an exec in the empty workspace substrate
//! gives every exec ([`crate::local::substrate`]), so its root filesystem is that workspace and
//! nothing is unpacked. Any other kind is refused `KindNotServed`; a root filesystem made by
//! substrate waits on substrate gap 5.
//!
//! A `prepare` reads the artifact's bytes from the artifact store of the port `objects`
//! ([`ArtifactStore`]; on `local`, a directory of the control host on this same host) and checks
//! their SHA-256 against the digest on the node: bytes of another digest are `DigestMismatch`,
//! whatever the store checked when they were written. The roots it prepared are held in memory,
//! keyed by digest: a second `prepare` of a held digest answers the same reference without
//! reading the bytes again.

use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::cloud::{sha256_hex, ArtifactStore, ObjectsRefusal};
use crate::node::{ImageRefusal, Images, RootRef, SNIPPET};

/// The reference of the root of a snippet of `digest`: the exec's own empty workspace.
fn workspace_root(digest: &str) -> RootRef {
    RootRef(format!("exec-workspace:{digest}"))
}

/// The `images` port of this host over the artifact store.
pub struct LocalImages {
    store: ArtifactStore,
    /// The roots prepared and not released, by digest.
    held: Mutex<BTreeMap<String, RootRef>>,
}

impl LocalImages {
    /// The adapter over `store`, holding no root.
    pub fn new(store: ArtifactStore) -> Self {
        Self {
            store,
            held: Mutex::new(BTreeMap::new()),
        }
    }

    fn held(&self) -> MutexGuard<'_, BTreeMap<String, RootRef>> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Images for LocalImages {
    fn prepare(&self, digest: &str, kind: &str) -> Result<RootRef, ImageRefusal> {
        if kind != SNIPPET {
            return Err(ImageRefusal::KindNotServed {
                kind: kind.to_owned(),
            });
        }
        if let Some(root) = self.held().get(digest) {
            return Ok(root.clone());
        }
        let bytes = self.store.get(digest).map_err(|refusal| match refusal {
            ObjectsRefusal::NotFound | ObjectsRefusal::Invalid { .. } => ImageRefusal::NotFound,
            other => ImageRefusal::Unavailable {
                detail: other.to_string(),
            },
        })?;
        let found = format!("sha256:{}", sha256_hex(&bytes));
        if found != digest {
            return Err(ImageRefusal::DigestMismatch {
                digest: digest.to_owned(),
                found,
            });
        }
        let root = workspace_root(digest);
        self.held().insert(digest.to_owned(), root.clone());
        Ok(root)
    }

    fn release(&self, root: &RootRef) -> Result<(), ImageRefusal> {
        let mut held = self.held();
        let digest = held
            .iter()
            .find(|(_, held)| *held == root)
            .map(|(digest, _)| digest.clone())
            .ok_or(ImageRefusal::NotFound)?;
        held.remove(&digest);
        Ok(())
    }

    fn observe(&self, digest: &str) -> Result<Option<RootRef>, ImageRefusal> {
        Ok(self.held().get(digest).cloned())
    }
}
