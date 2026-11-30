//! The catalog of the local weft (`story:managed-catalog-ai`). `tools/local-weft.sh catalog`, a
//! step of `up` too, registers the engine `cortex` for the offering kind `knowledge` and publishes
//! the offering `knowledge` on it; cloudspec 9b2cd64 gives an offering the category of its kind,
//! so the Offerings view lists it under `ai`. A second run registers and publishes nothing again.
//! Every kind is published in the category of cloudspec's map (`weft.services.OfferingKind`,
//! attribute `category`): `model-endpoint` and `vector` in `ai` beside `knowledge`, and since
//! cloudspec 8d47f02 the six registry kinds in `development`.
//!
//! The control host is the test build on loopback; the script runs against it with curl and jq,
//! as the operator runs it.

use std::collections::BTreeMap;
use std::process::Command;

use serde_json::{json, Value};
use weft_client::{Client, Expect};
use weft_testkit::steps::OPERATOR;
use weft_testkit::{repo_root, ControlHost, TempDir};

fn rows(client: &Client, view: &str) -> Vec<Value> {
    client.view(view, &[]).ok_body(200)["rows"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

fn named<'a>(rows: &'a [Value], name: &str) -> Vec<&'a Value> {
    rows.iter()
        .filter(|row| row["name"] == json!(name))
        .collect()
}

/// `tools/local-weft.sh catalog` against the control host `host`: its exit code and output.
fn seed(host: &ControlHost, dir: &TempDir) -> (Option<i32>, String) {
    let out = Command::new(repo_root().join("tools/local-weft.sh"))
        .arg("catalog")
        .env("WEFT_LOCAL_PORT", host.address().port().to_string())
        .env("WEFT_LOCAL_DIR", dir.path())
        .output()
        .expect("tools/local-weft.sh runs");
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    (out.status.code(), text)
}

#[test]
fn the_seed_publishes_knowledge_on_cortex_in_category_ai_once() {
    let host = ControlHost::start();
    let client = host.client();
    let dir = TempDir::new();

    let (code, out) = seed(&host, &dir);
    assert_eq!(code, Some(0), "the first seed: {out}");
    assert!(
        out.contains("offering knowledge (kind knowledge): category ai, engine cortex"),
        "the first seed prints the offering: {out}"
    );

    let engines = rows(&client, "weft.catalog.EngineList");
    let cortex = named(&engines, "cortex");
    assert_eq!(cortex.len(), 1, "one engine cortex: {engines:?}");
    assert_eq!(cortex[0]["kinds"], json!(["knowledge"]), "{engines:?}");
    assert_eq!(cortex[0]["state"], json!("Registered"), "{engines:?}");

    let catalog = rows(&client, "weft.services.OfferingCatalog");
    let knowledge = named(&catalog, "knowledge");
    assert_eq!(knowledge.len(), 1, "one offering knowledge: {catalog:?}");
    assert_eq!(knowledge[0]["kind"], json!("knowledge"), "{catalog:?}");
    assert_eq!(knowledge[0]["category"], json!("ai"), "{catalog:?}");

    let offerings = rows(&client, "weft.services.OfferingEngines");
    let on = named(&offerings, "knowledge");
    assert_eq!(on.len(), 1, "{offerings:?}");
    assert_eq!(on[0]["engine_id"], cortex[0]["engine_id"], "{offerings:?}");

    let (code, out) = seed(&host, &dir);
    assert_eq!(code, Some(0), "the second seed: {out}");
    assert_eq!(
        named(&rows(&client, "weft.catalog.EngineList"), "cortex").len(),
        1,
        "a second seed registers no second cortex: {out}"
    );
    assert_eq!(
        named(&rows(&client, "weft.services.OfferingEngines"), "knowledge").len(),
        1,
        "a second seed publishes no second knowledge: {out}"
    );
    assert!(
        out.contains("engine cortex: registered before"),
        "the second seed says the engine is there: {out}"
    );
    assert!(
        out.contains("offering knowledge (kind knowledge): category ai, engine cortex"),
        "the second seed prints the offering: {out}"
    );
}

/// The kinds of `weft.services.OfferingKind` with the category each names, read from the vendored
/// block (`- {name: <kind>, attributes: {category: <category>, ...}}`), so a category a later pin
/// changes fails here against the behaviour's own map.
fn kind_categories() -> Vec<(String, String)> {
    kind_attributes()
        .into_iter()
        .map(|(kind, attributes)| {
            let category = attributes
                .get("category")
                .unwrap_or_else(|| panic!("{kind} names no category: {attributes:?}"))
                .clone();
            (kind, category)
        })
        .collect()
}

