//! `weft secret set <name> --key <key>` (`story:secret-set-key`): the operator's command writes a
//! version whose one key is the one named, `value` without `--key`. From cloudspec 48a2311 a
//! submission's grant names the key its variable reads (`MODEL_CREDENTIAL_A` in the golden
//! `model-gateway-host-secrets`), so the local flow of that golden enters each value under the key
//! its grant names. The control host is the test build with its secret store.

use std::io::Write;
use std::process::{Command, Output, Stdio};

use serde_json::{json, Value};
use weft_testkit::cloudspec::{self, ProcessWorld};
use weft_testkit::ControlHost;

use crate::cloudspec_goldens::seed_placement;
use crate::host_paths::operator;
use crate::secret_grant_keys::create_secret;

/// `weft secret set <name> [--key <key>]` against `host`, in `scope`, with `value` on standard
/// input.
fn set_secret(
    host: &ControlHost,
    scope: &str,
    name: &str,
    key: Option<&str>,
    value: &str,
) -> Output {
    let mut command = Command::new(weft_testkit::control_host_binary());
    command.args(["secret", "set", name]);
    if let Some(key) = key {
        command.args(["--key", key]);
    }
    let mut child = command
        .args(["--control", &format!("http://{}", host.address())])
        .args(["--scope", scope])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the command starts");
    child
        .stdin
        .take()
        .expect("stdin is piped")
        .write_all(format!("{value}\n").as_bytes())
        .expect("the value is written");
    child.wait_with_output().expect("the command ends")
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// The rows of the view `name` with `params`.
fn rows(host: &ControlHost, name: &str, params: &[(&str, &str)]) -> Vec<Value> {
    let answer = host
        .client()
        .view(name, params)
        .expect("the control host answers");
    answer.body["rows"].as_array().cloned().unwrap_or_default()
}

/// The keys of each version of `secret_id`, oldest first.
fn version_keys(host: &ControlHost, secret_id: &str) -> Vec<Value> {
    let mut versions = rows(
        host,
        "weft.secrets.SecretVersions",
        &[("secret_id", secret_id)],
    );
    versions.sort_by_key(|row| row["created_at"].as_str().unwrap_or_default().to_owned());
    versions
        .into_iter()
        .map(|row| row["keys"].clone())
        .collect()
}

/// Acceptance 1: the golden `model-gateway-host-secrets` applied with its two secrets made and no
/// value yet grants `model-credential-a` the key `MODEL_CREDENTIAL_A`; `weft secret set
/// model-credential-a` without `--key` is then refused (`GrantedKeyMissing`, no version), and
/// with `--key MODEL_CREDENTIAL_A` it writes the version the grant reads: its one key is
/// `MODEL_CREDENTIAL_A`. The value is in no line the command prints.
#[test]
fn secret_set_with_a_key_enters_the_key_the_golden_grant_names() {
    let host = ControlHost::start_with(&["--secret-store", "{dir}/secrets"]);
    let world = ProcessWorld::new_platform(&host.client());
    let (host, _pool_id) = seed_placement(host);
    let client = host.client();
    operator(
        &client,
        "weft.inventory.DefineResourceClass",
        json!({
            "class_name": "egress",
            "category": "Network",
            "unit": "Count",
            "divisible": false,
            "sharing": ["Exclusive"],
            "scope": "Cluster",
            "lifetime": "Independent",
        }),
        "defined",
    );
    let ids: Vec<String> = ["model-credential-a", "model-credential-b"]
        .iter()
        .map(|name| create_secret(&client, &world, "Platform", name))
        .collect();
    let applied = world.apply(&client, &cloudspec::golden("model-gateway-host-secrets"));
    assert_eq!(applied.status, 202, "{}", applied.body);
    let grants = rows(
        &host,
        "weft.secrets.SecretGrants",
        &[("secret_id", &ids[0])],
    );
    assert_eq!(grants.len(), 1, "{grants:?}");
    assert_eq!(
        (&grants[0]["key"], &grants[0]["target"], &grants[0]["state"]),
        (
            &json!("MODEL_CREDENTIAL_A"),
            &json!("MODEL_CREDENTIAL_A"),
            &json!("Active")
        ),
        "{grants:?}"
    );

    let value = "a-test-value-of-model-credential-a";
    let refused = set_secret(&host, &world.scope_id, "model-credential-a", None, value);
    assert!(!refused.status.success(), "{refused:?}");
    assert!(
        text(&refused.stderr).contains("GrantedKeyMissing")
            || text(&refused.stderr).contains("granted-key-missing"),
        "{}",
        text(&refused.stderr)
    );
    assert_eq!(version_keys(&host, &ids[0]), Vec::<Value>::new());

    let entered = set_secret(
        &host,
        &world.scope_id,
        "model-credential-a",
        Some("MODEL_CREDENTIAL_A"),
        value,
    );
    assert!(entered.status.success(), "{}", text(&entered.stderr));
    let stdout = text(&entered.stdout);
    assert!(
        stdout.starts_with("secret model-credential-a version "),
        "{stdout}"
    );
    for output in [&stdout, &text(&entered.stderr), &text(&refused.stderr)] {
        assert!(!output.contains(value), "the value is printed: {output}");
    }
    assert_eq!(
        version_keys(&host, &ids[0]),
        [json!(["MODEL_CREDENTIAL_A"])]
    );
    let grants = rows(
        &host,
        "weft.secrets.SecretGrants",
        &[("secret_id", &ids[0])],
    );
    assert_eq!(grants[0]["key"], json!("MODEL_CREDENTIAL_A"), "{grants:?}");
}

/// Acceptance 2: without `--key` the command makes the secret and writes a version whose one key
/// is `value`.
#[test]
fn secret_set_without_a_key_enters_the_key_value() {
    let host = ControlHost::start_with(&["--secret-store", "{dir}/secrets"]);
    let world = ProcessWorld::new(&host.client());
    let entered = set_secret(&host, &world.scope_id, "api", None, "a-test-value-of-api");
    assert!(entered.status.success(), "{}", text(&entered.stderr));
    let secrets = rows(
        &host,
        "weft.secrets.Secrets",
        &[("scope_id", &world.scope_id)],
    );
    let secret_id = secrets
        .iter()
        .find(|row| row["name"] == json!("api"))
        .and_then(|row| row["secret_id"].as_str())
        .unwrap_or_else(|| panic!("no secret api: {secrets:?}"))
        .to_owned();
    assert_eq!(version_keys(&host, &secret_id), [json!(["value"])]);
}

/// `--key` with no word after it, and a key the control host does not admit, add no version: a
/// key with a character outside the alphabet of `weft.secrets.SecretKey` is refused as it is read
/// (`400`), the key `..` by `AddSecretVersion` (`KeyNotAdmitted`).
#[test]
fn secret_set_refuses_a_key_option_without_a_key_and_a_key_not_admitted() {
    let host = ControlHost::start_with(&["--secret-store", "{dir}/secrets"]);
    let world = ProcessWorld::new(&host.client());
    let output = Command::new(weft_testkit::control_host_binary())
        .args(["secret", "set", "api", "--control"])
        .arg(format!("http://{}", host.address()))
        .args(["--scope", &world.scope_id, "--key"])
        .stdin(Stdio::null())
        .output()
        .expect("the command runs");
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert!(
        text(&output.stderr).contains("--key needs a value"),
        "{output:?}"
    );
    let refused = set_secret(&host, &world.scope_id, "api", Some("a key"), "a-test-value");
    assert!(!refused.status.success(), "{refused:?}");
    let stderr = text(&refused.stderr);
    assert!(stderr.contains("AddSecretVersion: 400"), "{stderr}");
    let refused = set_secret(&host, &world.scope_id, "api", Some(".."), "a-test-value");
    assert!(!refused.status.success(), "{refused:?}");
    let stderr = text(&refused.stderr);
    assert!(
        stderr.contains("KeyNotAdmitted") || stderr.contains("key-not-admitted"),
        "{stderr}"
    );
    let secrets = rows(
        &host,
        "weft.secrets.Secrets",
        &[("scope_id", &world.scope_id)],
    );
    for row in &secrets {
        let secret_id = row["secret_id"].as_str().expect("a secret id");
        assert_eq!(version_keys(&host, secret_id), Vec::<Value>::new());
    }
}
