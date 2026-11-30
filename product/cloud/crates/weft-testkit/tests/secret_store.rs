//! The port `secret-store` on the placement `local` (`story:ports-cloud-secret-store-local`):
//! `ClusterStore`, an encrypted file in a directory of the control host's state, its key beside it
//! in a file of mode 0600; the operator's `weft secret set`, which reads the value from standard
//! input and sends `AddSecretVersion`; the delivery of a starting instance's secrets through an
//! environment file of mode 0600, one `SecretDelivery` per start; and the provider registry's
//! secret source over the store.
//!
//! The value of every secret is a marker made in the test. The control host is the test build
//! (`--secret-store`), the node agent's follower runs in this test process with the in-memory
//! `workloads` stub (nothing runs on the host), the deployer's home is a temporary directory.
//! Each answer, view row, log line and report line of the run is searched for the marker.

use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::time::Duration;

use std::cell::RefCell;

use serde_json::{json, Value};
use weft_client::Expect;
use weft_platform::local::stub::{StubEvent, StubWorkloads};
use weft_testkit::{cloudspec, http_json, TempDir};

use crate::host_paths::{deployer, follow, lines, operator, wait_until, workload_of, World};

/// A marker value made in this test run, never in an answer, a row or a log line.
fn marker(label: &str) -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());
    format!("marker-{label}-{nanos:x}")
}

