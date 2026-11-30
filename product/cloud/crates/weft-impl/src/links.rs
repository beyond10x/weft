//! The links of the formations (`weft.architecture.Link`, `ess/cloud/9-composition/architecture.yaml`),
//! kept beside the rows (`story:slot-node-host-paths`).
//!
//! `AddLink` and the view `FormationLinks` are obligations; `RemoveLink` is generated from
//! cloudspec 6f71abf on, and reads and deletes the link through the storage port of `Link`. That
//! port forwards to this module (`build.rs` finds [`TABLE`] here), so the generated behaviour reads
//! the rows this module writes. This module is the port: one table of the state file, [`TABLE`],
//! created with the others ([`crate::storage::Store::open`]), a row per link keyed by its
//! identity, written in the open transaction like every row. The row is the link's state and data
//! as the state file writes a struct ([`crate::storage::codec`]): its identities as text, the
//! protocol, the direction (`data`), the criticality and the failure handling by their variant
//! names or `null` when absent, the port as a number or `null`, the named port (`to_port`) and the
//! out port of the caller (`from_port`, cloudspec af65fd2) as a text or `null`.
//!
//! Beside the link's own fields the row keeps the carrier (`story:slot-node-network`): the name of
//! the port of the serving end that carries the link, which apply admitted it on
//! ([`set_to_port`]). A link that names its port by number is carried by a served port of a name
//! too, so the carrier is not the link's `to_port`, which the vendored `Link` holds only on a link
//! without a number (cloudspec 00cddb2, `story:link-to-port-in-blocks`: exactly one of the two).
//!
//! A row written before cloudspec 00cddb2 reads as the link it was: a required protocol and port;
//! one written for a unix or FIFO port, with protocol `Tcp`, port 0 and a carrier, reads as a link
//! to that named port, with no protocol and no number. A row without a column reads it absent.

use serde_json::{json, Value};
use weft_types::architecture::{
    DataDirection, FailureHandling, LinkCriticality, LinkData, LinkProtocol, LinkSnapshot,
    LinkState,
};
use weft_types::edge::Port;
use weft_types::primitives::Uuid;
use weft_types::shared::{ComponentId, FormationId, LinkId};

use crate::storage::codec::{at, member, Codec};
use crate::Ports;

/// The table of the links, by link identity.
pub const TABLE: &str = "weft.architecture.Link";

/// A row of [`TABLE`]: the link and the name of the port that carries it.
struct Row(LinkSnapshot, Option<String>);

/// The variant name of `value`, or `null`.
fn name<T: std::fmt::Debug>(value: Option<&T>) -> Value {
    value.map_or(Value::Null, |value| json!(format!("{value:?}")))
}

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
                "protocol": name(data.protocol.as_ref()),
                "port": data.port.as_ref().map(|port| port.0),
                "to_port": data.to_port,
                "from_port": data.from_port,
                "data": name(data.data.as_ref()),
                "criticality": name(data.criticality.as_ref()),
                "on_failure": name(data.on_failure.as_ref()),
                "fallback_component_id": data.fallback_component_id.as_ref().map(|id| id.0 .0.clone()),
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
        // A column the row was written without reads absent.
        let optional_text = |name: &str| -> Result<Option<String>, String> {
            match data.get(name) {
                None | Some(Value::Null) => Ok(None),
                Some(Value::String(text)) => Ok(Some(text.clone())),
                Some(other) => Err(at(name, format!("expected a text, found {other}"))),
            }
        };
        let protocol = match optional_text("protocol")?.as_deref() {
            None => None,
            Some("Http") => Some(LinkProtocol::Http),
            Some("Grpc") => Some(LinkProtocol::Grpc),
            Some("Tcp") => Some(LinkProtocol::Tcp),
            Some("Udp") => Some(LinkProtocol::Udp),
            Some("Ssh") => Some(LinkProtocol::Ssh),
            Some(other) => return Err(at("protocol", format!("no protocol {other}"))),
        };
        let direction = match optional_text("data")?.as_deref() {
            None => None,
            Some("Push") => Some(DataDirection::Push),
            Some("Pull") => Some(DataDirection::Pull),
            Some("Both") => Some(DataDirection::Both),
            Some(other) => return Err(at("data", format!("no direction {other}"))),
        };
        let criticality = match optional_text("criticality")?.as_deref() {
            None => None,
            Some("Required") => Some(LinkCriticality::Required),
            Some("Degraded") => Some(LinkCriticality::Degraded),
            Some("Optional") => Some(LinkCriticality::Optional),
            Some(other) => return Err(at("criticality", format!("no criticality {other}"))),
        };
        let on_failure = match optional_text("on_failure")?.as_deref() {
            None => None,
            Some("Fail") => Some(FailureHandling::Fail),
            Some("Retry") => Some(FailureHandling::Retry),
            Some("Fallback") => Some(FailureHandling::Fallback),
            Some("Queue") => Some(FailureHandling::Queue),
            Some(other) => return Err(at("on_failure", format!("no failure handling {other}"))),
        };
        let port = match data.get("port") {
            None | Some(Value::Null) => None,
            Some(number) => Some(
                number
                    .as_i64()
                    .ok_or_else(|| at("port", format!("expected a number, found {data}")))?,
            ),
        };
        let carrier = match value.get("to_port") {
            None | Some(Value::Null) => None,
            Some(Value::String(name)) => Some(name.clone()),
            Some(other) => return Err(at("to_port", format!("expected a text, found {other}"))),
        };
        let mut to_port = optional_text("to_port")?;
        let (protocol, port) = match (protocol, port, &carrier) {
            // Before cloudspec 00cddb2 a link carried by a unix or FIFO port was kept with
            // protocol Tcp and port 0: it is a link to that named port.
            (Some(LinkProtocol::Tcp), Some(0), Some(carrier)) if to_port.is_none() => {
                to_port = Some(carrier.clone());
                (None, None)
            }
            (protocol, port, _) => (protocol, port.map(Port)),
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
                    port,
                    to_port,
                    from_port: optional_text("from_port")?,
                    data: direction,
                    criticality,
                    on_failure,
                    fallback_component_id: optional_text("fallback_component_id")?
                        .map(|id| ComponentId(Uuid(id))),
                },
            },
            carrier,
        ))
    }
}

/// Keeps `link`, replacing a link of the same identity (and keeping its carrier), in the open
/// transaction if any. A new link that names its port by name is carried by that port.
pub fn put(ports: &Ports, link: LinkSnapshot) {
    let key = link.data.link_id.0 .0.clone();
    let carrier = ports
        .store()
        .get::<String, Row>(TABLE, &key)
        .and_then(|row| row.1)
        .or_else(|| link.data.to_port.clone());
    ports.store().put(TABLE, &key, &Row(link, carrier));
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

/// The link `link_id`, or `None` when no link has that identity.
pub fn get(ports: &Ports, link_id: &LinkId) -> Option<LinkSnapshot> {
    ports
        .store()
        .get::<String, Row>(TABLE, &link_id.0 .0)
        .map(|row| row.0)
}

/// Takes the link `link_id` and its carrier out, in the open transaction if any; nothing when no
/// link has that identity.
pub fn delete(ports: &Ports, link_id: &LinkId) {
    ports.store().delete(TABLE, &link_id.0 .0);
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
