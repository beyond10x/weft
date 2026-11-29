//! `weft.infrastructure.RecordNodeMachineFailed` (cloudspec 00cddb2,
//! `story:infra-machine-failed-placement`): the control plane records that the provider could not
//! make a provisioning node's machine. The node goes `Gone`, and until cloudspec binds
//! `NodeMachineFailed` to `weft.scheduling.RecordScaleRefused` (not expressible before ess
//! 0.99.18), weft refuses the open scale request of the node's pool itself, with the provider's
//! reason as its detail (the hand-run binding `node-machine-failed-refuses-scale`).

use serde_json::json;
use time::OffsetDateTime;
use weft_impl::context::{mint, timestamp};
use weft_impl::Row;
use weft_testkit::steps::CONTROL_PLANE;
use weft_testkit::InProcess;
use weft_types::behaviour::{NodeStorage, ScaleRequestStorage};
use weft_types::infrastructure::{
    NodeData, NodePoolData, NodePoolSnapshot, NodePoolState, NodeRole, NodeSnapshot, NodeState,
};
use weft_types::primitives::Uuid;
use weft_types::scheduling::{
    ScaleDirection, ScaleRequestData, ScaleRequestSnapshot, ScaleRequestState,
};
use weft_types::shared::{
    CloudId, CpuArch, NodeId, NodePoolId, ScaleRequestId, SchedulingRequestId, ZoneName,
};

/// A fixed pool `pool_id` of `cloud_id` in zone `z1`, asked to hold one node.
fn pool(pool_id: &NodePoolId, cloud_id: &CloudId, name: &str) -> Row {
    Row::NodePool(NodePoolSnapshot {
        state: NodePoolState::Active,
        data: NodePoolData {
            node_pool_id: pool_id.clone(),
            cloud_id: cloud_id.clone(),
            name: name.to_owned(),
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
        },
    })
}

/// A `Requested` scale-up of one node for the pool `pool_id`.
fn scale_up(scale_id: &ScaleRequestId, pool_id: &NodePoolId) -> Row {
    Row::ScaleRequest(ScaleRequestSnapshot {
        state: ScaleRequestState::Requested,
        data: ScaleRequestData {
            scale_id: scale_id.clone(),
            node_pool_id: pool_id.clone(),
            direction: ScaleDirection::Up,
            count: 1,
            for_request: Some(SchedulingRequestId(Uuid(mint()))),
            node_id: None,
            requested_at: timestamp(OffsetDateTime::now_utc()),
            answered_at: None,
            detail: None,
        },
    })
}

/// Acceptance 2, first half: `RecordNodeMachineFailed` for a `Provisioning` node of a pool moves
/// it `Gone`, and the pool's open scale request is `Refused` with the provider's reason; a scale
/// request of another pool stays `Requested`.
#[test]
fn a_failed_machine_takes_its_node_gone_and_refuses_its_pools_scale_request() {
    let cloud_id = CloudId(Uuid(mint()));
    let pool_id = NodePoolId(Uuid(mint()));
    let other_pool_id = NodePoolId(Uuid(mint()));
    let node_id = NodeId(Uuid(mint()));
    let scale_id = ScaleRequestId(Uuid(mint()));
    let other_scale_id = ScaleRequestId(Uuid(mint()));
    let node = Row::Node(NodeSnapshot {
        state: NodeState::Provisioning,
        data: NodeData {
            node_id: node_id.clone(),
            cloud_id: cloud_id.clone(),
            name: "build-1".to_owned(),
            zone: ZoneName("z1".to_owned()),
            node_pool_id: Some(pool_id.clone()),
            role: NodeRole::Worker,
            join_token_expires_at: timestamp(OffsetDateTime::now_utc() + time::Duration::hours(1)),
            join_token_used: false,
            isolation_facts: None,
            observed_at: None,
        },
    });
    let host = InProcess::start_seeded(vec![
        pool(&pool_id, &cloud_id, "build"),
        pool(&other_pool_id, &cloud_id, "batch"),
        node,
        scale_up(&scale_id, &pool_id),
        scale_up(&other_scale_id, &other_pool_id),
    ]);

    let answer = host
        .client()
        .command(
            "weft.infrastructure.RecordNodeMachineFailed",
            CONTROL_PLANE,
            json!({}),
            json!({"node_id": node_id.0 .0, "reason": "CapacityExhausted"}),
        )
        .expect("the control host answers");
    assert_eq!(
        answer.body["outcome"],
        json!("machine-failed"),
        "{}",
        answer.body
    );

    let ports = host.ports();
    let node = NodeStorage::get(&ports, &node_id).expect("the node");
    assert_eq!(node.state, NodeState::Gone);
    let refused = ScaleRequestStorage::get(&ports, &scale_id).expect("the pool's scale request");
    assert_eq!(
        (refused.state, refused.data.detail.as_deref()),
        (ScaleRequestState::Refused, Some("CapacityExhausted"))
    );
    let other =
        ScaleRequestStorage::get(&ports, &other_scale_id).expect("the other pool's scale request");
    assert_eq!(other.state, ScaleRequestState::Requested);
}
