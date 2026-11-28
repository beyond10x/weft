//! The links of the formations (`weft.architecture.Link`, `ess/cloud/9-composition/architecture.yaml`),
//! kept beside the rows (`story:slot-node-host-paths`).
//!
//! Every command and view of `Link` is an obligation (`AddLink`, `RemoveLink`,
//! `FormationLinks`), so the generated memory store keeps no `Link` and `build.rs` writes no
//! storage port for it. This module is that port by hand: one table of the state file, [`TABLE`],
//! created with the others ([`crate::storage::Store::open`]), a row per link keyed by its
//! identity, written in the open transaction like every row. The row is the link's state and data
//! as the state file writes a struct ([`crate::storage::codec`]): its identities as text, the
//! protocol and the direction (`data`, absent on a link that moves no data set) by their variant
//! names, the port as a number.

use serde_json::{json, Value};
use weft_types::architecture::{DataDirection, LinkData, LinkProtocol, LinkSnapshot, LinkState};
use weft_types::edge::Port;
use weft_types::primitives::Uuid;
use weft_types::shared::{ComponentId, FormationId, LinkId};

use crate::storage::codec::{at, member, Codec};
use crate::Ports;

/// The table of the links, by link identity.
pub const TABLE: &str = "weft.architecture.Link";

/// A row of [`TABLE`].
struct Row(LinkSnapshot);

impl Codec for Row {
    fn encode(&self) -> Value {
        let data = &self.0.data;
        json!({
            "state": "Declared",
            "data": {
                "link_id": data.link_id.0 .0,
                "formation_id": data.formation_id.0 .0,
                "caller_component_id": data.caller_component_id.0 .0,
                "target_component_id": data.target_component_id.0 .0,
                "protocol": format!("{:?}", data.protocol),
                "port": data.port.0,
                "data": data.data.as_ref().map(|direction| format!("{direction:?}")),
            },
        })
    }

    fn decode(value: &Value) -> Result<Self, String> {
        let data = member(value, "data")?;
        let text = |name: &str| -> Result<String, String> {
            member(data, name)?
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| at(name, format!("expected a text, found {data}")))
        };
        let protocol = match text("protocol")?.as_str() {
            "Http" => LinkProtocol::Http,
            "Grpc" => LinkProtocol::Grpc,
            "Tcp" => LinkProtocol::Tcp,
            "Udp" => LinkProtocol::Udp,
            "Ssh" => LinkProtocol::Ssh,
            other => return Err(at("protocol", format!("no protocol {other}"))),
        };
        let direction = match member(data, "data")? {
            Value::Null => None,
            Value::String(name) if name == "Push" => Some(DataDirection::Push),
            Value::String(name) if name == "Pull" => Some(DataDirection::Pull),
            Value::String(name) if name == "Both" => Some(DataDirection::Both),
            other => return Err(at("data", format!("no direction {other}"))),
        };
        let port = member(data, "port")?
            .as_i64()
            .ok_or_else(|| at("port", format!("expected a number, found {data}")))?;
        Ok(Self(LinkSnapshot {
            state: LinkState::Declared,
            data: LinkData {
                link_id: LinkId(Uuid(text("link_id")?)),
                formation_id: FormationId(Uuid(text("formation_id")?)),
                caller_component_id: ComponentId(Uuid(text("caller_component_id")?)),
                target_component_id: ComponentId(Uuid(text("target_component_id")?)),
                protocol,
                port: Port(port),
                data: direction,
            },
        }))
    }
}

/// Keeps `link`, replacing a link of the same identity, in the open transaction if any.
pub fn put(ports: &Ports, link: LinkSnapshot) {
    let key = link.data.link_id.0 .0.clone();
    ports.store().put(TABLE, &key, &Row(link));
}

/// Every link kept, in the order of their identities.
pub fn list(ports: &Ports) -> Vec<LinkSnapshot> {
    ports
        .store()
        .list::<Row>(TABLE)
        .into_iter()
        .map(|row| row.0)
        .collect()
}