/// `weft secret set <name>` against the control host of `w`, in its account's scope, with `value`
/// on standard input.
fn set_secret(w: &World, name: &str, value: &str) -> Output {
    let mut child = Command::new(weft_testkit::control_host_binary())
        .args(["secret", "set", name, "--control"])
        .arg(format!("http://{}", w.host.address()))
        .args(["--scope", &w.process.scope_id])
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

/// The text of a view answer, kept for the search.
fn view(w: &World, name: &str, params: &[(&str, &str)], seen: &mut Vec<String>) -> Value {
    let body = w.client.view(name, params).ok_body(200);
    seen.push(body.to_string());
    body
}

fn rows(body: &Value) -> Vec<Value> {
    body["rows"].as_array().cloned().unwrap_or_default()
}

/// `GET /weft/providers` as the cluster operator.
fn providers(w: &World, seen: &mut Vec<String>) -> Value {
    let caller = json!({"actor": "weft.actors.ClusterOperator", "caller": {}}).to_string();
    let answer = http_json::request(
        &format!("http://{}", w.host.address()),
        "GET",
        "/weft/providers",
        &[("X-Weft-Caller", caller.as_str())],
        b"",
        Duration::from_secs(10),
    )
    .expect("the host answers");
    let text = String::from_utf8_lossy(&answer.body).into_owned();
    assert_eq!(answer.status, 200, "{text}");
    seen.push(text.clone());
    serde_json::from_str(&text).expect("JSON")
}

fn mode(path: &Path) -> u32 {
    std::fs::metadata(path)
        .unwrap_or_else(|error| panic!("{}: {error}", path.display()))
        .permissions()
        .mode()
        & 0o777
}

/// Acceptance 1, 2 and 3. A value entered with `weft secret set` (an `Enabled` version of
/// `AddSecretVersion`) is delivered once at the start of the part granted it, through an
/// environment file of mode 0600 that is gone after the start, with one `SecretDelivery`; the
/// marker is in no answer, view row, log line or report line, and the store file holds it in no
/// clear text. Then, with the store as the registry's secret source, a claude member whose secret
/// is stored is Ready, the other `secret-missing` until its value is entered.
#[test]
fn a_stored_value_is_delivered_once_at_start_and_appears_nowhere_else() {
    let dir = TempDir::new();
    let (deployer_json, home) = deployer(dir.path());
    let w = World::new_platform_with(&["--secret-store", "{dir}/secrets"]);
    let store_dir = w.host.dir().join("secrets");
    let mut seen: Vec<String> = Vec::new();
    operator(
        &w.client,
        "weft.identity.CreateTrustDomain",
        json!({"cloud_id": w.cloud_id, "name": "weft.local", "signing_key_ref": "local-key-1", "document_ttl_seconds": 600}),
        "created",
    );
    let node = w.node(&w.hosts, &deployer_json);
    let pool = json!({
        "kind": "process",
        "in": "workstation",
        "command": ["/usr/local/bin/credential-pool", "--listen", "127.0.0.1:0"],
        "run_as": {"user": "deployer"},
        "isolation": "none",
        "environment_files": [{"path": "${home}/pool-credentials.env"}],
    });
    let workstation = json!({"kind": "scope", "placement": {"host": w.name_of(&node)}});
    let applied = w.process.apply(
        &w.client,
        &cloudspec::submission_with(&[("workstation", workstation), ("pool", pool)], &[]),
    );
    assert_eq!(applied.status, 202, "{}", applied.body);
    seen.push(applied.body.to_string());
    let workload = workload_of(&applied.body, "pool");
    let p = &w.process;
    let identity = format!(
        "{}/{}/{}/pool",
        p.scope_id, p.formation_id, p.environment_id
    );

    // Outcome 2: the operator's command prints the name and the version only.
    let value = marker("a");
    let output = set_secret(&w, "model-credential-a", &value);
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(output.status.success(), "{stdout}{stderr}");
    let words: Vec<&str> = stdout.split_whitespace().collect();
    assert!(
        matches!(words.as_slice(), ["secret", "model-credential-a", "version", id] if id.len() == 36),
        "{stdout}"
    );
    seen.push(stdout);
    seen.push(stderr);

    let secrets = view(
        &w,
        "weft.secrets.Secrets",
        &[("scope_id", &p.scope_id)],
        &mut seen,
    );
    let secret_id = rows(&secrets)
        .iter()
        .find(|row| row["name"] == json!("model-credential-a"))
        .and_then(|row| row["secret_id"].as_str().map(str::to_owned))
        .unwrap_or_else(|| panic!("no secret in {secrets}"));
    let granted = w
        .client
        .command(
            "weft.secrets.GrantSecret",
            "weft.actors.AccountAdmin",
            p.caller.clone(),
            json!({
                "secret_id": secret_id, "scope_id": p.scope_id, "key": "value", "identity": identity,
                "mode": "EnvVar", "target": "MODEL_CREDENTIAL_A", "pin": "Latest",
                "pinned_version_id": null,
            }),
        )
        .expect("the control host answers");
    assert_eq!(
        granted.body["outcome"],
        json!("granted"),
        "{}",
        granted.body
    );
    seen.push(granted.body.to_string());

    let stub: &'static StubWorkloads = Box::leak(Box::new(StubWorkloads::new()));
    let report = dir.path().join("report.jsonl");
    follow(&w, &node, stub, &report);
    wait_until(
        "the pool does not read Running",
        || format!("{:?} {:?}", w.instances_of(&workload), lines(&report)),
        || {
            w.instances_of(&workload)
                .iter()
                .any(|row| row["state"] == "Running")
        },
    );

    // The value reached the start, through the environment file.
    let starts: Vec<_> = stub
        .events()
        .into_iter()
        .filter_map(|event| match event {
            StubEvent::Started { spec, .. } => Some(spec),
            _ => None,
        })
        .collect();
    assert_eq!(starts.len(), 1, "one start");
    assert!(
        starts[0].env.get("MODEL_CREDENTIAL_A") == Some(&value),
        "the start did not get the value"
    );
    let file = home.join("pool-credentials.env");
    wait_until(
        "the environment file is not removed after the start",
        || file.display().to_string(),
        || !file.exists(),
    );

    // One SecretDelivery for the one start.
    let deliveries = view(
        &w,
        "weft.secrets.SecretDeliveries",
        &[("secret_id", &secret_id)],
        &mut seen,
    );
    let delivered = rows(&deliveries);
    assert_eq!(delivered.len(), 1, "{deliveries}");
    assert_eq!(delivered[0]["identity"], json!(identity));

    // Acceptance 3: the store as the registry's secret source.
    let config = dir.path().join("providers.yaml");
    std::fs::write(
        &config,
        "- name: claude\n  adapter: claude\n  contributes: [credentials]\n  settings:\n    members:\n      - {secret: model-credential-a, model: claude-sonnet-4-5, cap: 4}\n      - {secret: model-credential-b, model: claude-sonnet-4-5, cap: 4}\n",
    )
    .expect("the config writes");
    let config_arg = config.to_str().expect("UTF-8").to_owned();
    let w = w.restart_with(&["--providers", &config_arg]);
    let p = &w.process;
    let member_states = |body: &Value| -> Vec<(String, Value)> {
        body["rows"][0]["members"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|member| {
                (
                    member["state"].as_str().unwrap_or_default().to_owned(),
                    member["reason"].clone(),
                )
            })
            .collect()
    };
    let last = RefCell::new(Value::Null);
    wait_until(
        "the provider is not checked",
        || last.borrow().to_string(),
        || {
            let body = providers(&w, &mut Vec::new());
            let done = body["rows"][0]["reason"] != json!("unchecked");
            *last.borrow_mut() = body;
            done
        },
    );
    let body = providers(&w, &mut seen);
    assert_eq!(body["rows"][0]["reason"], json!("secret-missing"), "{body}");
    assert_eq!(
        member_states(&body),
        vec![
            ("Ready".to_owned(), Value::Null),
            ("Registered".to_owned(), json!("secret-missing")),
        ],
        "{body}"
    );
    let other = marker("b");
    let output = set_secret(&w, "model-credential-b", &other);
    assert!(output.status.success(), "{output:?}");
    seen.push(String::from_utf8_lossy(&output.stdout).into_owned());
    seen.push(String::from_utf8_lossy(&output.stderr).into_owned());
    wait_until(
        "the provider does not leave secret-missing",
        || last.borrow().to_string(),
        || {
            let body = providers(&w, &mut Vec::new());
            let done = body["rows"][0]["state"] == json!("Ready");
            *last.borrow_mut() = body;
            done
        },
    );
    let shown = providers(&w, &mut seen);
    assert!(
        member_states(&shown)
            .iter()
            .all(|(state, _)| state == "Ready"),
        "{shown}"
    );

    // Acceptance 1 and outcome 5: the markers appear nowhere.
    for (name, params) in [
        ("weft.secrets.SecretBackends", vec![]),
        (
            "weft.secrets.Secrets",
            vec![("scope_id", p.scope_id.as_str())],
        ),
        (
            "weft.secrets.SecretVersions",
            vec![("secret_id", secret_id.as_str())],
        ),
        (
            "weft.secrets.SecretGrants",
            vec![("secret_id", secret_id.as_str())],
        ),
        ("weft.workloads.Instances", vec![]),
    ] {
        view(&w, name, &params, &mut seen);
    }
    seen.push(std::fs::read_to_string(w.host.log_path()).expect("the log reads"));
    seen.push(std::fs::read_to_string(&report).unwrap_or_default());
    for (at, text) in seen.iter().enumerate() {
        assert!(
            !text.contains(&value) && !text.contains(&other),
            "a marker is in the text {at} of this run"
        );
    }

    // Acceptance 2: the store file holds no value in clear; it and the key are mode 0600.
    let stored = std::fs::read(store_dir.join("secrets.store")).expect("the store reads");
    for value in [&value, &other] {
        assert!(
            !stored
                .windows(value.len())
                .any(|window| window == value.as_bytes()),
            "the store file holds a value in clear"
        );
    }
    assert_eq!(mode(&store_dir.join("secrets.store")), 0o600);
    assert_eq!(mode(&store_dir.join("secrets.key")), 0o600);
}

/// Outcome 2: without a value on standard input the command refuses and sends nothing.
#[test]
fn the_command_refuses_an_empty_value() {
    let w = World::new_with(&["--secret-store", "{dir}/secrets"]);
    let output = set_secret(&w, "empty", "");
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("no value"),
        "{output:?}"
    );
    let secrets = w
        .client
        .view("weft.secrets.Secrets", &[("scope_id", &w.process.scope_id)])
        .ok_body(200);
    assert_eq!(rows(&secrets), Vec::<Value>::new(), "{secrets}");
}

