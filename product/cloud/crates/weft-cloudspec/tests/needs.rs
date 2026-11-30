//! A need on a contract that lists package formats names one of them (cloudspec 8d47f02, rule
//! `need_format`, `story:cloudspec-pin-8d47f02`): the snippet golden with a need added to its part
//! `hello`, its digest written again, is accepted with a listed format and refused `NeedFormat`
//! without one or with one the contract does not list, as a `needs` entry or a port of kind `need`.

use serde_json::{json, Value};
use weft_cloudspec::{canonical, digest, Refusal, Submission, CONTRACT_FORMATS};

use crate::{bytes, golden_value, root};

/// The snippet golden with `field` of its part `hello` set to `value`, the digest written again.
fn snippet_with(field: &str, value: Value) -> Vec<u8> {
    let mut doc = golden_value("snippet");
    doc["architecture"]["parts"]["hello"][field] = value;
    doc["digests"]["architecture"] = json!(digest(canonical(&doc["architecture"]).as_bytes()));
    bytes(&doc)
}

fn refused(doc: &[u8]) -> Refusal {
    match Submission::read(doc) {
        Ok(_) => panic!("accepted: {}", String::from_utf8_lossy(doc)),
        Err(r) => r,
    }
}

#[test]
fn a_need_on_package_registry_in_each_format_is_accepted() {
    for format in ["go_module", "maven", "npm", "helm", "crate"] {
        let doc = snippet_with(
            "needs",
            json!([{"contract": "package_registry", "format": format}]),
        );
        let s = Submission::read(&doc).unwrap_or_else(|r| panic!("{format}: refused {r:?}"));
        assert_eq!(
            s.architecture()["parts"]["hello"]["needs"][0]["format"],
            json!(format)
        );
    }
}

#[test]
fn a_need_on_package_registry_without_a_format_is_refused() {
    let r = refused(&snippet_with(
        "needs",
        json!([{"contract": "package_registry"}]),
    ));
    assert_eq!(
        r,
        Refusal::NeedFormat {
            need: "parts.hello.needs[0]".into(),
            contract: "package_registry".into(),
            format: None,
        }
    );
    assert_eq!(r.name(), "NeedFormat");
}

#[test]
fn a_need_in_a_format_its_contract_does_not_list_is_refused() {
    let r = refused(&snippet_with(
        "needs",
        json!([
            {"contract": "package_registry", "format": "npm"},
            {"contract": "package_registry", "format": "zip_archive"}
        ]),
    ));
    assert_eq!(
        r,
        Refusal::NeedFormat {
            need: "parts.hello.needs[1]".into(),
            contract: "package_registry".into(),
            format: Some(json!("zip_archive")),
        }
    );
}

#[test]
fn a_need_port_without_a_format_is_refused() {
    let r = refused(&snippet_with(
        "ports",
        json!([8080, {"kind": "need", "contract": "package_registry"}]),
    ));
    assert_eq!(
        r,
        Refusal::NeedFormat {
            need: "parts.hello.ports[1]".into(),
            contract: "package_registry".into(),
            format: None,
        }
    );
}

/// A contract that lists no format leaves a need on it as it is: the model endpoint need of the
/// workstation golden is accepted, and so is the same need on the snippet.
#[test]
fn a_need_on_a_contract_without_formats_is_not_judged_here() {
    let doc = snippet_with(
        "needs",
        json!([{"contract": "model_endpoint", "route": "frontier"}]),
    );
    Submission::read(&doc).unwrap_or_else(|r| panic!("refused: {r:?}"));
}

/// The formats weft holds for `package_registry` are the values of `weft.services.PackageFormat`
/// in the vendored services block, cloudspec's list of that contract's guarantee `format`.
#[test]
fn the_package_registry_formats_are_the_vendored_package_formats() {
    let path = root().join("ess/cloud/8-services/services.yaml");
    let text = std::fs::read_to_string(&path).expect("the services block reads");
    let variants = text
        .lines()
        .skip_while(|line| line.trim() != "- name: weft.services.PackageFormat")
        .find_map(|line| line.trim().strip_prefix("variants: ["))
        .and_then(|rest| rest.strip_suffix(']'))
        .unwrap_or_else(|| panic!("no weft.services.PackageFormat in {}", path.display()));
    let vendored: Vec<&str> = variants.split(',').map(str::trim).collect();
    assert_eq!(
        CONTRACT_FORMATS,
        [("package_registry", &vendored[..])],
        "{}",
        path.display()
    );
}
