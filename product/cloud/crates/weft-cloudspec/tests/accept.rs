//! The six goldens are accepted, with the digests cloudspec wrote, recomputed here.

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
        "sha256:1b66e6c26729fa5abbc146831441f5dc7faaddd796e8dee33f9af87280f69764"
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
        "sha256:cce9243d7595e1aa31adb9d5a99315aaf9aa1f19fedbc962f59649c24c3fe33f"
    );
}

#[test]
fn workstation_is_accepted_with_its_split_binding() {
    let s = accepted("workstation");
    assert_eq!(
        s.architecture_digest(),
        "sha256:232ac5a6d11b638a4022606b1afd0b5394f79a9a0bea8d9893ee29a85ad0a0ef"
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
        weft_counts(&s),
        &json!({"mapped": 4, "mapped_with_loss": 0, "refused": 34})
    );
    // Since cloudspec 08fb5d0 (`story:cloudspec-goldens-ports`): the fields that need a runtime
    // port weft's target does not serve, each inside a part the coverage refuses as a whole.
    assert_eq!(
        not_served(&s),
        [
            ("parts.tree.per", "volumes"),
            ("parts.builds.image", "images"),
            ("parts.gateway.image", "images"),
            ("parts.operator.package", "images"),
            ("parts.worker.package", "images"),
            ("parts.core.image", "images"),
            ("parts.builds.secrets", "secret-store"),
            ("parts.gateway.secrets", "secret-store"),
            ("parts.operator.secrets", "secret-store"),
            ("parts.worker.secrets", "secret-store"),
            ("parts.core.secrets", "secret-store"),
        ]
    );
    assert_inside_refused_parts(&s);
    // Since cloudspec a910c53 (`story:weft-managed-services`) generate weft serves the port
    // managed-services: the gateway's need on model_endpoint, which no part provides and whose
    // player the split binding does not name, is refused by name as contract_unbound.
    let steps = s.coverage()["steps"].as_array().expect("coverage.steps");
    let unbound: Vec<&str> = steps.last().expect("a coverage step")["entries"]
        .as_array()
        .expect("coverage entries")
        .iter()
        .filter(|entry| entry["rule"] == "contract_unbound")
        .filter_map(|entry| entry["object"].as_str())
        .collect();
    assert_eq!(unbound, ["parts.gateway.needs[0]"]);
    assert_eq!(
        s.source_digest(),
        "sha256:00b517c5e367b21366a2d1d2b40ebc152d626a19c8bd6554f2e8e7a1974b025a"
    );
}

/// The `(object, port)` of each `port_not_served` entry of the last coverage step, in the step's
/// order (`story:cloudspec-goldens-ports`): a field of a part that needs a runtime port weft's
/// target does not serve. Each such entry is `refused`, so the apply reads its object as every
/// refused object (`weft-bin` `cloudspec_apply.rs`, `Refused`).
fn not_served(s: &Submission) -> Vec<(&str, &str)> {
    let steps = s.coverage()["steps"].as_array().expect("coverage.steps");
    steps.last().expect("a coverage step")["entries"]
        .as_array()
        .expect("coverage entries")
        .iter()
        .filter(|entry| entry["rule"] == "port_not_served")
        .map(|entry| {
            assert_eq!(entry["status"], "refused", "{entry}");
            (
                entry["object"].as_str().expect("an object"),
                entry["port"].as_str().expect("a port"),
            )
        })
        .collect()
}

/// Each `port_not_served` object of `s` lies inside a part (`parts.<key>.<field>`) the coverage
/// refuses as a whole, so none of them reaches a workload in these goldens.
fn assert_inside_refused_parts(s: &Submission) {
    let refused = weft_objects(s, "refused");
    for (object, _) in not_served(s) {
        let mut path = object.splitn(3, '.');
        let part = format!(
            "{}.{}",
            path.next().expect("parts"),
            path.next().expect("a key")
        );
        assert!(path.next().is_some(), "{object} names a field of a part");
        assert!(
            refused.contains(&part.as_str()),
            "{object}: {part} is mapped"
        );
    }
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
        "sha256:69ef8f88f5ea04f73e5a7a6882ed2b127475e5ea600cb4857ee9b9aef3f610cc"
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
        "sha256:79e3bb1fb4f70ff01c9495a4307a083aa1d1f24905460128d615867a61f3f4ed"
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
        "sha256:9415e76b41dbe39262b10a606a5736ee9caed4795bb09205cbb1f361d36b6ec3"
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
        "sha256:040ac92b744ba15587e10ba9eb0891b7dc76e358747427ec3654a433e80d632a"
    );
}

