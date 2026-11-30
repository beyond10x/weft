//! The member secrets of the claude provider, granted by the control host
//! (`story:claude-member-secrets`): weft-control runs the two member-grant steps of cloudspec's
//! component `credential-pool` (`weft.secrets.GrantPlatformSecret` and
//! `weft.secrets.RevokePlatformGrant` as `weft.actors.ControlPlane`) over the members the
//! providers file names, and makes the secret `claude-<account>` of a member named by account,
//! marked as managed by its provider.
//!
//! The control host is the test build with its secret store and a providers file of this test;
//! the account acts in the platform's own scope, so its parts are parts of the platform. The part
//! `gateway` is applied in a scope placed on a node of the test; nothing starts on the host. The
//! account labels are made up.

use std::cell::RefCell;
use std::path::Path;
use std::time::Duration;

use serde_json::{json, Value};
use weft_client::Expect;
use weft_testkit::{cloudspec, http_json, TempDir};

use crate::host_paths::{deployer, wait_until, World};

/// The control host of a world in the platform's scope with its secret store and the providers
/// file `config` (written `[]` first), the part `gateway` applied: the world and the gateway's
/// workload identity.
fn gateway_world(dir: &TempDir, config: &Path) -> (World, String) {
    std::fs::write(config, "[]\n").expect("the providers file writes");
    let config_arg = config.to_str().expect("UTF-8").to_owned();
    let w = World::new_platform_with(&[
        "--secret-store",
        "{dir}/secrets",
        "--providers",
        &config_arg,
    ]);
    let (deployer_json, _home) = deployer(dir.path());
    let node = w.node(&w.hosts, &deployer_json);
    let gateway = json!({
        "kind": "process",
        "in": "workstation",
        "command": ["/usr/local/bin/model-gateway", "--listen", "127.0.0.1:0"],
        "run_as": {"user": "deployer"},
        "isolation": "none",
        "environment_files": [{"path": "${home}/gateway-credentials.env"}],
    });
    let workstation = json!({"kind": "scope", "placement": {"host": w.name_of(&node)}});
    let applied = w.process.apply(
        &w.client,
        &cloudspec::submission_with(&[("workstation", workstation), ("gateway", gateway)], &[]),
    );
    assert_eq!(applied.status, 202, "{}", applied.body);
    let p = &w.process;
    let identity = format!(
        "{}/{}/{}/gateway",
        p.scope_id, p.formation_id, p.environment_id
    );
    (w, identity)
}

fn rows(body: &Value) -> Vec<Value> {
    body["rows"].as_array().cloned().unwrap_or_default()
}

/// The `Platform` secrets of the world's scope that are not `Deleted`, by name.
fn platform_secrets(w: &World, name: &str) -> Vec<Value> {
    let body = w
        .client
        .view("weft.secrets.Secrets", &[("scope_id", &w.process.scope_id)])
        .ok_body(200);
    rows(&body)
        .into_iter()
        .filter(|row| row["name"] == json!(name) && row["scope"] == json!("Platform"))
        .filter(|row| row["state"] != json!("Deleted"))
        .collect()
}

/// The grants of the secret `secret_id`.
fn grants(w: &World, secret_id: &str) -> Vec<Value> {
    rows(
        &w.client
            .view("weft.secrets.SecretGrants", &[("secret_id", secret_id)])
            .ok_body(200),
    )
}

/// `CreateSecret` of the `Platform` secret `name` without a value, as the account's admin: its
/// identity.
fn create_secret(w: &World, name: &str) -> String {
    let backends = w
        .client
        .view("weft.secrets.SecretBackends", &[])
        .ok_body(200);
    let backend_id = rows(&backends)
        .iter()
        .find(|row| row["name"] == json!("cluster-store"))
        .and_then(|row| row["backend_id"].as_str().map(str::to_owned))
        .unwrap_or_else(|| panic!("no backend cluster-store in {backends}"));
    let p = &w.process;
    let created = w
        .client
        .command(
            "weft.secrets.CreateSecret",
            "weft.actors.AccountAdmin",
            p.caller.clone(),
            json!({"scope_id": p.scope_id, "scope": "Platform", "path": null, "name": name, "backend_id": backend_id}),
        )
        .expect("the control host answers");
    assert_eq!(
        created.body["outcome"],
        json!("created"),
        "{}",
        created.body
    );
    created.body["published"][0]["payload"]["secret_id"]
        .as_str()
        .expect("a secret_id")
        .to_owned()
}

