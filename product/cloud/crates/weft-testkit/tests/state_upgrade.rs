//! A state file written before a field existed (`story:state-upgrade-and-restart`, outcome 1):
//! cloudspec 74a1185 added the optional `NodePool.machine_failure`, and a control host built after
//! it ended at start on the rows of the build before. A row without an optional member reads it
//! absent; a row without a required member is still refused, the member named.

use weft_impl::behaviour::NodePoolStorage;
use weft_impl::context::mint;
use weft_impl::storage::codec::{Codec, Value};
use weft_impl::storage::Store;
use weft_impl::Row;
use weft_testkit::TempDir;
use weft_types::infrastructure::{NodePoolData, NodePoolSnapshot, NodePoolState};
use weft_types::primitives::Uuid;
use weft_types::shared::{CloudId, CpuArch, NodePoolId, ZoneName};

const NODE_POOL: &str = "weft.infrastructure.NodePool";

/// A stored row as it is in the state file, whatever it holds.
struct Raw(Value);

impl Codec for Raw {
    fn encode(&self) -> Value {
        self.0.clone()
    }
    fn decode(value: &Value) -> Result<Self, String> {
        Ok(Self(value.clone()))
    }
}

fn pool(pool_id: &NodePoolId) -> Row {
    Row::NodePool(NodePoolSnapshot {
        state: NodePoolState::Active,
        data: NodePoolData {
            node_pool_id: pool_id.clone(),
            cloud_id: CloudId(Uuid(mint())),
            name: "build".to_owned(),
            label_value: None,
            zones: vec![ZoneName("z1".to_owned())],
            autoscaled: false,
            instance_families: Vec::new(),
            arch: CpuArch::Amd64,
            limits: None,
            taints: Vec::new(),
            machine_type: Some("m1".to_owned()),
            image: "weft-node".to_owned(),
            min_size: 0,
            max_size: 8,
            desired_size: 1,
            machine_failure: Some("QuotaExceeded".to_owned()),
        },
    })
}

/// A state file holding one pool, its row then written again without the member `name` of its
/// data, as a build before that member would have written it.
fn state_without(dir: &TempDir, pool_id: &NodePoolId, name: &str) -> std::path::PathBuf {
    let state = dir.path().join("state.db");
    weft_testkit::seed(&state, vec![pool(pool_id)]);
    let store = Store::open(&state).expect("the state file opens");
    let Raw(mut row) = store
        .get::<_, Raw>(NODE_POOL, pool_id)
        .expect("the seeded pool");
    let removed = row["data"]
        .as_object_mut()
        .expect("the row's data")
        .remove(name);
    assert!(removed.is_some(), "the row held no {name}: {row}");
    store.put(NODE_POOL, pool_id, &Raw(row));
    state
}

fn open_host(dir: &TempDir, state: &std::path::Path) -> weft_bin::Host {
    weft_bin::Host::open(
        state,
        &dir.path().join("control-host.log"),
        weft_bin::placement(weft_testkit::PLACEMENT).expect("a placement"),
    )
    .unwrap_or_else(|error| panic!("the control host opens: {error}"))
}

/// Acceptance 1, first half: a control host starts on a NodePool row written without
/// `machine_failure` and reads the pool with the field absent.
#[test]
fn a_row_without_an_optional_member_reads_it_absent() {
    let dir = TempDir::new();
    let pool_id = NodePoolId(Uuid(mint()));
    let state = state_without(&dir, &pool_id, "machine_failure");

    let host = open_host(&dir, &state);
    let read = NodePoolStorage::get(host.ports(), &pool_id).expect("the pool");
    assert_eq!(read.data.machine_failure, None);
    assert_eq!(read.data.name, "build");
    assert_eq!(read.data.machine_type.as_deref(), Some("m1"));
}

/// Acceptance 1, second half: a row without the required `name` is refused, the member named.
#[test]
fn a_row_without_a_required_member_is_refused_naming_it() {
    let dir = TempDir::new();
    let pool_id = NodePoolId(Uuid(mint()));
    let state = state_without(&dir, &pool_id, "name");

    let refused = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let host = open_host(&dir, &state);
        NodePoolStorage::get(host.ports(), &pool_id).map(|pool| pool.data.name)
    }))
    .expect_err("a row without its required name reads");
    let message = refused
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| {
            refused
                .downcast_ref::<&str>()
                .map(|text| (*text).to_owned())
        })
        .unwrap_or_default();
    assert!(
        message.contains(NODE_POOL) && message.contains("no member name"),
        "{message}"
    );
}