/// The secrets of the local weft's members file and the variable each is granted as: the upper
/// snake case of the secret's name (`tools/local-weft.sh`, `model_gateway::variable_of`).
const MEMBER_SECRETS: [(&str, &str); 2] = [
    ("model-credential-a", "MODEL_CREDENTIAL_A"),
    ("model-credential-b", "MODEL_CREDENTIAL_B"),
];

/// The environment of each start of `workload` the stub made, in order.
fn starts_of(stub: &StubWorkloads) -> Vec<std::collections::BTreeMap<String, String>> {
    stub.events()
        .into_iter()
        .filter_map(|event| match event {
            StubEvent::Started { spec, .. } => Some(spec.env.clone()),
            _ => None,
        })
        .collect()
}

/// `story:local-weft-secret-delivery`, acceptance 1 and outcomes 2 and 3. The steps of
/// `tools/local-weft.sh apply`: a trust domain, each secret of
/// `deploy/local/model-gateway-host.members.json` made without a value, as a `Platform` secret of
/// the platform's scope, then the apply of a submission whose part `gateway` names each as a grant
/// to the variable its program reads (cloudspec 7cc0c24): the apply grants them, and an apply of
/// the same grants again keeps them. With no value the part starts and
/// its start holds neither variable. The operator enters a value for `model-credential-a` with
/// `weft secret set`; the next apply starts the part again, and that start holds the value as
/// `MODEL_CREDENTIAL_A`, with one `SecretDelivery`, and `MODEL_CREDENTIAL_B` not at all. The
/// programs `credential-pool` (over the members file of the local weft) and `model-gateway`
/// (with that start's environment) then answer through the stub provider for member `a`, which
/// the provider sees calling with the value, and refuse member `b` with `credential_missing`
/// naming its secret. The marker is in no answer, view row, log line or report line.
#[test]
fn a_token_entered_by_the_operator_reaches_the_gateway_at_its_next_start() {
    use crate::model_gateway_host::{post, Program, GATEWAY, POOL};

    let dir = TempDir::new();
    let (deployer_json, home) = deployer(dir.path());
    let w = World::new_platform_with(&["--secret-store", "{dir}/secrets"]);
    let p = &w.process;
    let mut seen: Vec<String> = Vec::new();
    operator(
        &w.client,
        "weft.identity.CreateTrustDomain",
        json!({"cloud_id": w.cloud_id, "name": "weft.local", "signing_key_ref": "local-key-1", "document_ttl_seconds": 600}),
        "created",
    );
    let node = w.node(&w.hosts, &deployer_json);
    let identity = format!(
        "{}/{}/{}/gateway",
        p.scope_id, p.formation_id, p.environment_id
    );
    let members_file =
        weft_testkit::repo_root().join("deploy/local/model-gateway-host.members.json");
    let members: Value =
        serde_json::from_slice(&std::fs::read(&members_file).expect("the members file reads"))
            .expect("the members file is JSON");
    let named: Vec<&str> = members
        .as_array()
        .expect("a list")
        .iter()
        .filter_map(|member| member["secret"].as_str())
        .collect();
    assert_eq!(
        named,
        MEMBER_SECRETS.map(|(secret, _)| secret).to_vec(),
        "the members file names the secrets the local weft grants"
    );
    for (secret, variable) in MEMBER_SECRETS {
        assert_eq!(weft_testkit::model_gateway::variable_of(secret), variable);
    }

    // The secrets, `Platform` secrets of the platform's scope, without a value; their grants are
    // the gateway part's, as `generate weft` writes them (cloudspec 7cc0c24).
    let backends = view(&w, "weft.secrets.SecretBackends", &[], &mut seen);
    let backend_id = rows(&backends)[0]["backend_id"].clone();
    let mut secret_ids = Vec::new();
    let mut grants = Vec::new();
    for (secret, variable) in MEMBER_SECRETS {
        let created = w
            .client
            .command(
                "weft.secrets.CreateSecret",
                "weft.actors.AccountAdmin",
                p.caller.clone(),
                json!({"scope_id": p.scope_id, "scope": "Platform", "path": null, "name": secret, "backend_id": backend_id}),
            )
            .expect("the control host answers");
        assert_eq!(
            created.body["outcome"],
            json!("created"),
            "{}",
            created.body
        );
        let secret_id = created.body["published"][0]["payload"]["secret_id"]
            .as_str()
            .expect("a secret id")
            .to_owned();
        seen.push(created.body.to_string());
        secret_ids.push(secret_id);
        grants
            .push(json!({"secret": secret, "mode": "EnvVar", "target": variable, "pin": "Latest"}));
    }

    // The gateway as model-gateway-host gives it: its credentials file in the deployer's home.
    let gateway = json!({
        "kind": "process",
        "in": "workstation",
        "command": ["/usr/local/bin/model-gateway", "--listen", "127.0.0.1:8400"],
        "run_as": {"user": "deployer"},
        "isolation": "none",
        "environment_files": [{"path": "${home}/.config/model-gateway/credentials.env"}],
        "grants": grants,
    });
    let workstation = json!({"kind": "scope", "placement": {"host": w.name_of(&node)}});
    let submission =
        cloudspec::submission_with(&[("workstation", workstation), ("gateway", gateway)], &[]);
    let stub: &'static StubWorkloads = Box::leak(Box::new(StubWorkloads::new()));
    let report = dir.path().join("report.jsonl");
    follow(&w, &node, stub, &report);
    let file = home.join(".config/model-gateway/credentials.env");
    let started = |count: usize| {
        wait_until(
            "the gateway does not start",
            || {
                let said: Vec<Value> = lines(&report)
                    .into_iter()
                    .filter(|line| line.get("pass").is_none())
                    .collect();
                format!("{} starts, report {said:?}", starts_of(stub).len())
            },
            || starts_of(stub).len() >= count,
        );
        wait_until(
            "the environment file is not removed after the start",
            || file.display().to_string(),
            || !file.exists(),
        );
    };

    // Outcome 3: with no value the part starts and holds no variable of a member.
    let applied = p.apply(&w.client, &submission);
    assert_eq!(applied.status, 202, "{}", applied.body);
    let granted: Vec<(Value, Value)> = applied.body["grants"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|g| (g["secret"].clone(), g["target"].clone()))
        .collect();
    assert_eq!(
        granted,
        MEMBER_SECRETS
            .map(|(secret, variable)| (json!(secret), json!(variable)))
            .to_vec(),
        "{}",
        applied.body
    );
    for secret_id in &secret_ids {
        let grants = view(
            &w,
            "weft.secrets.SecretGrants",
            &[("secret_id", secret_id)],
            &mut seen,
        );
        let identities: Vec<Value> = rows(&grants)
            .iter()
            .map(|g| g["identity"].clone())
            .collect();
        assert_eq!(identities, vec![json!(identity)], "{grants}");
    }
    seen.push(applied.body.to_string());
    started(1);
    let first = &starts_of(stub)[0];
    for (_, variable) in MEMBER_SECRETS {
        assert!(
            !first.contains_key(variable),
            "{variable} at a start with no value"
        );
    }

    // The operator enters a value; the next apply starts the part again with it.
    let value = marker("token");
    let output = set_secret(&w, "model-credential-a", &value);
    assert!(output.status.success(), "{output:?}");
    seen.push(String::from_utf8_lossy(&output.stdout).into_owned());
    seen.push(String::from_utf8_lossy(&output.stderr).into_owned());
    let applied = p.apply(&w.client, &submission);
    assert_eq!(applied.status, 202, "{}", applied.body);
    for secret_id in &secret_ids {
        let grants = view(
            &w,
            "weft.secrets.SecretGrants",
            &[("secret_id", secret_id)],
            &mut seen,
        );
        assert_eq!(
            rows(&grants).len(),
            1,
            "the grant of the first apply is kept: {grants}"
        );
    }
    seen.push(applied.body.to_string());
    started(2);
    let second = starts_of(stub)[1].clone();
    assert!(
        second.get("MODEL_CREDENTIAL_A") == Some(&value),
        "the second start did not get the value of model-credential-a"
    );
    assert!(
        !second.contains_key("MODEL_CREDENTIAL_B"),
        "a variable with no value"
    );
    for (secret_id, want) in secret_ids.iter().zip([1, 0]) {
        let deliveries = view(
            &w,
            "weft.secrets.SecretDeliveries",
            &[("secret_id", secret_id)],
            &mut seen,
        );
        assert_eq!(rows(&deliveries).len(), want, "{deliveries}");
    }

    // The pool and the gateway programs with that start's environment.
    let provider = std::sync::Arc::new(weft_testkit::provider_stub::Stub::new(Duration::ZERO));
    let served = std::sync::Arc::clone(&provider);
    let provider_address = http_json::serve("127.0.0.1:0", move |request| served.route(request))
        .expect("the stub provider listens");
    let pool = Program::start(
        POOL,
        &[
            "--listen".into(),
            "127.0.0.1:0".into(),
            "--members".into(),
            members_file.display().to_string(),
        ],
        &[],
        dir.path().join("pool.log"),
    );
    let envs: Vec<(&str, &str)> = second
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    let gateway_log = dir.path().join("gateway.log");
    let gateway = Program::start(
        GATEWAY,
        &[
            "--listen".into(),
            "127.0.0.1:0".into(),
            "--pool".into(),
            pool.url(),
            "--provider".into(),
            format!("http://{provider_address}"),
        ],
        &envs,
        gateway_log.clone(),
    );
    let invoke = || {
        post(
            &gateway.url(),
            "/invoke",
            &json!({"model": "stub-model", "version": "1", "input": "hello"}),
        )
    };
    let (status, answer) = invoke();
    assert_eq!(status, 200, "{answer}");
    assert_eq!(answer["member_id"], json!("a"), "{answer}");
    seen.push(answer.to_string());
    assert!(
        provider.credentials_seen() == vec![value.clone()],
        "the provider was not called with the value of member a"
    );
    let (status, refused) = invoke();
    assert_eq!(status, 500, "{refused}");
    assert_eq!(refused["error"], json!("credential_missing"), "{refused}");
    assert_eq!(refused["secret"], json!("model-credential-b"), "{refused}");
    assert_eq!(
        refused["variable"],
        json!("MODEL_CREDENTIAL_B"),
        "{refused}"
    );
    seen.push(refused.to_string());
    assert_eq!(
        provider.credentials_seen().len(),
        1,
        "member b called the provider"
    );

    // Acceptance 1: the marker appears nowhere.
    for path in ["/views/Members", "/views/Sessions"] {
        let (_, rows) = crate::model_gateway_host::get(&pool.url(), path);
        seen.push(rows.to_string());
    }
    for secret_id in &secret_ids {
        for name in ["weft.secrets.SecretVersions", "weft.secrets.SecretGrants"] {
            view(&w, name, &[("secret_id", secret_id)], &mut seen);
        }
    }
    view(
        &w,
        "weft.secrets.Secrets",
        &[("scope_id", &p.scope_id)],
        &mut seen,
    );
    view(&w, "weft.workloads.Instances", &[], &mut seen);
    seen.push(std::fs::read_to_string(w.host.log_path()).expect("the log reads"));
    seen.push(std::fs::read_to_string(&report).unwrap_or_default());
    seen.push(std::fs::read_to_string(&gateway_log).unwrap_or_default());
    seen.push(std::fs::read_to_string(dir.path().join("pool.log")).unwrap_or_default());
    for (at, text) in seen.iter().enumerate() {
        assert!(
            !text.contains(&value),
            "the marker is in the text {at} of this run"
        );
    }
}