/// The control host's log lines of `command`, each `(actor, status)`.
fn requests(w: &World, command: &str) -> Vec<(String, u64)> {
    w.host
        .log_after(0)
        .into_iter()
        .filter(|line| line["kind"] == json!("request") && line["operation"] == json!(command))
        .map(|line| {
            (
                line["actor"].as_str().unwrap_or_default().to_owned(),
                line["status"].as_u64().unwrap_or_default(),
            )
        })
        .collect()
}

/// `GET /weft/managed-secrets` as `actor` with the caller attributes `caller`.
fn managed(w: &World, actor: &str, caller: &Value) -> (u16, Value) {
    let header = json!({"actor": actor, "caller": caller}).to_string();
    let answer = http_json::request(
        &format!("http://{}", w.host.address()),
        "GET",
        "/weft/managed-secrets",
        &[("X-Weft-Caller", header.as_str())],
        b"",
        Duration::from_secs(10),
    )
    .expect("the host answers");
    let body = serde_json::from_slice(&answer.body).unwrap_or(Value::Null);
    (answer.status, body)
}

/// Acceptance 1: a claude member added to the providers file of a running control host is
/// granted to the part `gateway` by the control host itself, as the variable of its secret's name
/// (`claude-token-a` as `CLAUDE_TOKEN_A`), through `GrantPlatformSecret` as the control plane; no
/// grant is sent by hand. The member removed from the file has that grant revoked
/// (`RevokePlatformGrant`); a grant the control host did not write is left alone.
#[test]
fn a_member_added_to_the_providers_file_is_granted_to_the_gateway_and_revoked_when_removed() {
    let dir = TempDir::new();
    let config = dir.path().join("providers.json");
    let (w, identity) = gateway_world(&dir, &config);
    let secret_id = create_secret(&w, "claude-token-a");
    let kept_id = create_secret(&w, "model-credential-k");
    let p = &w.process;
    let kept = w
        .client
        .command(
            "weft.secrets.GrantSecret",
            "weft.actors.AccountAdmin",
            p.caller.clone(),
            json!({
                "secret_id": kept_id, "scope_id": p.scope_id, "key": "value", "identity": identity,
                "mode": "EnvVar", "target": "MODEL_CREDENTIAL_K", "pin": "Latest",
                "pinned_version_id": null,
            }),
        )
        .expect("the control host answers");
    assert_eq!(kept.body["outcome"], json!("granted"), "{}", kept.body);

    std::fs::write(
        &config,
        json!([{"name": "claude", "adapter": "claude", "contributes": ["credentials"], "settings": {"members": [
            {"secret": "claude-token-a", "models": ["claude-opus-5-5", "claude-haiku-5-5"], "cap": 2},
        ]}}])
        .to_string(),
    )
    .expect("the providers file writes");
    let last = RefCell::new(Vec::new());
    wait_until(
        "the member's secret is not granted to the gateway",
        || format!("{:?}", last.borrow()),
        || {
            let held = grants(&w, &secret_id);
            let done = held.iter().any(|row| row["state"] == json!("Active"));
            *last.borrow_mut() = held;
            done
        },
    );
    let held = grants(&w, &secret_id);
    assert_eq!(
        held.len(),
        1,
        "one grant for the secret of both models: {held:?}"
    );
    assert_eq!(held[0]["identity"], json!(identity), "{held:?}");
    assert_eq!(held[0]["mode"], json!("EnvVar"), "{held:?}");
    assert_eq!(held[0]["target"], json!("CLAUDE_TOKEN_A"), "{held:?}");
    assert_eq!(
        requests(&w, "weft.secrets.GrantPlatformSecret"),
        vec![("weft.actors.ControlPlane".to_owned(), 202)]
    );

    std::fs::write(&config, "[]\n").expect("the providers file writes");
    wait_until(
        "the removed member's grant is not revoked",
        || format!("{:?}", last.borrow()),
        || {
            let held = grants(&w, &secret_id);
            let done = held.iter().all(|row| row["state"] == json!("Revoked"));
            *last.borrow_mut() = held;
            done
        },
    );
    assert_eq!(
        requests(&w, "weft.secrets.RevokePlatformGrant"),
        vec![("weft.actors.ControlPlane".to_owned(), 202)]
    );
    let other = grants(&w, &kept_id);
    assert_eq!(other.len(), 1, "{other:?}");
    assert_eq!(
        other[0]["state"],
        json!("Active"),
        "a grant made by hand stays: {other:?}"
    );
}

