//! The five goldens are accepted, with the digests cloudspec wrote, recomputed here.

use serde_json::{json, Value};
use weft_cloudspec::{canonical, digest, Placement, Submission};

use crate::golden;

/// `sha256:` of the canonical JSON `null`: the binding digest of a submission without a binding.
const NO_BINDING: &str = "sha256:74234e98afe7498fb5daf1f36ac2d78acc339464f950703b8c019892f982b90b";

fn accepted(name: &str) -> Submission {
    Submission::read(&golden(name)).unwrap_or_else(|r| panic!("{name} is refused: {r:?}"))
}

/// The counts of the last coverage step (the `generate weft` step).
fn weft_counts(s: &Submission) -> &Value {
    let steps = s.coverage()["steps"].as_array().expect("coverage.steps");
    let last = steps.last().expect("a coverage step");
    assert_eq!(last["step"], "generate weft");
    &last["counts"]
}

#[test]
fn snippet_is_accepted_with_the_digests_cloudspec_wrote() {
    let s = accepted("snippet");
    assert_eq!(
        s.architecture_digest(),
        "sha256:3ce513003eec18301050ec62932fdfdc45a7b4193d5e3b43c82a5a1cfa5c948f"
    );
    assert_eq!(s.binding_digest(), NO_BINDING);
    assert_eq!(
        digest(canonical(s.architecture()).as_bytes()),
        s.architecture_digest()
    );
    assert_eq!(s.binding(), None);
    assert_eq!(s.architecture()["architecture"], "hello");
    assert_eq!(
        weft_counts(&s),
        &json!({"mapped": 4, "mapped_with_loss": 0, "refused": 0})
    );
    assert_eq!(
        s.source_digest(),
        "sha256:d58f6b6cf43d2f0bb672a11c68c7bb51c0b848dbddf2b9ff999ee08567dfaead"
    );
}

#[test]
fn workstation_is_accepted_with_its_split_binding() {
    let s = accepted("workstation");
    assert_eq!(
        s.architecture_digest(),
        "sha256:436cf55bec6932566fc300e0941db8d14e9ecc4a8c8dc241f1d2a39c6484c551"
    );
    assert_eq!(
        s.binding_digest(),
        "sha256:975ed79dba0dfc05d83f4681faf90a15aad653a2ef4dc0b329033af751485e5f"
    );
    let binding = s.binding().expect("workstation has a binding");
    assert_eq!(binding["binding"], "split");
    assert_eq!(binding["architecture"], "workstation");
    assert_eq!(s.architecture()["architecture"], "workstation");
    let roles: Vec<&String> = binding["roles"]
        .as_object()
        .expect("binding.roles")
        .keys()
        .collect();
    assert_eq!(roles, ["agent-runtime"]);
    let parts = s.architecture()["parts"].as_object().expect("parts");
    let mut naming: Vec<&str> = parts
        .iter()
        .filter(|(_, p)| p["package"]["runtime"]["role"] == "agent-runtime")
        .map(|(n, _)| n.as_str())
        .collect();
    naming.sort();
    assert_eq!(naming, ["operator", "worker"]);
    assert_eq!(
        s.source_digest(),
        "sha256:ee10ee247b875d03f2d6ec520f833abe3cc0657aa3dbe3e53af372f0154e5245"
    );
}

/// The objects of the last coverage step with `status`, in the step's order.
fn weft_objects<'a>(s: &'a Submission, status: &str) -> Vec<&'a str> {
    let steps = s.coverage()["steps"].as_array().expect("coverage.steps");
    steps.last().expect("a coverage step")["entries"]
        .as_array()
        .expect("coverage entries")
        .iter()
        .filter(|entry| entry["status"] == status)
        .filter_map(|entry| entry["object"].as_str())
        .collect()
}

/// cloudspec 4510b4a maps `node-daemon` as a host process (its command and run_as) and both
/// scope placements; `pool-daemon` is refused as a whole part (a field weft would drop, its
/// socket ports), and so is the process of shape job, `build-job`.
#[test]
fn host_daemon_is_accepted_with_14_mapped_and_24_refused_in_the_weft_step() {
    let s = accepted("host-daemon");
    assert_eq!(
        s.architecture_digest(),
        "sha256:df3a9619a26c1258933cfa107b15aa88e137c5e59051d18817721f540cb99eac"
    );
    assert_eq!(s.binding_digest(), NO_BINDING);
    assert_eq!(s.binding(), None);
    assert_eq!(
        weft_counts(&s),
        &json!({"mapped": 14, "mapped_with_loss": 1, "refused": 24})
    );
    let mapped = weft_objects(&s, "mapped");
    for object in [
        "parts.workstation.placement",
        "parts.build-node.placement",
        "parts.node-daemon",
        "parts.node-daemon.command",
        "parts.node-daemon.run_as",
    ] {
        assert!(
            mapped.contains(&object),
            "{object} is not mapped: {mapped:?}"
        );
    }
    let refused = weft_objects(&s, "refused");
    for object in ["parts.pool-daemon", "parts.build-job"] {
        assert!(
            refused.contains(&object),
            "{object} is not refused: {refused:?}"
        );
    }
    assert_eq!(
        s.source_digest(),
        "sha256:dcc9094382e1632b6d4dea64977ae6a41907ab4f3d6cfb86a8c7223c3b6207de"
    );
}

