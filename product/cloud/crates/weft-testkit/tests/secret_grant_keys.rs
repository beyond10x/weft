//! The key a submission's grant names (cloudspec 48a2311, `story:cloudspec-pin-48a2311`): `generate
//! weft` writes each grant as `{secret, key, mode, target, pin}`, and the apply grants that key. A
//! grant with no `key`, as a submission of an older pin writes it, is granted the key `value`.
//! The control host is the test build with its secret store; the secrets are `Scope` secrets of
//! the world's scope.

use serde_json::{json, Value};
use weft_impl::behaviour::SecretGrantStorage;
use weft_impl::Ports;
use weft_testkit::cloudspec::{self, ProcessWorld};
use weft_testkit::ControlHost;
use weft_types::secrets::SecretKey;

const ADMIN: &str = "weft.actors.AccountAdmin";

/// A `Scope` secret named `name` in the world's scope, on the host's one backend: its id.
pub(crate) fn create_secret(
    client: &weft_client::Client,
    world: &ProcessWorld,
    scope: &str,
    name: &str,
) -> String {
    let backends = client
        .view("weft.secrets.SecretBackends", &[])
        .expect("the control host answers");
    let backend_id = backends.body["rows"][0]["backend_id"].clone();
    let created = client
        .command(
            "weft.secrets.CreateSecret",
            ADMIN,
            world.caller.clone(),
            json!({"scope_id": world.scope_id, "scope": scope, "path": null, "name": name, "backend_id": backend_id}),
        )
        .expect("the control host answers");
    assert_eq!(created.body["outcome"], "created", "{}", created.body);
    created.body["published"][0]["payload"]["secret_id"]
        .as_str()
        .expect("a secret id")
        .to_owned()
}

/// A version of the secret `secret_id` holding one value under `key`.
pub(crate) fn add_version(
    client: &weft_client::Client,
    world: &ProcessWorld,
    secret_id: &str,
    key: &str,
) {
    let added = client
        .command(
            "weft.secrets.AddSecretVersion",
            ADMIN,
            world.caller.clone(),
            json!({"secret_id": secret_id, "scope_id": world.scope_id, "keys": [key], "values": ["a test value"]}),
        )
        .expect("the control host answers");
    assert_eq!(added.body["outcome"], "added", "{}", added.body);
}

/// A process part `daemon` granted the secret `api` to the variable `API_KEY`, with `key` when
/// one is given.
fn submission(key: Option<&str>) -> Vec<u8> {
    let mut grant =
        json!({"secret": "api", "mode": "EnvVar", "target": "API_KEY", "pin": "Latest"});
    if let Some(key) = key {
        grant["key"] = json!(key);
    }
    let mut part = cloudspec::process_part();
    part["grants"] = json!([grant]);
    cloudspec::submission_with_part("daemon", &part)
}

/// The apply of `submission` with the secret `api` holding a version of `held`: the apply's
/// answer and the grant rows of the state file.
fn applied(submission: &[u8], held: &str) -> (Value, Vec<weft_types::secrets::SecretGrantData>) {
    let mut host = ControlHost::start_with(&["--secret-store", "{dir}/secrets"]);
    let client = host.client();
    let world = ProcessWorld::new(&client);
    let secret_id = create_secret(&client, &world, "Scope", "api");
    add_version(&client, &world, &secret_id, held);
    let answer = world.apply(&client, submission);
    assert_eq!(answer.status, 202, "{}", answer.body);
    host.stop();
    let ports = Ports::open(&host.state_path()).expect("the state file opens");
    let rows = SecretGrantStorage::list(&ports)
        .into_iter()
        .map(|row| row.data)
        .collect();
    (answer.body, rows)
}

/// Acceptance 2: a grant naming the key `api_key` is granted that key. The stored `SecretGrant`
/// row names it, and so does the `SecretGranted` event, which the apply's `grants` entry reads
/// its `key` from.
#[test]
fn a_grant_naming_a_key_is_granted_that_key() {
    let (body, rows) = applied(&submission(Some("api_key")), "api_key");
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(rows[0].key, SecretKey("api_key".to_owned()));
    assert_eq!(rows[0].target.0, "API_KEY");
    let entries = body["grants"].as_array().cloned().unwrap_or_default();
    assert_eq!(entries.len(), 1, "{body}");
    assert_eq!(
        (
            &entries[0]["part"],
            &entries[0]["secret"],
            &entries[0]["key"]
        ),
        (&json!("daemon"), &json!("api"), &json!("api_key")),
        "{body}"
    );
    assert_eq!(
        entries[0]["grant_id"],
        json!(rows[0].grant_id.0 .0),
        "{body}"
    );
}

/// Acceptance 3: a grant with no `key` (a submission of a pin before cloudspec 48a2311) is granted
/// the key `value`.
#[test]
fn a_grant_with_no_key_is_granted_the_key_value() {
    let (body, rows) = applied(&submission(None), "value");
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(rows[0].key, SecretKey("value".to_owned()));
    assert_eq!(body["grants"][0]["key"], json!("value"), "{body}");
}