/// Acceptance 2: a member named by account makes one `Platform` secret `claude-<account>`, with
/// no value, once; the control host loading the same file again (a restart) makes none. The
/// control host lists it as managed by the provider (`GET /weft/managed-secrets`), for the cluster
/// operator and a caller acting in the platform's scope, and grants it to the gateway like any
/// member's secret.
#[test]
fn a_member_named_by_account_makes_one_managed_secret_once() {
    let dir = TempDir::new();
    let config = dir.path().join("providers.json");
    let (w, identity) = gateway_world(&dir, &config);
    std::fs::write(
        &config,
        json!([{"name": "claude", "adapter": "claude", "contributes": ["credentials"], "settings": {"members": [
            {"account": "acct0", "models": ["claude-opus-5-5"], "cap": 2},
            {"secret": "claude-token-b", "model": "claude-opus-5-5", "cap": 1},
        ]}}])
        .to_string(),
    )
    .expect("the providers file writes");
    let last = RefCell::new(Vec::new());
    wait_until(
        "the account's secret is not made",
        || format!("{:?}", last.borrow()),
        || {
            let held = platform_secrets(&w, "claude-acct0");
            let done = !held.is_empty();
            *last.borrow_mut() = held;
            done
        },
    );
    let secret_id = platform_secrets(&w, "claude-acct0")[0]["secret_id"]
        .as_str()
        .expect("a secret_id")
        .to_owned();
    wait_until(
        "the account's secret is not granted to the gateway",
        || format!("{:?}", grants(&w, &secret_id)),
        || {
            grants(&w, &secret_id)
                .iter()
                .any(|row| row["state"] == json!("Active") && row["identity"] == json!(identity))
        },
    );
    assert_eq!(grants(&w, &secret_id)[0]["target"], json!("CLAUDE_ACCT0"));
    let versions = w
        .client
        .view("weft.secrets.SecretVersions", &[("secret_id", &secret_id)])
        .ok_body(200);
    assert_eq!(rows(&versions), Vec::<Value>::new(), "no value: {versions}");
    assert!(
        platform_secrets(&w, "claude-token-b").is_empty(),
        "a member named by secret makes no secret"
    );
    let operator = managed(&w, "weft.actors.ClusterOperator", &json!({}));
    assert_eq!(operator.0, 200, "{}", operator.1);
    assert_eq!(
        operator.1,
        json!({"rows": [{"name": "claude-acct0", "managed_by": "claude"}]})
    );
    let deployer = managed(&w, "weft.actors.Deployer", &w.process.caller);
    assert_eq!(
        deployer, operator,
        "a caller of the platform's scope reads it too"
    );
    let other = managed(
        &w,
        "weft.actors.Deployer",
        &json!({"scope_id": "00000000-0000-4000-8000-000000000000"}),
    );
    assert_eq!(other.0, 403, "{}", other.1);

    let created = |w: &World| {
        requests(w, "weft.secrets.CreateSecret")
            .into_iter()
            .filter(|(actor, _)| actor == "weft.actors.ControlPlane")
            .count()
    };
    assert_eq!(created(&w), 1);
    let w = w.restart_with(&[]);
    // Ten ticks of the restarted host have passed once the grant step ran again (a request line of
    // any kind after the restart is not needed: the secret is there, so nothing is sent).
    std::thread::sleep(Duration::from_millis(10 * weft_testkit::TICK_MS));
    assert_eq!(platform_secrets(&w, "claude-acct0").len(), 1);
    assert_eq!(created(&w), 1, "the second load makes no secret");
}

