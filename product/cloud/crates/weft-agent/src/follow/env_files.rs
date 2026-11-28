//! The environment files of a process workload (`weft.workloads.EnvironmentFile`,
//! `story:slot-node-single-rules`, outcome 2), read by the node agent before each start it makes
//! through the `workloads` port (`Follower::supervise`).
//!
//! - Each file is read in list order as `NAME=value` lines: a blank line and a line whose first
//!   character other than a space is `#` are skipped; the name is the text before the first `=`
//!   (trimmed), the value everything after it, as written: no shell expansion (`$HOME` stays
//!   `$HOME`), no quotes taken away. A line with no `=`, or with an empty name, fails the read.
//! - A later file wins over an earlier one, and the workload's own `environment` wins over every
//!   file ([`merged`]).
//! - A missing file with `optional` is skipped; without it the read fails, naming the path. Then
//!   nothing starts, as a failed prestart step leaves it.
//! - The values reach the port in `WorkloadSpec.env` only: they are never sent to the control
//!   host.

use std::collections::BTreeMap;
use std::fmt;
use std::path::PathBuf;

use serde_json::Value;

/// One environment file of a workload: its path on the node (the deployer's directories written
/// in at instance creation) and whether a missing file is no error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvironmentFile {
    pub path: PathBuf,
    pub optional: bool,
}

/// Why the environment files could not be read: the file and what was found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvFileError {
    pub path: PathBuf,
    pub reason: String,
}

impl fmt::Display for EnvFileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "the environment file {}: {}",
            self.path.display(),
            self.reason
        )
    }
}

impl std::error::Error for EnvFileError {}

/// The environment files a row of `weft.workloads.NodeInstanceRuns` names (`environment_files`),
/// in its order; an entry without a path is left out.
pub fn of_run(run: &Value) -> Vec<EnvironmentFile> {
    run["environment_files"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|file| {
            Some(EnvironmentFile {
                path: PathBuf::from(file["path"].as_str()?),
                optional: file["optional"] == true,
            })
        })
        .collect()
}

/// The variables of `files`, read in their order, a later file's value over an earlier one's.
///
/// # Errors
///
/// The first file that is missing without `optional`, cannot be read, or has a line that is no
/// assignment, with its path.
pub fn read(files: &[EnvironmentFile]) -> Result<BTreeMap<String, String>, EnvFileError> {
    let mut variables = BTreeMap::new();
    for file in files {
        let fail = |reason: String| EnvFileError {
            path: file.path.clone(),
            reason,
        };
        let text = match std::fs::read_to_string(&file.path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound && file.optional => {
                continue;
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Err(fail("does not exist".to_owned()));
            }
            Err(error) => return Err(fail(format!("cannot be read: {error}"))),
        };
        variables.extend(parse(&text).map_err(fail)?);
    }
    Ok(variables)
}

/// The assignments of one file's `text`, in order.
///
/// # Errors
///
/// The first line that is no assignment, by its number from 1.
pub fn parse(text: &str) -> Result<Vec<(String, String)>, String> {
    let mut assignments = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let trimmed = line.trim_start();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let (name, value) = line
            .split_once('=')
            .ok_or_else(|| format!("line {}: no NAME=value", index + 1))?;
        let name = name.trim();
        if name.is_empty() {
            return Err(format!("line {}: no name before =", index + 1));
        }
        assignments.push((name.to_owned(), value.to_owned()));
    }
    Ok(assignments)
}

/// `files`' variables with `own` (the workload's `environment`) over them.
pub fn merged(
    files: BTreeMap<String, String>,
    own: &BTreeMap<String, String>,
) -> BTreeMap<String, String> {
    let mut variables = files;
    variables.extend(
        own.iter()
            .map(|(name, value)| (name.clone(), value.clone())),
    );
    variables
}
