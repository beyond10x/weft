//! The control host serves one placement (cloudspec 00cddb2,
//! `story:infra-machine-failed-placement`): the setting `placement` of component `weft-control`,
//! which the control host takes as `--placement`. `weft.infrastructure.CreateCloud` answers
//! `placement-not-served` for a cloud of another placement, and creates nothing.

use serde_json::json;
use weft_testkit::steps::OPERATOR;
use weft_testkit::{ControlHost, PLACEMENT};

/// `CreateCloud` as ClusterOperator with `placement`: the answer's status and body.
fn create_cloud(host: &ControlHost, placement: &str) -> (u16, serde_json::Value) {
    let answer = host
        .client()
        .command(
            "weft.infrastructure.CreateCloud",
            OPERATOR,
            json!({}),
            json!({
                "name": "edge",
                "placement": placement,
                "policy": {"minimum_isolation": "Container"},
            }),
        )
        .expect("the control host answers");
    (answer.status, answer.body)
}

/// Acceptance 2, second half: a control host that serves `Hosts` answers `CreateCloud` of an
/// `Aws` cloud with `placement-not-served` (`PlacementNotServed`) and publishes nothing; a cloud
/// of its own placement is created.
#[test]
fn a_cloud_of_a_placement_the_control_host_does_not_serve_is_refused() {
    assert_eq!(PLACEMENT, "Hosts");
    let host = ControlHost::start();

    // An `external:` refusal answers 502, as the generated routes map it.
    let (status, body) = create_cloud(&host, "Aws");
    assert_eq!(
        (status, body["outcome"].clone(), body["error"].clone()),
        (
            502,
            json!("placement-not-served"),
            json!("weft.infrastructure.PlacementNotServed")
        ),
        "{body}"
    );
    assert!(
        body["published"].as_array().is_none_or(Vec::is_empty),
        "{body}"
    );

    let (status, body) = create_cloud(&host, PLACEMENT);
    assert!((200..300).contains(&status), "{status} {body}");
    assert_eq!(body["outcome"], json!("created"), "{body}");
}
