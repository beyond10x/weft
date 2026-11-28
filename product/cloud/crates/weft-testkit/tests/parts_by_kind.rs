//! A part told by its `kind` alone (`story:cloudspec-parts-by-kind`): cloudspec's
//! `cloudspec-architecture/2` names one `kind:` per part and no `block:`. weft takes a part of
//! each of the six workload kinds as a workload and a part of kind `scope` as a scope, so an
//! architecture applies the same with `block:` and without it. No network, no cloudspec binary.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use weft_impl::Ports;
use weft_testkit::cloudspec::{self, ProcessWorld};
use weft_testkit::steps;
use weft_testkit::ControlHost;
use weft_types::behaviour::WorkloadStorage;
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

/// An architecture with one part of each workload kind, in the form cloudspec writes before
/// `cloudspec-architecture/2` (`block: workloads`, `block: scope`): the scope `site` on host
/// `workstation`; the process part `runner` in it, serving TCP port `p`; the snippet part `job`;
/// a part of each other kind serving one TCP port. Links go from `runner` to the port of each of
/// those four and from `svc` to `runner`'s, each by `to_port`, so each is admitted only when its
/// target serves that port.
fn architecture() -> Value {
    let served = |kind: &str, name: &str, port: i64| json!({"block": "workloads", "kind": kind, "ports": [{"name": name, "port": port}]});
    let link = |from: &str, to: &str, to_port: &str| json!({"from": from, "to": to, "carries": "calls", "to_port": to_port});
    json!({
        "format": "cloudspec-architecture/1",
        "architecture": "kinds",
        "parts": {
            "site": {"block": "scope", "placement": {"host": "workstation"}},
            "runner": {
                "block": "workloads",
                "kind": "process",
                "in": "site",
                "isolation": "none",
                "shape": "daemon",
                "run_as": {"user": "deployer"},
                "command": ["runner", "serve"],
                "ports": [{"name": "p", "port": 7001}],
            },
            "job": {
                "block": "workloads",
                "kind": "snippet",
                "command": ["sh", "-c", "echo hello"],
            },
            "svc": served("service", "http", 8080),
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
/// process and snippet runtimes and the node `workstation`: what the apply made.
fn apply(bytes: &[u8]) -> Applied {
    let host = ControlHost::start();
    let client = host.client();
    let world = ProcessWorld::new(&client);
    steps::register_artifact(&client, &world.caller, &world.scope_id);
    steps::register_runtime(&client, &["Snippet"]);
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

/// Asserts what an apply of [`architecture`], in either form, makes: the snippet part `job` and
/// the process part `runner` as workloads, `runner` placed on host `workstation` by its scope
/// `site`, and the five links on the ports their targets serve.
fn assert_applied(form: &str, applied: &Applied) {
    let (status, parts, links, workloads) = applied;
    assert_eq!(*status, 202, "{form}: {applied:?}");
    assert_eq!(parts, &["job", "runner"], "{form}");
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
        ["job", "runner"],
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

/// Acceptance 1: one part of each of the six workload kinds and a scope, told by `kind` alone,
/// applies the same workloads, scope placement and links as the same architecture with `block:`.
#[test]
fn a_part_of_each_workload_kind_and_a_scope_told_by_kind_alone_apply_as_with_block() {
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
    let with_block = cloudspec::submission_of(&architecture, &[]);
    assert_applied("block", &apply(&with_block));
    assert_applied("kind", &apply(&cloudspec::by_kind(&with_block)));
}
