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
//!
//! Beside the link's own fields the row keeps `to_port` (`story:slot-node-network`): the name of
//! the port of the serving end that carries the link, which apply admitted it on. The vendored
//! `Link` has no such field and no way to name a unix or FIFO port (its `protocol` is required,
//! its `port` a number of at least 1; requires-stakeholder-input from cloudspec): a link carried
//! by a unix or FIFO port is kept with protocol `Tcp`, port 0 and its `to_port`, written by
//! [`add_carried_by_path`], not by `AddLink`. A row written before the column existed reads
//! without one.

use serde_json::{json, Value};
use weft_types::architecture::{DataDirection, LinkData, LinkProtocol, LinkSnapshot, LinkState};
use weft_types::edge::Port;
use weft_types::primitives::Uuid;
use weft_types::shared::{ComponentId, FormationId, LinkId};

use crate::storage::codec::{at, member, Codec};
use crate::Ports;

/// The table of the links, by link identity.
pub const TABLE: &str = "weft.architecture.Link";

/// A row of [`TABLE`]: the link and the name of the port that carries it.
struct Row(LinkSnapshot, Option<String>);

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
            "to_port": self.1,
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
        let to_port = match value.get("to_port") {
            None | Some(Value::Null) => None,
            Some(Value::String(name)) => Some(name.clone()),
            Some(other) => return Err(at("to_port", format!("expected a text, found {other}"))),
        };
        Ok(Self(
            LinkSnapshot {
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
            },
            to_port,
        ))
    }
}

/// Keeps `link`, replacing a link of the same identity (and keeping its `to_port`), in the open
/// transaction if any.
pub fn put(ports: &Ports, link: LinkSnapshot) {
    let key = link.data.link_id.0 .0.clone();
    let to_port = ports
        .store()
        .get::<String, Row>(TABLE, &key)
        .and_then(|row| row.1);
    ports.store().put(TABLE, &key, &Row(link, to_port));
}

/// Records `to_port` as the port that carries the link `link_id`, in the open transaction if any;
/// nothing when no link has that identity.
pub fn set_to_port(ports: &Ports, link_id: &LinkId, to_port: &str) {
    let key = link_id.0 .0.clone();
    if let Some(Row(link, _)) = ports.store().get::<String, Row>(TABLE, &key) {
        ports
            .store()
            .put(TABLE, &key, &Row(link, Some(to_port.to_owned())));
    }
}

/// Keeps a new `Declared` link of `formation_id` from `caller` to `target` carried by the unix or
/// FIFO port `to_port` of its serving end, moving data in `data` (`Push`, `Pull`, `Both`; absent
/// or another word: none), in the open transaction if any: its identity. `weft.architecture.AddLink`
/// cannot take it (its `protocol` is required and its `port` is at least 1), so the row is written
/// here with protocol `Tcp` and port 0, which no TCP connection uses; the caller has checked what
/// `AddLink` checks (both components of the formation, the formation the caller's and not retired).
pub fn add_carried_by_path(
    ports: &Ports,
    formation_id: &FormationId,
    caller: &ComponentId,
    target: &ComponentId,
    data: Option<&str>,
    to_port: &str,
) -> LinkId {
    let link_id = LinkId(Uuid(crate::context::mint()));
    let data = match data {
        Some("Push") => Some(DataDirection::Push),
        Some("Pull") => Some(DataDirection::Pull),
        Some("Both") => Some(DataDirection::Both),
        _ => None,
    };
    let link = LinkSnapshot {
        state: LinkState::Declared,
        data: LinkData {
            link_id: link_id.clone(),
            formation_id: formation_id.clone(),
            caller_component_id: caller.clone(),
            target_component_id: target.clone(),
            protocol: LinkProtocol::Tcp,
            port: Port(0),
            data,
        },
    };
    ports.store().put(
        TABLE,
        &link_id.0 .0.clone(),
        &Row(link, Some(to_port.to_owned())),
    );
    link_id
}

/// Every link kept, in the order of their identities.
pub fn list(ports: &Ports) -> Vec<LinkSnapshot> {
    carried(ports).into_iter().map(|(link, _)| link).collect()
}

/// Every link kept with the name of the port that carries it, in the order of their identities.
pub fn carried(ports: &Ports) -> Vec<(LinkSnapshot, Option<String>)> {
    ports
        .store()
        .list::<Row>(TABLE)
        .into_iter()
        .map(|row| (row.0, row.1))
        .collect()
}
