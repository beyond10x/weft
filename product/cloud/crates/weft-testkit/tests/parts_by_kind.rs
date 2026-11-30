//! A part told by its `kind` alone (`story:cloudspec-parts-by-kind`,
//! `story:cloudspec-goldens-kind-only`): cloudspec's `cloudspec-architecture/2` names one `kind:`
//! per part and no `block:`. weft takes a part of each of the six workload kinds as a workload and
//! a part of kind `scope` as a scope, and reads no `block:`: an architecture whose parts name a
//! `block:` against their kind applies the same. No network, no cloudspec binary.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use weft_impl::behaviour::WorkloadStorage;
use weft_impl::Ports;
use weft_testkit::cloudspec::{self, ProcessWorld};
use weft_testkit::steps;
use weft_testkit::ControlHost;
use weft_types::workloads::{PackageKind, WorkloadData};

use crate::cloudspec_goldens::{seed_placement, selector_values};

/// The workload kinds (`weft_cloudspec::WORKLOAD_KINDS`), each the kind of one part of [`architecture`] (the scope
/// `site` beside them): the part's key and kind.
const PARTS: [(&str, &str); 6] = [
    ("svc", "service"),
    ("runner", "process"),
    ("assistant", "agent"),
    ("web", "frontend"),
    ("job", "snippet"),
    ("ess", "ess_system"),
];

/// The digest of the image of the service part `svc`.
const SVC_IMAGE: &str = "sha256:5e2a7b4c1d3f6a8b0c9d2e1f4a3b5c7d9e8f0a2b4c6d5e7f9a8b0c1d3e2f4a5b";

/// An architecture with one part of each workload kind, as `cloudspec-architecture/2` writes it
/// (each part one `kind`, no `block`): the scope `site` on host `workstation`; the process part
/// `runner` in it, serving TCP port `p`; the snippet part `job`; the service part `svc`, its image
/// by [`SVC_IMAGE`] at isolation `container` (`story:cloudspec-service-parts`); a part of each
/// other kind serving one TCP port. Links go from `runner` to the port of each of those four and
/// from `svc` to `runner`'s, each by `to_port`, so each is admitted only when its target serves
/// that port.
fn architecture() -> Value {
    let served = |kind: &str, name: &str, port: i64| json!({"kind": kind, "ports": [{"name": name, "port": port}]});
    let mut svc = served("service", "http", 8080);
    svc["image"] = json!(format!("registry.example/svc@{SVC_IMAGE}"));
    svc["isolation"] = json!("container");
    let link = |from: &str, to: &str, to_port: &str| json!({"from": from, "to": to, "carries": "calls", "to_port": to_port});
    json!({
        "format": "cloudspec-architecture/2",
        "architecture": "kinds",
        "parts": {
            "site": {"kind": "scope", "placement": {"host": "workstation"}},
            "runner": {
                "kind": "process",
                "in": "site",
                "isolation": "none",
                "shape": "daemon",
                "run_as": {"user": "deployer"},
                "command": ["runner", "serve"],
                "ports": [{"name": "p", "port": 7001}],
            },
            "job": {
                "kind": "snippet",
                "command": ["sh", "-c", "echo hello"],
            },
            "svc": svc,
            "assistant": served("agent", "a2a", 8081),
            "web": served("frontend", "site", 8082),
            "ess": served("ess_system", "events", 8083),
        },
        "links": [
            link("runner", "svc", "http"),
            link("runner", "assistant", "a2a"),
            link("runner", "web", "site"),
            link("runner", "ess", "events"),
            link("svc", "runner", "p"),
        ],
    })
}

/// What one apply of `bytes` made: the answer's status, its parts, its links as `(from, to, port,
/// to_port)`, and the workloads by part.
type Applied = (
    u16,
    Vec<String>,
    Vec<(String, String, i64, String)>,
    BTreeMap<String, WorkloadData>,
);

