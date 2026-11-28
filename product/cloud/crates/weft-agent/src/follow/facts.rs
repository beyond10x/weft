//! The named facts of a node (`story:slot-node-single-rules`, outcome 3): a fact file the node
//! agent reads when it says `hello` (after it observed the node), at the path of its
//! configuration (`--facts`), and sends in the frame; the control host keeps them on the node's
//! session (`weft.nodes.NodeSession.facts`). slot's toolchain refresh writes the file.
//!
//! The file is `name=value` lines: a blank line and a line whose first character other than a
//! space is `#` are skipped; the name is the text before the first `=` (trimmed), the value the
//! rest without the spaces around it. A later line of the same name wins.

use std::collections::BTreeMap;
use std::path::Path;

/// The facts of the file at `path`.
///
/// # Errors
///
/// The file cannot be read, or a line is no `name=value`; the path and the reason.
pub fn read(path: &Path) -> Result<BTreeMap<String, String>, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|error| format!("the fact file {}: {error}", path.display()))?;
    parse(&text).map_err(|reason| format!("the fact file {}: {reason}", path.display()))
}

/// The facts of a fact file's `text`.
///
/// # Errors
///
/// The first line that is no `name=value`, by its number from 1.
pub fn parse(text: &str) -> Result<BTreeMap<String, String>, String> {
    let mut facts = BTreeMap::new();
    for (index, line) in text.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let (name, value) = trimmed
            .split_once('=')
            .filter(|(name, _)| !name.trim().is_empty())
            .ok_or_else(|| format!("line {}: no name=value", index + 1))?;
        facts.insert(name.trim().to_owned(), value.trim().to_owned());
    }
    Ok(facts)
}
