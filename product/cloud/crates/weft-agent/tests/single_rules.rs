//! The node side of `story:slot-node-single-rules`: environment files read before a start
//! (outcome 2), and the fact file of a node (outcome 3). Files are in a temporary directory.

use std::collections::BTreeMap;

use weft_agent::env_files::{self, EnvironmentFile};
use weft_agent::facts;
use weft_testkit::TempDir;

fn file(path: &std::path::Path, optional: bool) -> EnvironmentFile {
    EnvironmentFile {
        path: path.to_path_buf(),
        optional,
    }
}

/// Outcome 2: each file's `NAME=value` lines are read in list order, blank lines and `#`
/// comments skipped, no shell expansion and no quotes taken away; a later file wins over an
/// earlier one; a missing file with `optional` is skipped.
#[test]
fn environment_files_are_read_in_order_and_a_later_file_wins() {
    let dir = TempDir::new();
    let first = dir.path().join("first.env");
    let second = dir.path().join("second.env");
    std::fs::write(
        &first,
        "# a comment\n\nA=one\nB=from-first\n  # indented comment\nC=$HOME/${USER}\nD=x=y\n",
    )
    .expect("written");
    std::fs::write(&second, "B=from-second\nE=\"quoted\"\n").expect("written");
    let read = env_files::read(&[
        file(&first, false),
        file(&dir.path().join("missing.env"), true),
        file(&second, false),
    ])
    .expect("the files read");
    let expected: BTreeMap<String, String> = [
        ("A", "one"),
        ("B", "from-second"),
        ("C", "$HOME/${USER}"),
        ("D", "x=y"),
        ("E", "\"quoted\""),
    ]
    .into_iter()
    .map(|(name, value)| (name.to_owned(), value.to_owned()))
    .collect();
    assert_eq!(read, expected);
}

/// Outcome 2: a missing file without `optional` fails the read, naming its path; so does a line
/// with no `=`.
#[test]
fn a_missing_required_environment_file_and_a_line_without_a_name_fail_naming_the_path() {
    let dir = TempDir::new();
    let missing = dir.path().join("missing.env");
    let error = env_files::read(&[file(&missing, false)]).expect_err("a missing file fails");
    assert_eq!(error.path, missing);
    assert!(error.to_string().contains("missing.env"), "{error}");

    let broken = dir.path().join("broken.env");
    std::fs::write(&broken, "A=1\nnot an assignment\n").expect("written");
    let error = env_files::read(&[file(&broken, true)]).expect_err("a broken line fails");
    assert_eq!(error.path, broken);
    assert!(error.reason.contains("line 2"), "{error}");
}

/// Outcome 3: the fact file is `name=value` lines, blank lines and `#` comments skipped, read
/// whole; a missing file is an error naming the path.
#[test]
fn the_fact_file_is_read_as_name_value_lines() {
    let dir = TempDir::new();
    let path = dir.path().join("facts");
    std::fs::write(
        &path,
        "# written by the toolchain refresh\nrustc_commit=aaaa\n\nrust_targets=x86_64-unknown-linux-gnu,aarch64-unknown-linux-gnu\n",
    )
    .expect("written");
    let read = facts::read(&path).expect("the facts read");
    assert_eq!(read.len(), 2, "{read:?}");
    assert_eq!(read.get("rustc_commit").map(String::as_str), Some("aaaa"));
    assert_eq!(
        read.get("rust_targets").map(String::as_str),
        Some("x86_64-unknown-linux-gnu,aarch64-unknown-linux-gnu")
    );
    let error = facts::read(&dir.path().join("none")).expect_err("a missing file fails");
    assert!(error.contains("none"), "{error}");
}

/// Outcome 3: the agent takes the path of its fact file from its configuration, `--facts`.
#[test]
fn the_agent_takes_its_fact_file_from_facts() {
    use weft_agent::agent::Options;

    let base = [
        "--control",
        "http://127.0.0.1:1",
        "--node-id",
        "n",
        "--join-token",
        "t",
        "--substrate",
        "s",
        "--report",
        "r",
    ];
    let without = Options::parse(base.map(str::to_owned)).expect("the arguments parse");
    assert_eq!(without.facts, None);
    let with = Options::parse(
        base.iter()
            .chain(&["--facts", "/var/lib/slot-node/facts"])
            .map(|arg| (*arg).to_owned()),
    )
    .expect("the arguments parse");
    assert_eq!(
        with.facts.as_deref(),
        Some(std::path::Path::new("/var/lib/slot-node/facts"))
    );
    assert!(weft_agent::agent::USAGE.contains("--facts"));
}
