//! `weft.architecture.Link.from_port` (cloudspec af65fd2, `story:contract-port-addresses`,
//! `story:container-network-spec`): the out port of the caller a link carries. `AddLink` keeps it
//! on the link and in `LinkAdded`, the view `FormationLinks` shows it, and a link row stored before
//! the field reads it absent.

use weft_impl::behaviour::{ComponentStorage, FormationStorage};
use weft_impl::context::{mint, CallerAttributes};
use weft_impl::storage::codec::{Codec, Value};
use weft_impl::{links, Ports};
use weft_types::architecture::obligations::{AddLinkBehavior, FormationLinksQuery};
use weft_types::architecture::{
    AddLink, AddLinkOutcome, ComponentData, ComponentSnapshot, ComponentState, FormationData,
    FormationName, FormationSnapshot, FormationState, InternalName,
};
use weft_types::edge::Port;
use weft_types::primitives::Uuid;
use weft_types::shared::{ComponentId, ComponentName, FormationId, ScopeId};

/// The ports of a new state file, the caller acting in a scope that holds one `Active`
/// formation of the components `gateway` and `pool`: the ports, the scope, the formation and
/// the two components.
fn world() -> (Ports, ScopeId, FormationId, ComponentId, ComponentId) {
    let dir = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("link-from-port")
        .join(mint());
    std::fs::create_dir_all(&dir).expect("the scratch directory");
    let mut ports = Ports::open(&dir.join("state.db")).expect("the state file opens");
    let scope_id = ScopeId(Uuid(mint()));
    ports.set_caller(CallerAttributes {
        scope_id: Some(scope_id.0 .0.clone()),
        ..CallerAttributes::default()
    });
    let formation_id = FormationId(Uuid(mint()));
    FormationStorage::put(
        &mut ports,
        FormationSnapshot {
            state: FormationState::Active,
            data: FormationData {
                formation_id: formation_id.clone(),
                scope_id: scope_id.clone(),
                name: FormationName("platform".to_owned()),
                internal_domain: "platform.internal".to_owned(),
                quota_slice: Vec::new(),
                zones: Vec::new(),
                parity: Vec::new(),
                journeys: Vec::new(),
                tiers_strict: None,
            },
        },
    );
    let mut component = |name: &str| {
        let component_id = ComponentId(Uuid(mint()));
        ComponentStorage::put(
            &mut ports,
            ComponentSnapshot {
                state: ComponentState::Declared,
                data: ComponentData {
                    component_id: component_id.clone(),
                    formation_id: formation_id.clone(),
                    name: ComponentName(name.to_owned()),
                    internal_name: InternalName(format!("{name}.platform.internal")),
                    on_border: false,
                    beside_component_id: None,
                },
            },
        );
        component_id
    };
    let gateway = component("gateway");
    let pool = component("pool");
    (ports, scope_id, formation_id, gateway, pool)
}

#[test]
fn a_link_keeps_the_out_port_of_its_caller_in_its_row_its_event_and_the_view() {
    let (mut ports, scope_id, formation_id, gateway, pool) = world();
    let outcome = ports
        .add_link(AddLink {
            formation_id: formation_id.clone(),
            scope_id,
            caller_component_id: gateway,
            target_component_id: pool,
            protocol: None,
            port: Some(Port(9100)),
            to_port: None,
            from_port: Some("pool".to_owned()),
            data: None,
            criticality: None,
            on_failure: None,
            fallback_component_id: None,
        })
        .expect("the behaviour answers");
    let AddLinkOutcome::Added { link_added } = outcome else {
        panic!("not added: {outcome:?}");
    };
    assert_eq!(link_added.from_port.as_deref(), Some("pool"));
    let row = links::get(&ports, &link_added.link_id).expect("the link row");
    assert_eq!(row.data.from_port.as_deref(), Some("pool"));
    let view = ports
        .formation_links(formation_id)
        .expect("the view answers");
    assert_eq!(view.len(), 1);
    assert_eq!(view[0].from_port.as_deref(), Some("pool"));
}

/// A stored row as it is in the state file.
struct Raw(Value);

impl Codec for Raw {
    fn encode(&self) -> Value {
        self.0.clone()
    }
    fn decode(value: &Value) -> Result<Self, String> {
        Ok(Self(value.clone()))
    }
}

#[test]
fn a_link_stored_before_from_port_reads_no_out_port() {
    let (mut ports, scope_id, formation_id, gateway, pool) = world();
    let outcome = ports
        .add_link(AddLink {
            formation_id,
            scope_id,
            caller_component_id: gateway,
            target_component_id: pool,
            protocol: None,
            port: Some(Port(9100)),
            to_port: None,
            from_port: Some("pool".to_owned()),
            data: None,
            criticality: None,
            on_failure: None,
            fallback_component_id: None,
        })
        .expect("the behaviour answers");
    let AddLinkOutcome::Added { link_added } = outcome else {
        panic!("not added: {outcome:?}");
    };
    let key = link_added.link_id.0 .0.clone();
    let store = ports.store();
    let Raw(mut row) = store
        .get::<String, Raw>(links::TABLE, &key)
        .expect("the raw row");
    assert_eq!(row["data"]["from_port"], serde_json::json!("pool"), "{row}");
    let data = row["data"].as_object_mut().expect("the row's data");
    data.remove("from_port");
    store.put(links::TABLE, &key, &Raw(row));
    let link = links::get(&ports, &link_added.link_id).expect("the link reads");
    assert_eq!(link.data.from_port, None);
    assert_eq!(link.data.port, Some(Port(9100)));
}
