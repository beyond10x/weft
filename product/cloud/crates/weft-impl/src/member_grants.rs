//! The grants the control host wrote for the member secrets of its providers
//! (`story:claude-member-secrets`), kept beside the rows as [`crate::links`] keeps the links.
//!
//! cloudspec's `weft.credentials.MemberDelivery` names, per member and part, the grant the
//! platform writes; no component of weft holds that entity, so the control host keeps what it
//! needs of it here: one row per grant it wrote with `weft.secrets.GrantPlatformSecret`, keyed by
//! the grant's identity, with the secret's name, the grantee, the target and the provider that
//! named the secret. The row tells a grant the control host wrote from one an apply or an operator
//! wrote, which it never revokes. One table of the state file, [`TABLE`], created with the others
//! ([`crate::storage::Store::open`]), written in the open transaction like every row.

use serde_json::{json, Value};

use crate::storage::codec::Codec;
use crate::Ports;

/// The table of the member grants, by grant identity.
pub const TABLE: &str = "weft.impl.MemberGrant";

/// One grant the control host wrote for a member secret.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemberGrant {
    /// The grant's identity (`weft.secrets.SecretGrant.grant_id`).
    pub grant_id: String,
    /// The secret's name.
    pub secret: String,
    /// The workload identity of the part it is granted to.
    pub grantee: String,
    /// The variable it is delivered as.
    pub target: String,
    /// The provider whose member named the secret.
    pub provider: String,
}

impl Codec for MemberGrant {
    fn encode(&self) -> Value {
        json!({
            "grant_id": self.grant_id,
            "secret": self.secret,
            "grantee": self.grantee,
            "target": self.target,
            "provider": self.provider,
        })
    }

    fn decode(value: &Value) -> Result<Self, String> {
        let text = |name: &str| {
            value[name]
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| format!("{name}: expected a text, found {value}"))
        };
        Ok(Self {
            grant_id: text("grant_id")?,
            secret: text("secret")?,
            grantee: text("grantee")?,
            target: text("target")?,
            provider: text("provider")?,
        })
    }
}

/// Keeps `grant`, replacing a row of the same grant identity, in the open transaction if any.
pub fn put(ports: &Ports, grant: &MemberGrant) {
    ports.store().put(TABLE, &grant.grant_id, grant);
}

/// Removes the row of the grant `grant_id`.
pub fn delete(ports: &Ports, grant_id: &str) {
    ports.store().delete(TABLE, &grant_id.to_owned());
}

/// Every member grant kept, in the order of their grant identities.
pub fn list(ports: &Ports) -> Vec<MemberGrant> {
    ports.store().list(TABLE)
}
