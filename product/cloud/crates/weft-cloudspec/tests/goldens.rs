//! `goldens.lock`: the cloudspec commit the goldens come from and the sha256 of each golden file.

use std::path::Path;

use weft_cloudspec::digest;

use crate::{fixtures, root, scratch};

/// The commit of cloudspec the goldens are taken from.
const COMMIT: &str = "3f39b49557778fb1f566f6e2af0951877b5fcfd0";

/// The lock of `dir`: its commit, and `(sha256 hex, file)` per golden in the lock's order.
fn lock(dir: &Path) -> (String, Vec<(String, String)>) {
    let path = dir.join("goldens.lock");
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut lines = text.lines();
    let commit = lines
        .next()
        .and_then(|l| l.strip_prefix("commit "))
        .expect("the first line of goldens.lock is `commit <sha>`")
        .to_owned();
    let files = lines
        .map(|l| {
            let (hex, file) = l
                .split_once(' ')
                .unwrap_or_else(|| panic!("goldens.lock: `{l}` is not `<sha256> <file>`"));
            (hex.to_owned(), file.to_owned())
        })
        .collect();
    (commit, files)
}

/// The files of `dir` whose sha256 differs from their line of the lock, in the lock's order.
fn mismatches(dir: &Path) -> Vec<String> {
    lock(dir)
        .1
        .into_iter()
        .filter(|(hex, file)| {
            let bytes = std::fs::read(dir.join(file)).unwrap_or_default();
            digest(&bytes) != format!("sha256:{hex}")
        })
        .map(|(_, file)| file)
        .collect()
}

/// `CLOUDSPEC_REV` of `Taskfile.yml` in `root`: the one pin of the vendored blocks and of
/// cloudspec-sim.
fn pin(root: &Path) -> String {
    let path = root.join("Taskfile.yml");
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    text.lines()
        .find_map(|l| l.strip_prefix("  CLOUDSPEC_REV: "))
        .expect("Taskfile.yml sets CLOUDSPEC_REV")
        .trim()
        .to_owned()
}

/// `Err` naming both commits when the lock of `dir` names another commit than `rev`. The pin
/// exception of the goldens (pin 59129eb with goldens 84663ec) ended with the pin at cloudspec
/// 00cddb2 (`story:cloudspec-pin-00cddb2`), whose goldens are the same bytes; cloudspec 2dd4ca8 adds
/// the model-gateway-host golden (`story:cloudspec-pin-2dd4ca8`).
fn lock_at_pin(dir: &Path, rev: &str) -> Result<(), String> {
    let (commit, _) = lock(dir);
    if commit == rev {
        Ok(())
    } else {
        Err(format!(
            "goldens.lock names {commit}, CLOUDSPEC_REV is {rev}"
        ))
    }
}

