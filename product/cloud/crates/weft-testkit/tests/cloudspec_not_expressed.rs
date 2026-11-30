//! A coverage entry of status `not_expressed` (cloudspec c1b38be, `story:cloudspec-pin-a8e1de6`):
//! an object the source holds and cloudspec does not express yet, with its `reason` and, when one
//! is known, the `gap` that will express it. It is no refusal: the apply goes on. weft applies
//! nothing of it, as cloudspec leaves it out of what the step writes, and the apply's answer lists
//! each such entry of every step of the coverage, in the coverage's order, under `not_expressed`.
//! No network, no cloudspec binary.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use weft_impl::behaviour::WorkloadStorage;
use weft_impl::Ports;
use weft_testkit::cloudspec::{self, ProcessWorld};
use weft_testkit::ControlHost;

/// `bytes`, a submission, with a step `translate agenticspec` before its own holding one
/// `not_expressed` entry with no gap, and one `not_expressed` entry with a gap in its own step for
/// each of `objects` (the coverage is not under a digest).
fn not_expressed(bytes: &[u8], objects: &[&str]) -> Vec<u8> {
    let mut doc: Value = serde_json::from_slice(bytes).expect("the submission is JSON");
    let steps = doc["coverage"]["steps"]
        .as_array_mut()
        .expect("coverage steps");
    for object in objects {
        steps[0]["entries"]
            .as_array_mut()
            .expect("coverage entries")
            .push(json!({
                "gap": "gap:test-accelerators",
                "note": "a test entry",
                "object": object,
                "reason": "weft does not express this yet",
                "status": "not_expressed",
            }));
    }
    steps.insert(
        0,
        json!({
            "step": "translate agenticspec",
            "status": "mapped_with_loss",
            "source": {"format": "agenticspec-deployment/1", "digest": "sha256:00"},
            "counts": {"mapped": 0, "mapped_with_loss": 0, "refused": 0, "not_expressed": 1},
            "entries": [{
                "note": "a test entry",
                "object": "architecture.document.parts.daemon.claims.accelerators",
                "reason": "cloudspec does not express accelerators yet",
                "status": "not_expressed",
            }],
        }),
    );
    serde_json::to_vec_pretty(&doc).expect("a JSON value writes")
}

/// `story:cloudspec-pin-a8e1de6`, Acceptance 2. A process part with the variables `POOLD_LOG`
/// and `POOLD_GPU`, whose coverage marks `parts.daemon.environment.POOLD_GPU` `not_expressed` and
/// whose translation step marks a source object `not_expressed`, is applied (`202`, the part
/// `daemon` rolled out): its workload runs with `POOLD_LOG` alone, and the answer's
/// `not_expressed` lists both entries with their step, reason and gap.
#[test]
fn a_not_expressed_entry_is_left_out_listed_in_the_answer_and_the_apply_goes_on() {
    let mut host = ControlHost::start();
    let client = host.client();
    let world = ProcessWorld::new(&client);
    let mut part = cloudspec::process_part();
    part["environment"] = json!({"POOLD_LOG": "info", "POOLD_GPU": "1"});
    let bytes = not_expressed(
        &cloudspec::submission_with_part("daemon", &part),
        &["parts.daemon.environment.POOLD_GPU"],
    );
    let answer = world.apply(&client, &bytes);
    assert_eq!(answer.status, 202, "{}", answer.body);
    let parts: Vec<&str> = answer.body["parts"]
        .as_array()
        .expect("parts")
        .iter()
        .filter_map(|part| part["part"].as_str())
        .collect();
    assert_eq!(parts, ["daemon"], "{}", answer.body);
    assert_eq!(
        answer.body["not_expressed"],
        json!([
            {
                "step": "translate agenticspec",
                "object": "architecture.document.parts.daemon.claims.accelerators",
                "reason": "cloudspec does not express accelerators yet",
            },
            {
                "step": "generate weft",
                "object": "parts.daemon.environment.POOLD_GPU",
                "reason": "weft does not express this yet",
                "gap": "gap:test-accelerators",
            },
        ]),
        "{}",
        answer.body
    );

    host.stop();
    let ports = Ports::open(&host.state_path()).expect("the state file opens");
    let environment: Vec<BTreeMap<String, String>> = WorkloadStorage::list(&ports)
        .into_iter()
        .filter(|row| row.data.component.0 == "daemon")
        .map(|row| row.data.processes[0].environment.clone())
        .collect();
    assert_eq!(
        environment,
        [BTreeMap::from([(
            "POOLD_LOG".to_owned(),
            "info".to_owned()
        )])]
    );
}

/// The answer of an apply whose coverage holds no `not_expressed` entry lists none: its
/// `not_expressed` is an empty list.
#[test]
fn an_apply_without_a_not_expressed_entry_lists_none() {
    let host = ControlHost::start();
    let client = host.client();
    let world = ProcessWorld::new(&client);
    let answer = world.apply(
        &client,
        &cloudspec::submission_with_part("daemon", &cloudspec::process_part()),
    );
    assert_eq!(answer.status, 202, "{}", answer.body);
    assert_eq!(answer.body["not_expressed"], json!([]), "{}", answer.body);
}
