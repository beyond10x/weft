//! The five goldens are accepted, with the digests cloudspec wrote, recomputed here.

use serde_json::{json, Value};
use weft_cloudspec::{
    canonical, digest, is_scope, is_workload, Placement, Submission, SCOPE_KIND, WORKLOAD_KINDS,
};

use crate::{bytes, golden, golden_value};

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
        "sha256:64385213c4fee2af137ba7da197d7a8a2cf18b5ca037f3d78ec8fe531ba40c85"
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

/// cloudspec a76f807 maps `pool-daemon` as a host process run as the deploying user (its command,
/// environment, two host-path volumes under `${home}`, its unix socket, FIFO and TCP port) and
/// both scope placements, and the three links on their carrier ports (`links[0]` to `links[2]`).
/// `node-daemon` is refused as a whole part (`weft_run_as_not_deployer`: it runs as `builder`), so
/// the links to it are refused too: `links[3]` (`weft_link_port_not_served`) and the data links
/// `links[4]`, `links[5]` (`weft_data_link_port`); `build-job` stays refused (shape job).
/// Since cloudspec 0319367 (`story:cloudspec-goldens-single-rules`) the parity of the two scopes
/// and pool-daemon's reload by `HUP` (`parts.pool-daemon.upgrade`) map; pool-daemon maps with loss,
/// without its `http` ready check (`parts.pool-daemon.checks.ready`, `weft_check_unsupported`).
#[test]
fn host_daemon_is_accepted_with_32_mapped_2_with_loss_and_7_refused_in_the_weft_step() {
    let s = accepted("host-daemon");
    assert_eq!(
        s.architecture_digest(),
        "sha256:df3a9619a26c1258933cfa107b15aa88e137c5e59051d18817721f540cb99eac"
    );
    assert_eq!(s.binding_digest(), NO_BINDING);
    assert_eq!(s.binding(), None);
    assert_eq!(
        weft_counts(&s),
        &json!({"mapped": 32, "mapped_with_loss": 2, "refused": 7})
    );
    let mapped = weft_objects(&s, "mapped");
    for object in [
        "parts.workstation.placement",
        "parts.build-node.placement",
        "parts.pool-daemon.ports[0]",
        "parts.pool-daemon.ports[1]",
        "parts.pool-daemon.ports[2]",
        "parts.pool-daemon.volumes[0]",
        "parts.pool-daemon.volumes[1]",
        "parts.pool-daemon.command",
        "parts.pool-daemon.run_as",
        "parts.pool-daemon.upgrade",
        "parts.pool-daemon.environment",
        "links[0]",
        "links[1]",
        "links[2]",
        "parity",
    ] {
        assert!(
            mapped.contains(&object),
            "{object} is not mapped: {mapped:?}"
        );
    }
    assert_eq!(
        weft_objects(&s, "mapped_with_loss"),
        ["parts.build-node.placement.lease", "parts.pool-daemon"]
    );
    assert_eq!(
        weft_objects(&s, "refused"),
        [
            "parts.pool-daemon.checks.ready",
            "parts.build-job",
            "parts.node-daemon",
            "parts.node-daemon.run_as",
            "links[3]",
            "links[4]",
            "links[5]"
        ]
    );
    assert_eq!(
        s.source_digest(),
        "sha256:1d4d7187594ceec9295915723853fca98080045380048c0cb512a87bdd6c7996"
    );
}

