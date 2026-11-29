//! `weft.infrastructure.RecordNodeMachineFailed` (cloudspec 00cddb2,
//! `story:infra-machine-failed-placement`): the control plane records that the provider could not
//! make a provisioning node's machine. The node goes `Gone` and its pool keeps the provider's
//! reason (`machine_failure`, cloudspec 74a1185). The level step of component `control`
//! (`weft.scheduling.ScaleRequestsOfFailedPools` -> `weft.scheduling.RecordScaleRefused` as
//! ControlPlane, `story:level-steps`), which the control host's controllers run on each tick
//! (`weft_controllers::scale_refusal`), refuses each open scale request of such a pool with that
//! reason as its detail.

use serde_json::json;
use time::OffsetDateTime;
use weft_impl::behaviour::{NodePoolStorage, NodeStorage, ScaleRequestStorage};
use weft_impl::context::{mint, timestamp};
use weft_impl::Row;
use weft_testkit::steps::CONTROL_PLANE;
use weft_testkit::InProcess;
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

/// A fixed pool `pool_id` of `cloud_id` in zone `z1`, asked to hold one node, with the machine
/// failure `machine_failure`.
fn pool(
    pool_id: &NodePoolId,
    cloud_id: &CloudId,
    name: &str,
    machine_failure: Option<&str>,
) -> Row {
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
            machine_failure: machine_failure.map(str::to_owned),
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
        pool(&pool_id, &cloud_id, "build", None),
        pool(&other_pool_id, &cloud_id, "batch", None),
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
    let failed = NodePoolStorage::get(&ports, &pool_id).expect("the pool");
    assert_eq!(
        failed.data.machine_failure.as_deref(),
        Some("CapacityExhausted")
    );

    host.host().tick();
    let refused = ScaleRequestStorage::get(&ports, &scale_id).expect("the pool's scale request");
    assert_eq!(
        (refused.state, refused.data.detail.as_deref()),
        (ScaleRequestState::Refused, Some("CapacityExhausted"))
    );
    let other =
        ScaleRequestStorage::get(&ports, &other_scale_id).expect("the other pool's scale request");
    assert_eq!(other.state, ScaleRequestState::Requested);
}

/// The level step reads the pool, not the event (cloudspec 74a1185, `story:level-steps`): a
/// scale-up open for a pool that holds a machine failure is refused on the next tick, as the
/// ControlPlane, with the pool's reason. A scale-down of that pool makes no machine and is not
/// refused (cloudspec a910c53, `story:step-refusal-record`: the view lists direction `Up` only);
/// a request of a pool with no machine failure stays `Requested`, and a second tick sends nothing.
#[test]
fn a_tick_refuses_each_open_scale_up_of_a_pool_that_holds_a_machine_failure() {
    let cloud_id = CloudId(Uuid(mint()));
    let failed_pool = NodePoolId(Uuid(mint()));
    let healthy_pool = NodePoolId(Uuid(mint()));
    let up = ScaleRequestId(Uuid(mint()));
    let down = ScaleRequestId(Uuid(mint()));
    let healthy = ScaleRequestId(Uuid(mint()));
    let Row::ScaleRequest(mut scale_down) = scale_up(&down, &failed_pool) else {
        unreachable!("scale_up writes a scale request");
    };
    scale_down.data.direction = ScaleDirection::Down;
    let host = InProcess::start_seeded(vec![
        pool(&failed_pool, &cloud_id, "build", Some("QuotaExceeded")),
        pool(&healthy_pool, &cloud_id, "batch", None),
        scale_up(&up, &failed_pool),
        Row::ScaleRequest(scale_down),
        scale_up(&healthy, &healthy_pool),
    ]);

    let seq = host.last_seq();
    host.host().tick();
    let ports = host.ports();
    let row = ScaleRequestStorage::get(&ports, &up).expect("the scale-up");
    assert_eq!(
        (row.state, row.data.detail.as_deref()),
        (ScaleRequestState::Refused, Some("QuotaExceeded"))
    );
    let kept_down = ScaleRequestStorage::get(&ports, &down).expect("the scale-down");
    assert_eq!(
        (kept_down.state, kept_down.data.detail.as_deref()),
        (ScaleRequestState::Requested, None),
        "a scale-down of a pool with a machine failure is not refused"
    );
    let kept = ScaleRequestStorage::get(&ports, &healthy).expect("the healthy pool's request");
    assert_eq!(kept.state, ScaleRequestState::Requested);
    let sent: Vec<_> = host
        .log_after(seq)
        .into_iter()
        .filter(|line| {
            line["kind"] == json!("request")
                && line["operation"] == json!("weft.scheduling.RecordScaleRefused")
        })
        .collect();
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert!(
        sent.iter()
            .all(|line| line["actor"] == json!("weft.actors.ControlPlane")),
        "{sent:?}"
    );

    let seq = host.last_seq();
    host.host().tick();
    assert!(
        !host
            .log_after(seq)
            .iter()
            .any(|line| line["operation"] == json!("weft.scheduling.RecordScaleRefused")),
        "a second tick refused again"
    );
}