/// The kinds of `weft.services.OfferingKind` with the attributes each names
/// (`category`, and since cloudspec 8d47f02 the Optional `contract` and `format`), read from the
/// vendored block.
fn kind_attributes() -> Vec<(String, BTreeMap<String, String>)> {
    let path = repo_root().join("ess/cloud/8-services/services.yaml");
    let text = std::fs::read_to_string(&path).expect("the services block reads");
    let mut lines = text
        .lines()
        .skip_while(|line| line.trim() != "- name: weft.services.OfferingKind");
    assert!(
        lines.next().is_some(),
        "no weft.services.OfferingKind in {}",
        path.display()
    );
    let mut map = Vec::new();
    for line in lines.skip_while(|line| line.trim() != "variants:").skip(1) {
        let line = line.trim();
        if line.starts_with("- name:") {
            break;
        }
        let Some(rest) = line.strip_prefix("- {name: ") else {
            continue;
        };
        let (kind, rest) = rest.split_once(',').expect("a variant with attributes");
        let attributes = rest
            .split_once("attributes: {")
            .and_then(|(_, a)| a.split('}').next())
            .unwrap_or_else(|| panic!("{kind} names no attributes: {line}"))
            .split(',')
            .map(|pair| {
                let (name, value) = pair
                    .split_once(':')
                    .unwrap_or_else(|| panic!("{kind}: `{pair}` is not `<name>: <value>`"));
                (name.trim().to_owned(), value.trim().to_owned())
            })
            .collect();
        map.push((kind.trim().to_owned(), attributes));
    }
    map
}

/// The six kinds of cloudspec 8d47f02 (`story:package-registries`): each a registry in category
/// `development`, five of them on the contract `package_registry` in one package format each and
/// the container registry on `container_registry` with no format.
#[test]
fn the_registry_kinds_name_category_development_their_contract_and_format() {
    let kinds = kind_attributes();
    let of = |kind: &str| {
        kinds
            .iter()
            .find(|(k, _)| k == kind)
            .map(|(_, attributes)| attributes.clone())
            .unwrap_or_else(|| panic!("no kind {kind}: {kinds:?}"))
    };
    for (kind, format) in [
        ("go-proxy", "go_module"),
        ("maven-repository", "maven"),
        ("npm-registry", "npm"),
        ("helm-repository", "helm"),
        ("crate-registry", "crate"),
    ] {
        let expected: BTreeMap<String, String> = [
            ("category", "development"),
            ("contract", "package_registry"),
            ("format", format),
        ]
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .into();
        assert_eq!(of(kind), expected, "{kind}");
    }
    let expected: BTreeMap<String, String> = [
        ("category", "development"),
        ("contract", "container_registry"),
    ]
    .map(|(name, value)| (name.to_owned(), value.to_owned()))
    .into();
    assert_eq!(of("container-registry"), expected);
    let development: Vec<&str> = kinds
        .iter()
        .filter(|(_, attributes)| {
            attributes.get("category").map(String::as_str) == Some("development")
        })
        .map(|(kind, _)| kind.as_str())
        .collect();
    assert_eq!(
        development,
        [
            "go-proxy",
            "maven-repository",
            "npm-registry",
            "helm-repository",
            "crate-registry",
            "container-registry"
        ]
    );
}

#[test]
fn every_kind_is_published_in_the_category_of_its_kind() {
    let host = ControlHost::start();
    let client = host.client();
    let map = kind_categories();
    assert_eq!(map.len(), 18, "the kinds of cloudspec 8d47f02: {map:?}");
    let map: Vec<(&str, &str)> = map.iter().map(|(k, c)| (k.as_str(), c.as_str())).collect();
    for (kind, category) in [
        ("model-endpoint", "ai"),
        ("vector", "ai"),
        ("knowledge", "ai"),
        ("go-proxy", "development"),
        ("maven-repository", "development"),
        ("npm-registry", "development"),
        ("helm-repository", "development"),
        ("crate-registry", "development"),
        ("container-registry", "development"),
    ] {
        assert!(
            map.contains(&(kind, category)),
            "{kind} is not in {category}: {map:?}"
        );
    }
    let kinds: Vec<&str> = map.iter().map(|(kind, _)| *kind).collect();
    let engine = client
        .command(
            "weft.catalog.RegisterEngine",
            OPERATOR,
            json!({}),
            json!({"name": "every-kind", "version": "1", "kinds": kinds}),
        )
        .ok_body(202);
    let engine_id = engine["published"][0]["payload"]["engine_id"].clone();
    for &(kind, category) in &map {
        let body = client
            .command(
                "weft.services.PublishOffering",
                OPERATOR,
                json!({}),
                json!({"name": kind, "kind": kind, "summary": kind, "engine_id": engine_id}),
            )
            .ok_body(202);
        assert_eq!(
            body["outcome"],
            json!(format!("published-{category}")),
            "{kind}: {body}"
        );
        assert_eq!(
            body["published"][0]["payload"]["category"],
            json!(category),
            "{kind}: {body}"
        );
    }
    let catalog = rows(&client, "weft.services.OfferingCatalog");
    for &(kind, category) in &map {
        let row = named(&catalog, kind);
        assert_eq!(row.len(), 1, "{kind}: {catalog:?}");
        assert_eq!(row[0]["category"], json!(category), "{kind}: {catalog:?}");
    }
    let ai: Vec<&str> = catalog
        .iter()
        .filter(|row| row["category"] == json!("ai"))
        .filter_map(|row| row["name"].as_str())
        .collect();
    assert_eq!(ai.len(), 3, "{ai:?}");
    for name in ["model-endpoint", "vector", "knowledge"] {
        assert!(ai.contains(&name), "{name} is not in ai: {ai:?}");
    }
    let development: Vec<&str> = catalog
        .iter()
        .filter(|row| row["category"] == json!("development"))
        .filter_map(|row| row["name"].as_str())
        .collect();
    assert_eq!(development.len(), 6, "{development:?}");
}