/// The workload-config golden: a service and an agent, each refused as a whole (weft runs
/// neither kind), with their text environment and arguments mapped and every secret refused.
/// Since cloudspec 08fb5d0 (`story:cloudspec-goldens-ports`) the coverage also refuses the fields
/// that need a runtime port weft's target does not serve: each part's image or package (`images`)
/// and its environment and secret files (`secret-store`); 15 refused.
#[test]
fn workload_config_is_accepted_with_15_refused_in_the_weft_step() {
    let s = accepted("workload-config");
    assert_eq!(
        s.architecture_digest(),
        "sha256:d62e3ba9dd5594eccee8abcbc8c1b933850d8185e0ce4215d4871cedd96abff5"
    );
    assert_eq!(s.binding_digest(), NO_BINDING);
    assert_eq!(s.binding(), None);
    assert_eq!(s.architecture()["architecture"], "workload-config");
    assert_eq!(
        weft_counts(&s),
        &json!({"mapped": 5, "mapped_with_loss": 0, "refused": 15})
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
        not_served(&s),
        [
            ("parts.api.image", "images"),
            ("parts.assistant.package", "images"),
            ("parts.api.environment", "secret-store"),
            ("parts.api.secret_files", "secret-store"),
            ("parts.assistant.environment", "secret-store"),
            ("parts.assistant.secret_files", "secret-store"),
        ]
    );
    assert_inside_refused_parts(&s);
    assert_eq!(
        s.source_digest(),
        "sha256:d80e02da85d8c2919e03e0c590d4eeb79cf06d8086c627a3dc8c808de8bcde87"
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

/// cloudspec 0b54f0c, unchanged at 74a1185 (`story:local-model-runtime`,
/// `story:binding-environment`): the model-gateway-host golden carries its binding `model-gateway-host-a`, which gives each of the
/// three processes (gateway, local-models, pool) its command, the pool its environment file and
/// local-models the variable `MODELS_DIR`; cloudspec maps all 25 objects, the three commands, the
/// pool's environment file and the variable with `source: binding`, and writes the variable into
/// the part's `environment`.
#[test]
fn model_gateway_host_is_accepted_with_its_binding_and_25_mapped() {
    let s = accepted("model-gateway-host");
    assert_eq!(
        s.architecture_digest(),
        "sha256:84a09c4d75c43ae2fa0de605a1b85728491cf0008c4967b106704fef235d6089"
    );
    assert_eq!(
        s.binding_digest(),
        "sha256:e7d54c37b5ae7dfa9ff38ddd447520e480679c0a76b340f051087b9eef75a487"
    );
    let binding = s.binding().expect("model-gateway-host has a binding");
    assert_eq!(binding["binding"], "model-gateway-host-a");
    assert_eq!(
        binding["programs"]["pool"]["environment_files"],
        json!(["/etc/example/pool.env"])
    );
    assert_eq!(
        binding["programs"]["local-models"]["environment"],
        json!({"MODELS_DIR": "/srv/example/models"})
    );
    assert_eq!(
        s.architecture()["parts"]["local-models"]["environment"],
        json!({"MODELS_DIR": "/srv/example/models"})
    );
    assert_eq!(
        weft_counts(&s),
        &json!({"mapped": 25, "mapped_with_loss": 0, "refused": 0})
    );
    let steps = s.coverage()["steps"].as_array().expect("coverage.steps");
    let mut from_binding: Vec<&str> = steps.last().expect("a coverage step")["entries"]
        .as_array()
        .expect("coverage entries")
        .iter()
        .filter(|entry| entry["source"] == "binding")
        .filter_map(|entry| entry["object"].as_str())
        .collect();
    from_binding.sort_unstable();
    assert_eq!(
        from_binding,
        [
            "parts.gateway.command",
            "parts.local-models.command",
            "parts.local-models.environment.MODELS_DIR",
            "parts.pool.command",
            "parts.pool.environment_files[0]"
        ]
    );
    assert_eq!(
        s.placement("workstation"),
        Some(Placement::Host("workstation".to_owned()))
    );
    assert_eq!(
        s.source_digest(),
        "sha256:05fdc6d9a140ac0c2259ee56c5f4eb1c1d43ef039a6cfecff99e58f96d17330b"
    );
}

/// The six goldens, by short name.
const GOLDENS: [&str; 6] = [
    "snippet",
    "workstation",
    "host-daemon",
    "process",
    "workload-config",
    "model-gateway-host",
];

/// `story:cloudspec-goldens-kind-only`: cloudspec 84663ec writes `cloudspec-architecture/2`, and
/// every part of every golden names one `kind` and no `block`. weft's one list of workload kinds
/// (service, process, agent, frontend, snippet, ess_system) tells a workload part, `kind: scope`
/// the scope part; any other kind (the host-daemon golden's actor `session` is `remote_agent`)
/// or none is neither.
#[test]
fn a_part_is_told_by_its_kind_alone() {
    for name in GOLDENS {
        let doc = golden_value(name);
        assert_eq!(
            doc["architecture"]["format"], "cloudspec-architecture/2",
            "{name}"
        );
        for (key, part) in doc["architecture"]["parts"].as_object().expect("parts") {
            assert!(
                part["kind"].is_string(),
                "{name}: parts.{key} names no kind"
            );
            assert_eq!(part.get("block"), None, "{name}: parts.{key} names a block");
        }
    }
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
    }
    assert_eq!(SCOPE_KIND, "scope");
    let part = json!({"kind": "scope"});
    assert!(is_scope(&part) && !is_workload(&part), "{part}");
    let session = &golden_value("host-daemon")["architecture"]["parts"]["session"];
    assert_eq!(session["kind"], "remote_agent");
    for part in [
        session.clone(),
        json!({"kind": "human"}),
        json!({"kind": "volume"}),
        json!({"kind": "model"}),
        json!({}),
    ] {
        assert!(!is_workload(&part) && !is_scope(&part), "{part}");
    }
}

/// `story:cloudspec-goldens-kind-only`, outcome 3: `cloudspec-architecture/2` refuses `block`,
/// and weft does not read it: a part is told by its `kind` whatever `block` it names, and a part
/// with a `block` and no `kind` is neither a workload nor a scope.
#[test]
fn a_part_that_names_a_block_is_read_by_its_kind_alone() {
    for part in [json!({"block": "workloads"}), json!({"block": "scope"})] {
        assert!(!is_workload(&part) && !is_scope(&part), "{part}");
    }
    let part = json!({"block": "actors", "kind": "process"});
    assert!(is_workload(&part), "{part}");
    let part = json!({"block": "workloads", "kind": "remote_agent"});
    assert!(!is_workload(&part), "{part}");
    let part = json!({"block": "workloads", "kind": "scope"});
    assert!(is_scope(&part) && !is_workload(&part), "{part}");

    // The host-daemon golden with scope `workstation` told by `block: scope` instead of its kind
    // has no placement there; scope `build-node` with a `block: workloads` beside its kind keeps
    // its pool.
    let mut doc = golden_value("host-daemon");
    let parts = &mut doc["architecture"]["parts"];
    let workstation = parts["workstation"].as_object_mut().expect("a part");
    workstation.remove("kind");
    workstation.insert("block".to_owned(), json!("scope"));
    parts["build-node"]["block"] = json!("workloads");
    doc["digests"]["architecture"] = json!(digest(canonical(&doc["architecture"]).as_bytes()));
    let s = Submission::read(&bytes(&doc)).unwrap_or_else(|r| panic!("refused: {r:?}"));
    assert_eq!(s.placement("workstation"), None);
    assert_eq!(
        s.placement("build-node"),
        Some(Placement::Pool("build".to_owned()))
    );
}