/// The process golden: host process `poold` in scope `node` (pool `build`) and `sweeper` in
/// scope `workstation` (host `workstation`), one per instance of `node`, naming `${instance}`;
/// since cloudspec a76f807 each runs as the deploying user, poold with a host-path volume, TCP
/// port `ssh` 2222, an egress `crates.io:443` and a place on the border, and `agentd` on
/// `workstation` with `${home}` and `${runtime_dir}` in its command, environment, volume and
/// socket paths. The data link `agentd -> poold` (`links[0]`) maps with loss on poold's ssh
/// port, `sweeper -> agentd` (`links[1]`) on agentd's socket. Since cloudspec 0319367
/// (`story:cloudspec-goldens-single-rules`) agentd also has limits, a CPU priority, a required and an
/// optional environment file (the optional one under `${home}`), a reload by `HUP` and an exec ready
/// check, and the scopes `workstation` and `node` hold a parity of `rustc_commit`; each maps.
/// Since cloudspec 5aa070f (`story:cloudspec-goldens-stop-rule`) agentd also has a stop rule over
/// what weft took before (a grace of 2 h, kill `mixed`), and it maps. Nothing is refused.
#[test]
fn process_is_accepted_with_nothing_refused_in_the_weft_step() {
    let s = accepted("process");
    assert_eq!(
        s.architecture_digest(),
        "sha256:09d2c30d4971639f74bb303a2fb15fcb0e7d401cea073b17a1ae8fbe6609ecd4"
    );
    assert_eq!(s.binding_digest(), NO_BINDING);
    assert_eq!(s.binding(), None);
    assert_eq!(s.architecture()["architecture"], "process");
    assert_eq!(
        weft_counts(&s),
        &json!({"mapped": 46, "mapped_with_loss": 2, "refused": 0})
    );
    assert_eq!(
        weft_objects(&s, "mapped_with_loss"),
        ["parts.node.placement.lease", "links[0]"]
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
        (&poold["stop"], &parts["agentd"]["stop"]),
        (
            &json!({"grace": "10s", "kill": "group"}),
            &json!({"grace": "2h", "kill": "mixed"})
        )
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
        "parts.poold.volumes[0]",
        "parts.poold.ports[0]",
        "parts.poold.egress[0]",
        "parts.poold.prestart[0]",
        "parts.poold.stop",
        "parts.agentd",
        "parts.agentd.run_as",
        "parts.agentd.ports[0]",
        "parts.agentd.ports[1]",
        "parts.agentd.egress[0]",
        "parts.agentd.volumes[0].host_path",
        "parts.agentd.command[0]",
        "parts.agentd.environment.AGENTD_SOCKET",
        "parts.agentd.limits",
        "parts.agentd.priority",
        "parts.agentd.environment_files[0]",
        "parts.agentd.environment_files[1]",
        "parts.agentd.environment_files[1].path",
        "parts.agentd.upgrade",
        "parts.agentd.checks.ready",
        "parts.agentd.stop",
        "parity",
        "links[1]",
        "border.poold",
    ] {
        assert!(
            mapped.contains(&object),
            "{object} is not mapped: {mapped:?}"
        );
    }
    assert_eq!(
        s.source_digest(),
        "sha256:d68fdb46c768975cd89967016f1e98093b9aec94df0f435bfccddcd6400349a7"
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
        "sha256:898516f1d9dd3db718cc298557b0b39f745095a83e2c2e15eb5fadb21645ee6b"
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

/// `story:cloudspec-parts-by-kind`, outcome 2: weft's one list of workload kinds is cloudspec's
/// block `workloads` (service, process, agent, frontend, snippet, ess_system). A part with no
/// `block` is a workload part by one of them and a scope part by `kind: scope`; a part that names
/// its `block` is told by it (`cloudspec-architecture/1`: an actor of kind `agent`, as the
/// host-daemon golden's `session`, is no workload).
#[test]
fn a_part_is_told_by_its_block_or_else_by_its_kind() {
    assert_eq!(
        WORKLOAD_KINDS,
        [
            "service",
            "process",
            "agent",
            "frontend",
            "snippet",
            "ess_system"
        ]
    );
    for kind in WORKLOAD_KINDS {
        let part = json!({"kind": kind});
        assert!(is_workload(&part), "{part}");
        assert!(!is_scope(&part), "{part}");
        let part = json!({"block": "workloads", "kind": kind});
        assert!(is_workload(&part), "{part}");
    }
    assert_eq!(SCOPE_KIND, "scope");
    for part in [json!({"kind": "scope"}), json!({"block": "scope"})] {
        assert!(is_scope(&part), "{part}");
        assert!(!is_workload(&part), "{part}");
    }
    let session = &golden_value("host-daemon")["architecture"]["parts"]["session"];
    assert_eq!(
        (&session["block"], &session["kind"]),
        (&json!("actors"), &json!("agent"))
    );
    for part in [
        session.clone(),
        json!({"kind": "human"}),
        json!({"kind": "volume"}),
        json!({}),
    ] {
        assert!(!is_workload(&part) && !is_scope(&part), "{part}");
    }
}

/// `story:cloudspec-parts-by-kind`: the host-daemon golden with its parts told by `kind` alone
/// (each `block` dropped, a scope part given `kind: scope`, as `cloudspec-architecture/2` writes
/// parts) places its scopes as the golden does, and a workload part is still no scope.
#[test]
fn the_placement_of_a_scope_part_told_by_kind_alone_is_read_by_name() {
    let mut doc = golden_value("host-daemon");
    for part in doc["architecture"]["parts"]
        .as_object_mut()
        .expect("parts")
        .values_mut()
    {
        let part = part.as_object_mut().expect("a part is an object");
        if part.remove("block") == Some(json!("scope")) {
            part.insert("kind".to_owned(), json!("scope"));
        }
    }
    doc["digests"]["architecture"] = json!(digest(canonical(&doc["architecture"]).as_bytes()));
    let s = Submission::read(&bytes(&doc)).unwrap_or_else(|r| panic!("refused: {r:?}"));
    assert_eq!(
        s.placement("workstation"),
        Some(Placement::Host("workstation".to_owned()))
    );
    assert_eq!(
        s.placement("build-node"),
        Some(Placement::Pool("build".to_owned()))
    );
    assert_eq!(s.placement("node-daemon"), None);
}
