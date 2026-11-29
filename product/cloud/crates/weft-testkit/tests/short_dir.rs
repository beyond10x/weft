//! A directory for a test's unix sockets outside the checkout, so a socket path below it stays
//! within the 108 bytes of `sun_path` however long the checkout's path is.

use std::path::{Path, PathBuf};

/// A new, empty directory of this test process under `$XDG_RUNTIME_DIR` (else the system's
/// temporary directory), named by `prefix` and the process identity in base 36, removed when
/// dropped, also on a panic.
pub struct ShortDir(PathBuf);

impl ShortDir {
    /// Makes the directory `weft-<prefix>-<pid in base 36>`, emptied first.
    pub fn new(prefix: &str) -> Self {
        let mut pid = std::process::id();
        let mut name = String::new();
        loop {
            name.insert(0, char::from_digit(pid % 36, 36).expect("a base-36 digit"));
            pid /= 36;
            if pid == 0 {
                break;
            }
        }
        let base = std::env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .filter(|base| base.is_dir())
            .unwrap_or_else(std::env::temp_dir);
        let path = base.join(format!("weft-{prefix}-{name}"));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("the directory is made");
        Self(path)
    }

    /// The directory.
    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for ShortDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