/// `bytes` submitted, planned, made `Ready` and applied on a control host of its own with the
/// process, snippet and container runtimes, the image of `svc` and the node `workstation`: what
/// the apply made.
fn apply(bytes: &[u8]) -> Applied {
    let host = ControlHost::start();
    let client = host.client();
    let world = ProcessWorld::new(&client);
    steps::register_artifact(&client, &world.caller, &world.scope_id);
    steps::register_runtime(&client, &["Snippet"]);
    cloudspec::register_image_artifact(&client, &world.caller, &world.scope_id, SVC_IMAGE);
    cloudspec::register_container_runtime(&client);
    let (mut host, _pool) = seed_placement(host);
    let answer = world.apply(&host.client(), bytes);
    let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    let parts = answer.body["parts"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|part| text(&part["part"]))
        .collect();
    let links = answer.body["links"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|link| {
            (
                text(&link["from"]),
                text(&link["to"]),
                link["port"].as_i64().unwrap_or_default(),
                text(&link["to_port"]),
            )
        })
        .collect();
    host.stop();
    let ports = Ports::open(&host.state_path()).expect("the state file opens");
    let workloads = WorkloadStorage::list(&ports)
        .into_iter()
        .map(|row| (row.data.component.0.clone(), row.data))
        .collect();
    (answer.status, parts, links, workloads)
}

/// [`architecture`] with a `block` against its kind on every part, as `cloudspec-architecture/1`
/// named blocks: `actors` on each workload part, `resources` on the scope `site`. weft reads only
/// `kind`, so this copy is the same architecture to it (`story:cloudspec-goldens-kind-only`,
/// outcome 3; cloudspec refuses such a part).
fn with_blocks_against_their_kinds(architecture: &Value) -> Value {
    let mut copy = architecture.clone();
    for (key, part) in copy["parts"]
        .as_object_mut()
        .expect("the architecture has parts")
    {
        let block = if key == "site" { "resources" } else { "actors" };
        part["block"] = json!(block);
    }
    copy
}

/// Asserts what an apply of [`architecture`], in either form, makes: the snippet part `job`, the
/// process part `runner` and the service part `svc` as workloads, `runner` placed on host
/// `workstation` by its scope `site`, `svc` an `Image` of its digest, and the five links on the
/// ports their targets serve.
fn assert_applied(form: &str, applied: &Applied) {
    let (status, parts, links, workloads) = applied;
    assert_eq!(*status, 202, "{form}: {applied:?}");
    assert_eq!(parts, &["job", "runner", "svc"], "{form}");
    let link = |from: &str, to: &str, port: i64, to_port: &str| {
        (from.to_owned(), to.to_owned(), port, to_port.to_owned())
    };
    assert_eq!(
        links,
        &[
            link("runner", "svc", 8080, "http"),
            link("runner", "assistant", 8081, "a2a"),
            link("runner", "web", 8082, "site"),
            link("runner", "ess", 8083, "events"),
            link("svc", "runner", 7001, "p"),
        ],
        "{form}"
    );
    assert_eq!(
        workloads.keys().collect::<Vec<_>>(),
        ["job", "runner", "svc"],
        "{form}"
    );
    assert_eq!(
        (
            workloads["svc"].package_kind,
            workloads["svc"].artifact_digest.0.as_str()
        ),
        (PackageKind::Image, SVC_IMAGE),
        "{form}"
    );
    assert_eq!(
        workloads["job"].package_kind,
        PackageKind::Snippet,
        "{form}"
    );
    assert_eq!(
        workloads["runner"].package_kind,
        PackageKind::Process,
        "{form}"
    );
    assert_eq!(
        selector_values(&workloads["runner"]),
        BTreeMap::from([("weft.placement/host".to_owned(), json!("workstation"))]),
        "{form}"
    );
}

/// One part of each of the six workload kinds and a scope, told by `kind` alone, apply their
/// workloads, scope placement and links; the same architecture with a `block:` against each
/// part's kind applies the same (`story:cloudspec-goldens-kind-only`, outcome 3).
#[test]
fn a_part_of_each_workload_kind_and_a_scope_told_by_kind_alone_apply_whatever_block_they_name() {
    let architecture = architecture();
    let kinds: Vec<(&str, &str)> = PARTS
        .iter()
        .map(|(key, _)| {
            let kind = architecture["parts"][key]["kind"].as_str().expect("a kind");
            (*key, kind)
        })
        .collect();
    assert_eq!(kinds, PARTS);
    let mut named: Vec<&str> = PARTS.iter().map(|(_, kind)| *kind).collect();
    let mut listed = weft_cloudspec::WORKLOAD_KINDS.to_vec();
    named.sort_unstable();
    listed.sort_unstable();
    assert_eq!(named, listed, "one part of each kind of weft's list");
    assert_applied(
        "kind",
        &apply(&cloudspec::submission_of(&architecture, &[])),
    );
    let against = with_blocks_against_their_kinds(&architecture);
    assert_applied(
        "block against kind",
        &apply(&cloudspec::submission_of(&against, &[])),
    );
}
