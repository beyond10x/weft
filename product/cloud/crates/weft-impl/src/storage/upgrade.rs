//! The one-time upgrades of a state file written by an earlier build, run by the control host
//! when it opens the state, beside the codec's reading of a member a row was written without
//! ([`super::codec`]).
//!
//! [`platform_scope`] (`story:cloudspec-pin-7cc0c24`, cloudspec 6be94bc): before cloudspec
//! 7cc0c24 no scope was marked as the platform's. A control host read the Platform secrets of
//! its providers and its members from the scope its option `--secret-scope` named, where they
//! were secrets of scope `Scope`; that option is gone. `Scope.platform` is set when a scope is
//! opened and never changed by a command (cloudspec `blocks/3-scope/scope.yaml`), so the state is
//! upgraded here, once, and each row it writes is a state the specification allows:
//!
//! 1. It runs only when no scope row has `platform` true. It refuses to start when more than one
//!    open scope holds secrets of scope `Scope`, naming them: which one is the platform's is not
//!    known.
//! 2. The one open scope that holds such secrets is marked: `platform` true.
//! 3. Its secrets of scope `Scope` move to scope `Platform`; their identity, scope id, name and
//!    backend stay, and so do their versions and values, so nothing is entered again.
//! 4. The grants of those secrets stay. A grant to an identity that no `Defined` workload of that
//!    scope holds would be refused if it were made now (`grantee-not-platform-part`): it is kept
//!    and named.
//!
//! One note per step, then one per grant named: identities, names and counts, never a value. The
//! rows commit in one transaction. A second start finds the marked scope and does nothing.

use weft_types::scope::ScopeState;
use weft_types::secrets::SecretScope;
use weft_types::workloads::WorkloadState;

use super::codec::{Codec, Value};
use crate::behaviour::{ScopeStorage, SecretGrantStorage, SecretStorage, WorkloadStorage};
use crate::Ports;

/// Marks the platform scope of a state written before the mark, and moves its secrets to scope
/// `Platform` (module documentation): the notes of the steps taken, none when there was nothing
/// to upgrade.
///
/// # Errors
///
/// More than one open scope holds secrets of scope `Scope`; nothing is written.
pub fn platform_scope(ports: &Ports) -> Result<Vec<String>, String> {
    let scopes = ScopeStorage::list(ports);
    if scopes.iter().any(|scope| scope.data.platform == Some(true)) {
        return Ok(Vec::new());
    }
    let secrets = SecretStorage::list(ports);
    let holding: Vec<_> = scopes
        .iter()
        .filter(|scope| scope.state == ScopeState::Open)
        .filter(|scope| {
            secrets.iter().any(|secret| {
                secret.data.scope == SecretScope::Scope
                    && secret.data.scope_id == scope.data.scope_id
            })
        })
        .collect();
    let mut scope = match holding.as_slice() {
        [] => return Ok(Vec::new()),
        [one] => (*one).clone(),
        many => {
            let named: Vec<String> = many
                .iter()
                .map(|scope| format!("{} ({})", text(&scope.data.scope_id), scope.data.name))
                .collect();
            return Err(format!(
                "state upgrade: no scope is marked as the platform's, and the open scopes {} each hold secrets of scope Scope, so which one is the platform's is not known; the control host does not start (close all but one of them with the build before, or move their secrets)",
                named.join(", ")
            ));
        }
    };
    let scope_text = text(&scope.data.scope_id);
    let moved: Vec<_> = secrets
        .into_iter()
        .filter(|secret| {
            secret.data.scope == SecretScope::Scope && secret.data.scope_id == scope.data.scope_id
        })
        .collect();
    let grants: Vec<_> = SecretGrantStorage::list(ports)
        .into_iter()
        .filter(|grant| {
            moved
                .iter()
                .any(|secret| secret.data.secret_id == grant.data.secret_id)
        })
        .collect();
    let parts: Vec<_> = WorkloadStorage::list(ports)
        .into_iter()
        .filter(|part| {
            part.state == WorkloadState::Defined && part.data.scope_id == scope.data.scope_id
        })
        .map(|part| part.data.identity)
        .collect();
    let mut notes = vec![
        format!(
            "state upgrade: scope {scope_text} ({}) marked as the platform's: no scope was marked, and it is the one open scope that holds secrets of scope Scope",
            scope.data.name
        ),
        format!(
            "state upgrade: {} secrets of scope {scope_text} moved to scope Platform, their identities, versions and values kept",
            moved.len()
        ),
    ];
    let named: Vec<_> = grants
        .iter()
        .filter(|grant| !parts.contains(&grant.data.identity))
        .collect();
    notes.push(format!(
        "state upgrade: {} grants of those secrets kept, {} of them to an identity no Defined workload of scope {scope_text} holds",
        grants.len(),
        named.len()
    ));
    for grant in &named {
        let secret = moved
            .iter()
            .find(|secret| secret.data.secret_id == grant.data.secret_id)
            .map_or_else(String::new, |secret| secret.data.name.0.clone());
        notes.push(format!(
            "state upgrade: grant {} of secret {secret} to {} kept; it would be refused if made now (grantee-not-platform-part)",
            text(&grant.data.grant_id),
            grant.data.identity.0
        ));
    }
    let mut writer = ports.clone();
    ports.store().transaction(|| {
        scope.data.platform = Some(true);
        ScopeStorage::put(&mut writer, scope);
        for mut secret in moved {
            secret.data.scope = SecretScope::Platform;
            SecretStorage::put(&mut writer, secret);
        }
        ((), true)
    });
    Ok(notes)
}

/// The text of an identity: its string.
fn text<K: Codec>(key: &K) -> String {
    match key.encode() {
        Value::String(text) => text,
        other => other.to_string(),
    }
}