fn is_hex(s: &str, len: usize) -> bool {
    s.len() == len
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

#[test]
fn the_lock_names_cloudspecs_commit_and_each_golden_once() {
    let (commit, files) = lock(&fixtures());
    assert_eq!(commit, COMMIT);
    let names: Vec<&str> = files.iter().map(|(_, f)| f.as_str()).collect();
    assert_eq!(
        names,
        [
            "snippet.submission.json",
            "workstation.submission.json",
            "host-daemon.submission.json",
            "process.submission.json",
            "workload-config.submission.json",
            "model-gateway-host.submission.json",
            "model-gateway-host-secrets.submission.json"
        ]
    );
    for (hex, file) in &files {
        assert!(is_hex(hex, 64), "{file}: `{hex}` is not a sha256 in hex");
    }
    let mut on_disk: Vec<String> = std::fs::read_dir(fixtures())
        .expect("the fixtures directory")
        .map(|e| {
            e.expect("an entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .filter(|n| n != "goldens.lock")
        .collect();
    on_disk.sort();
    let mut locked: Vec<String> = names.iter().map(|n| (*n).to_owned()).collect();
    locked.sort();
    assert_eq!(on_disk, locked, "every file beside goldens.lock is locked");
}

#[test]
fn each_golden_matches_its_lock_line() {
    assert_eq!(mismatches(&fixtures()), Vec::<String>::new());
    let (_, files) = lock(&fixtures());
    let expected = [
        "cce9243d7595e1aa31adb9d5a99315aaf9aa1f19fedbc962f59649c24c3fe33f",
        "afe0af2760357b628fd09dbb8266153e1c0044e6c360e382ec19578e78cd6f25",
        "79e3bb1fb4f70ff01c9495a4307a083aa1d1f24905460128d615867a61f3f4ed",
        "040ac92b744ba15587e10ba9eb0891b7dc76e358747427ec3654a433e80d632a",
        "a062e78e5d4896c08329e7d714b960a7f566b9a994a95a0921ac97d48ff5d821",
        "05fdc6d9a140ac0c2259ee56c5f4eb1c1d43ef039a6cfecff99e58f96d17330b",
        "03e73db978583c3d317095e9938b2ad4fdc4b985529e954ce9c3d300a31b1b0f",
    ];
    let hexes: Vec<&str> = files.iter().map(|(h, _)| h.as_str()).collect();
    assert_eq!(hexes, expected);
}

#[test]
fn one_changed_byte_of_a_copy_in_target_is_a_mismatch() {
    let dir = scratch("one-changed-byte");
    for entry in std::fs::read_dir(fixtures()).expect("the fixtures directory") {
        let entry = entry.expect("an entry");
        std::fs::copy(entry.path(), dir.join(entry.file_name())).expect("a copy");
    }
    assert_eq!(mismatches(&dir), Vec::<String>::new(), "the copy matches");
    let path = dir.join("workstation.submission.json");
    let mut bytes = std::fs::read(&path).expect("the copy");
    let middle = bytes.len() / 2;
    bytes[middle] ^= 1;
    std::fs::write(&path, &bytes).expect("the changed copy");
    assert_eq!(mismatches(&dir), ["workstation.submission.json"]);
}

/// The goldens and the vendored blocks come from one cloudspec commit: the lock names
/// `CLOUDSPEC_REV`, so a pin move that leaves the goldens behind fails here.
#[test]
fn the_lock_names_the_cloudspec_rev_of_the_taskfile() {
    let rev = pin(&root());
    assert!(is_hex(&rev, 40), "CLOUDSPEC_REV `{rev}` is not a commit");
    assert_eq!(lock_at_pin(&fixtures(), &rev), Ok(()));
}

/// A copy of the lock that names another commit than the pin is refused, naming both.
#[test]
fn a_lock_naming_another_commit_than_the_pin_is_refused() {
    let dir = scratch("lock-of-another-commit");
    let text = std::fs::read_to_string(fixtures().join("goldens.lock")).expect("the lock");
    let (_, rest) = text.split_once('\n').expect("a lock of more than one line");
    let other = "a485b7f459abd66261af25b558fb92df90570545";
    std::fs::write(dir.join("goldens.lock"), format!("commit {other}\n{rest}"))
        .expect("the changed lock");
    let rev = pin(&root());
    assert_ne!(rev, other, "the pin has moved past {other}");
    assert_eq!(
        lock_at_pin(&dir, &rev),
        Err(format!(
            "goldens.lock names {other}, CLOUDSPEC_REV is {rev}"
        ))
    );
    assert_eq!(lock_at_pin(&dir, other), Ok(()));
    // The former pin exception is gone: the goldens at 84663ec under the pin 59129eb are refused
    // like any other pair.
    let (behind, ahead) = (
        "59129ebfcdbef65bbde498b749fb91c6ff5563b2",
        "84663ec12f642b29b14cf932752016593d793736",
    );
    std::fs::write(dir.join("goldens.lock"), format!("commit {ahead}\n{rest}"))
        .expect("the lock of the former exception");
    assert_eq!(
        lock_at_pin(&dir, behind),
        Err(format!(
            "goldens.lock names {ahead}, CLOUDSPEC_REV is {behind}"
        ))
    );
}