/// The process golden: host process `poold` in scope `node` (pool `build`) and `sweeper` in
/// scope `workstation` (host `workstation`), one per instance of `node`, naming `${instance}`;
/// nothing is refused.
#[test]
fn process_is_accepted_with_nothing_refused_in_the_weft_step() {
    let s = accepted("process");
    assert_eq!(
        s.architecture_digest(),
        "sha256:c788d845ca259c7b6565d3f4d4d0d304fd426cb162581fdf0f90fa1c699d9d9d"
    );
    assert_eq!(s.binding_digest(), NO_BINDING);
    assert_eq!(s.binding(), None);
    assert_eq!(s.architecture()["architecture"], "process");
    assert_eq!(
        weft_counts(&s),
        &json!({"mapped": 19, "mapped_with_loss": 1, "refused": 0})
    );
    let parts = &s.architecture()["parts"];
    let poold = &parts["poold"];
    assert_eq!(
        (&poold["kind"], &poold["shape"], &poold["in"]),
        (&json!("process"), &json!("daemon"), &json!("node"))
    );
    let sweeper = &parts["sweeper"];
    assert_eq!(
        (&sweeper["kind"], &sweeper["in"], &sweeper["per"]),
        (&json!("process"), &json!("workstation"), &json!("node"))
    );
    assert_eq!(
        s.placement("node"),
        Some(Placement::Pool("build".to_owned()))
    );
    assert_eq!(
        s.placement("workstation"),
        Some(Placement::Host("workstation".to_owned()))
    );
    let mapped = weft_objects(&s, "mapped");
    for object in [
        "parts.sweeper.per",
        "parts.sweeper.command[3]",
        "parts.sweeper.environment.POOLD_NODE",
    ] {
        assert!(
            mapped.contains(&object),
            "{object} is not mapped: {mapped:?}"
        );
    }
    assert_eq!(
        s.source_digest(),
        "sha256:f108204adff67e6842a2865659f49e9f0f02b4f7a52654eb8577abd9baa478f2"
    );
}

/// The workload-config golden: a service and an agent, each refused as a whole (weft runs
/// neither kind), with their text environment and arguments mapped and every secret refused.
#[test]
fn workload_config_is_accepted_with_9_refused_in_the_weft_step() {
    let s = accepted("workload-config");
    assert_eq!(
        s.architecture_digest(),
        "sha256:c873867ecfbcc475f85568c796160aead261bec36bde38f1e679f412608d3cee"
    );
    assert_eq!(s.binding_digest(), NO_BINDING);
    assert_eq!(s.binding(), None);
    assert_eq!(s.architecture()["architecture"], "workload-config");
    assert_eq!(
        weft_counts(&s),
        &json!({"mapped": 5, "mapped_with_loss": 0, "refused": 9})
    );
    assert_eq!(
        weft_objects(&s, "mapped"),
        [
            "parts.shop",
            "parts.api.environment",
            "parts.api.args",
            "parts.assistant.environment",
            "parts.assistant.args"
        ]
    );
    let refused = weft_objects(&s, "refused");
    assert!(refused.contains(&"parts.api"), "{refused:?}");
    assert!(refused.contains(&"parts.assistant"), "{refused:?}");
    assert_eq!(
        s.source_digest(),
        "sha256:bb92833358e73bec3e12aea389c0e395f328c37d7f6e42bc42ec811397916a78"
    );
}

#[test]
fn the_digest_does_not_depend_on_the_files_layout() {
    // The same document written compactly is another file with the same member digests.
    let doc: Value = serde_json::from_slice(&golden("workstation")).expect("JSON");
    let compact = serde_json::to_vec(&doc).expect("serializes");
    let a = accepted("workstation");
    let b = Submission::read(&compact).expect("the compact copy is accepted");
    assert_eq!(a.architecture_digest(), b.architecture_digest());
    assert_eq!(a.binding_digest(), b.binding_digest());
    assert_ne!(a.source_digest(), b.source_digest());
    assert_eq!(b.source_digest(), digest(&compact));
}

#[test]
fn canonical_json_sorts_keys_by_their_utf8_bytes_with_no_white_space() {
    let v: Value = serde_json::from_str(
        r#"{ "b": 1, "a": [ {"é": null, "z": "x\"y", "Z": 1.5} ], "B": true }"#,
    )
    .expect("JSON");
    assert_eq!(
        canonical(&v),
        r#"{"B":true,"a":[{"Z":1.5,"z":"x\"y","é":null}],"b":1}"#
    );
    assert_eq!(canonical(&Value::Null), "null");
    assert_eq!(digest(b"null"), NO_BINDING);
}

/// `story:slot-node-pool-placement`: the host-daemon golden places scope `workstation` on host
/// `workstation` and scope `build-node` on pool `build`; its scope-less keys, a workload part and
/// an unknown key have no placement.
#[test]
fn the_placement_of_a_scope_part_is_read_by_name() {
    let s = accepted("host-daemon");
    assert_eq!(
        s.placement("workstation"),
        Some(Placement::Host("workstation".to_owned()))
    );
    assert_eq!(
        s.placement("build-node"),
        Some(Placement::Pool("build".to_owned()))
    );
    assert_eq!(s.placement("node-daemon"), None);
    assert_eq!(s.placement("no-such-part"), None);
    assert_eq!(accepted("snippet").placement("jobs"), None);
}