/// The one row of the `Platform` secret `name`.
fn platform_secret(w: &World, name: &str) -> Value {
    let held = platform_secrets(w, name);
    assert_eq!(held.len(), 1, "one secret {name}: {held:?}");
    held[0].clone()
}

/// `story:cloudspec-pin-5535eb3` (cloudspec 5535eb3, `weft.secrets.Secret.managed_by`): the
/// control host's `CreateSecret` for a member named by account sets `managed_by` to the
/// provider's name, and the Secrets view shows it; a secret the operator makes has none, also one
/// of the name an account member names. `GET /weft/managed-secrets` reads the field from the
/// Secrets view, not the providers file: the operator's secret is not listed, and the provider's
/// secret stays listed after its member left the file.
#[test]
fn managed_by_is_set_by_the_control_host_only_and_read_from_the_secrets_view() {
    let dir = TempDir::new();
    let config = dir.path().join("providers.json");
    let (w, identity) = gateway_world(&dir, &config);
    create_secret(&w, "claude-acct1");
    create_secret(&w, "model-credential-k");
    std::fs::write(
        &config,
        json!([{"name": "claude", "adapter": "claude", "contributes": ["credentials"], "settings": {"members": [
            {"account": "acct0", "models": ["claude-opus-5-5"], "cap": 2},
            {"account": "acct1", "models": ["claude-opus-5-5"], "cap": 2},
        ]}}])
        .to_string(),
    )
    .expect("the providers file writes");
    let last = RefCell::new(Vec::new());
    wait_until(
        "the account's secret is not made and granted",
        || format!("{:?}", last.borrow()),
        || {
            let held = platform_secrets(&w, "claude-acct0");
            let granted = held.first().is_some_and(|row| {
                grants(&w, row["secret_id"].as_str().unwrap_or_default())
                    .iter()
                    .any(|grant| {
                        grant["state"] == json!("Active") && grant["identity"] == json!(identity)
                    })
            });
            *last.borrow_mut() = held;
            granted
        },
    );
    let made = platform_secret(&w, "claude-acct0");
    assert_eq!(made["managed_by"], json!("claude"), "{made}");
    for name in ["claude-acct1", "model-credential-k"] {
        let row = platform_secret(&w, name);
        assert_eq!(
            row["managed_by"],
            Value::Null,
            "an operator's secret: {row}"
        );
    }
    let listed = json!({"rows": [{"name": "claude-acct0", "managed_by": "claude"}]});
    let operator = managed(&w, "weft.actors.ClusterOperator", &json!({}));
    assert_eq!(operator, (200, listed.clone()));

    // The member leaves the file: its grant is revoked once the host read the file again; the
    // secret stays, and so does what it says of its provider.
    std::fs::write(&config, "[]\n").expect("the providers file writes");
    let secret_id = made["secret_id"].as_str().expect("a secret_id").to_owned();
    wait_until(
        "the removed member's grant is not revoked",
        || format!("{:?}", grants(&w, &secret_id)),
        || {
            grants(&w, &secret_id)
                .iter()
                .all(|row| row["state"] == json!("Revoked"))
        },
    );
    assert_eq!(
        platform_secret(&w, "claude-acct0")["managed_by"],
        json!("claude")
    );
    let operator = managed(&w, "weft.actors.ClusterOperator", &json!({}));
    assert_eq!(operator, (200, listed));
}
