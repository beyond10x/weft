//! Secrets on the control host (`story:ports-cloud-secret-store-local`): the backend
//! `ClusterStore` behind the port `secret-store`, the delivery of a starting instance's secrets
//! through an environment file, the provider registry's secret source, and the operator's command
//! that enters a value.
//!
//! - `--secret-store <dir>` opens [`ClusterStore`] in `<dir>` and gives it to the ports
//!   ([`weft_impl::Ports::set_secret_store`]); [`register_backend`] registers it once as the
//!   backend [`BACKEND`] (`weft.secrets.RegisterSecretBackend`, kind `ClusterStore`, as the
//!   cluster operator).
//! - Delivery ([`deliver_at_start`]): when `weft.workloads.RecordArtifactVerified` moved an
//!   instance to `Starting`, before its answer reaches the node agent, each `Active` grant of mode
//!   `EnvVar` to the instance's workload identity is delivered in one unit: an identity document
//!   (`weft.identity.IssueIdentityDocument` under the cloud's trust domain), then one
//!   `weft.secrets.DeliverSecret` per grant, as the control plane; each records one
//!   `weft.secrets.SecretDelivery`. The values are then read from the store and written as
//!   `NAME=value` lines into the instance's first environment file, created with mode 0600 (a
//!   file that exists is not written: it is not weft's), its missing directories with mode 0700.
//!   A grant whose secret has no `Enabled` version yet is not delivered (no `DeliverSecret`, no
//!   line; stderr names the secret and the variable): the file is written with the others, empty
//!   when none has a value, so the instance still starts (`story:local-weft-secret-delivery`).
//!   The node agent reads it as it starts the process. [`remove_after_start`] removes it once the
//!   instance is no longer `Starting`.
//! - [`StoreSecrets`]: the registry's [`SecretSource`] over the store, by a secret's name among the
//!   `Platform` secrets of the open scope marked as the platform's ([`platform_scope`], cloudspec
//!   7cc0c24): the newest `Enabled` version of the `Active` secret of that name.
//! - [`cli`]: `weft secret set <name> [--key <key>] --control <url> --scope <scope_id>` reads a
//!   value from standard input (no echo on a terminal), creates the secret in the scope when it has
//!   none of that name, sends `weft.secrets.AddSecretVersion` with the value under `<key>` (`value`
//!   without `--key`) and prints the name and the version only.
//!
//! No value is written to a log line, an event, a row, an answer or standard output.

use std::io::{BufRead, IsTerminal, Read, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use weft_impl::behaviour::{
    InstanceStorage, ScopeStorage, SecretBackendStorage, SecretGrantStorage, SecretStorage,
    SecretVersionStorage, TrustDomainStorage, WorkloadStorage,
};
use weft_impl::context::{instant, CallerAttributes};
use weft_impl::Ports;
use weft_platform::cloud::{Secret, SecretStore};
use weft_platform::providers::{HttpClient, HttpRequest, PlainHttp, SecretSource};
use weft_server::http::Request;
use weft_server::{weft_api, weft_control};
use weft_types::actor::{Actor, Caller};
use weft_types::identity::TrustDomainState;
use weft_types::primitives::Uuid;
use weft_types::scope::ScopeState;
use weft_types::secrets::{
    DeliveryMode, SecretGrantState, SecretScope, SecretState, SecretVersionSnapshot,
    SecretVersionState, VersionPin,
};
use weft_types::shared::{InstanceId, ScopeId, SecretId};
use weft_types::workloads::InstanceState;

pub use weft_platform::local::secret_store::ClusterStore;

use crate::{Host, Unit};

/// The name the control host registers its `ClusterStore` under.
pub const BACKEND: &str = "cluster-store";

/// The command that moves an instance to `Starting`.
pub const START: &str = "weft.workloads.RecordArtifactVerified";

/// Sends `command` with `input` in `unit` as the system actor `actor`; a refusal aborts the unit.
fn send(
    unit: &mut Unit<'_>,
    ports: &Ports,
    actor: Actor,
    command: &str,
    input: &Value,
) -> Result<Value, String> {
    let short = command.rsplit('.').next().unwrap_or(command);
    let request = Request {
        method: "POST".to_owned(),
        path: format!("/weft/commands/{short}"),
        body: input.to_string().into_bytes(),
        ..Request::default()
    };
    let caller = Caller { actor };
    let answer = unit.run(Some(command), Some(actor.name()), |system| {
        ports.set_caller(CallerAttributes::default());
        if weft_api::ROUTES
            .iter()
            .any(|(_, path)| *path == request.path)
        {
            weft_api::dispatch_with_events(system, Some(&caller), &request)
        } else {
            weft_control::dispatch_with_events(system, Some(&caller), &request)
        }
    });
    if (200..300).contains(&answer.status) {
        Ok(serde_json::from_str(&answer.body).unwrap_or(Value::Null))
    } else {
        unit.abort();
        Err(format!("{command}: {} {}", answer.status, answer.body))
    }
}

fn published(body: &Value, field: &str) -> String {
    body["published"][0]["payload"][field]
        .as_str()
        .unwrap_or_default()
        .to_owned()
}

/// Registers the store as the backend [`BACKEND`] unless a backend of that name exists.
///
/// # Errors
///
/// The refusal of `weft.secrets.RegisterSecretBackend` (`unreachable` when the store's probe
/// fails).
pub fn register_backend(host: &Host) -> Result<(), String> {
    let ports = host.ports();
    if SecretBackendStorage::list(ports)
        .iter()
        .any(|row| row.data.name == BACKEND)
    {
        return Ok(());
    }
    host.unit(|unit| {
        send(
            unit,
            ports,
            Actor::ClusterOperator,
            "weft.secrets.RegisterSecretBackend",
            &json!({"name": BACKEND, "kind": "ClusterStore", "address": null}),
        )
        .map(|_| ())
    })
}

/// The version a grant delivers: its pinned one, else the secret's newest `Enabled` one.
fn version_of(
    ports: &Ports,
    secret_id: &SecretId,
    pinned: Option<&str>,
) -> Option<SecretVersionSnapshot> {
    let mut versions: Vec<SecretVersionSnapshot> = SecretVersionStorage::list(ports)
        .into_iter()
        .filter(|row| &row.data.secret_id == secret_id)
        .collect();
    if let Some(pinned) = pinned {
        return versions
            .into_iter()
            .find(|row| row.data.version_id.0 .0 == pinned);
    }
    versions.sort_by_key(|row| instant(&row.data.created_at));
    versions
        .pop()
        .filter(|row| row.state == SecretVersionState::Enabled)
}

/// Delivers the secrets granted to the workload identity of `instance_id`, which
/// `weft.workloads.RecordArtifactVerified` just moved to `Starting`; answers the environment file
/// written, or `None` when the instance has no grant of mode `EnvVar` or the host no store. A
/// grant whose secret has no `Enabled` version is left out; with none left the file is written
/// empty and nothing is recorded.
///
/// # Errors
///
/// Why nothing was delivered: no environment file to write, a file that exists, no trust domain
/// or node, a refused command (the unit then records nothing), a value the store does not return
/// or one that holds a line break. A message names files, ids and refusals, never a value.
pub fn deliver_at_start(host: &Host, instance_id: &str) -> Result<Option<PathBuf>, String> {
    let ports = host.ports();
    let Some(store) = ports.secret_store() else {
        return Ok(None);
    };
    let Some(instance) = InstanceStorage::get(ports, &InstanceId(Uuid(instance_id.to_owned())))
    else {
        return Ok(None);
    };
    if instance.state != InstanceState::Starting {
        return Ok(None);
    }
    let Some(workload) = WorkloadStorage::get(ports, &instance.data.workload_id) else {
        return Ok(None);
    };
    let identity = workload.data.identity.clone();
    let grants: Vec<_> = SecretGrantStorage::list(ports)
        .into_iter()
        .filter(|row| {
            row.state == SecretGrantState::Active
                && row.data.identity == identity
                && row.data.mode == DeliveryMode::EnvVar
        })
        .collect();
    if grants.is_empty() {
        return Ok(None);
    }
    let path = instance
        .data
        .environment_files
        .as_ref()
        .and_then(|files| files.first())
        .map(|file| PathBuf::from(&file.path))
        .ok_or_else(|| {
            format!("instance {instance_id} has secrets granted and names no environment file")
        })?;
    if path.exists() {
        return Err(format!(
            "{}: exists; weft writes only an environment file it makes",
            path.display()
        ));
    }
    let mut plan = Vec::with_capacity(grants.len());
    for grant in &grants {
        let pinned = match grant.data.pin {
            VersionPin::Pinned => grant
                .data
                .pinned_version_id
                .as_ref()
                .map(|id| id.0 .0.as_str()),
            VersionPin::Latest => None,
        };
        match version_of(ports, &grant.data.secret_id, pinned) {
            Some(version) => plan.push((grant.clone(), version)),
            None => eprintln!(
                "weft: secrets: instance {instance_id}: secret {} has no Enabled version; {} is not delivered",
                grant.data.secret_id.0.0, grant.data.target.0
            ),
        }
    }
    if let Some(parent) = path.parent().filter(|parent| !parent.exists()) {
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(parent)
            .map_err(|error| format!("{}: {error}", parent.display()))?;
    }
    if plan.is_empty() {
        write_new(&path, "")?;
        return Ok(Some(path));
    }
    let trust_domain = TrustDomainStorage::list(ports)
        .into_iter()
        .find(|row| row.state != TrustDomainState::Retired)
        .ok_or("no trust domain to issue an identity document under")?;
    let node_id = instance
        .data
        .node_id
        .clone()
        .ok_or_else(|| format!("instance {instance_id} is on no node"))?;
    host.unit(|unit| -> Result<(), String> {
        let issued = send(
            unit,
            ports,
            Actor::ControlPlane,
            "weft.identity.IssueIdentityDocument",
            &json!({
                "trust_domain_id": trust_domain.data.trust_domain_id.0 .0,
                "instance_id": instance_id,
                "node_id": node_id.0 .0,
                "workload_id": instance.data.workload_id.0 .0,
                "scope_id": instance.data.scope_id.0 .0,
                "format": "X509Svid",
            }),
        )?;
        let document = published(&issued, "identity_document_id");
        for (grant, version) in &plan {
            send(
                unit,
                ports,
                Actor::ControlPlane,
                "weft.secrets.DeliverSecret",
                &json!({
                    "grant_id": grant.data.grant_id.0 .0,
                    "secret_id": grant.data.secret_id.0 .0,
                    "version_id": version.data.version_id.0 .0,
                    "instance_id": instance_id,
                    "identity": identity.0,
                    "identity_document_id": document,
                }),
            )?;
        }
        Ok(())
    })?;
    let mut text = String::new();
    for (grant, version) in &plan {
        let value = store
            .get(&version.data.value_ref.0)
            .map_err(|refusal| format!("{}: {refusal}", grant.data.target.0))?;
        let value = value.reveal_for_delivery();
        if value.contains(['\n', '\r']) {
            return Err(format!(
                "the value for {} holds a line break, which an environment file cannot carry",
                grant.data.target.0
            ));
        }
        text.push_str(&grant.data.target.0);
        text.push('=');
        text.push_str(value);
        text.push('\n');
    }
    write_new(&path, &text)?;
    Ok(Some(path))
}

/// Writes `text` into the new file `path`, created with mode 0600; a file that exists is refused.
fn write_new(path: &Path, text: &str) -> Result<(), String> {
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .and_then(|mut file| file.write_all(text.as_bytes()))
        .map_err(|error| format!("{}: {error}", path.display()))
}

/// Removes each environment file [`deliver_at_start`] wrote whose instance is no longer
/// `Starting` (or no longer exists); answers the files it removed.
pub fn remove_after_start(ports: &Ports, written: &mut Vec<(String, PathBuf)>) -> Vec<PathBuf> {
    let mut removed = Vec::new();
    written.retain(|(instance_id, path)| {
        let starting = InstanceStorage::get(ports, &InstanceId(Uuid(instance_id.clone())))
            .is_some_and(|row| row.state == InstanceState::Starting);
        if starting {
            return true;
        }
        let _ = std::fs::remove_file(path);
        removed.push(path.clone());
        false
    });
    removed
}

/// The provider registry's secret source over the store: a name resolves to the newest `Enabled`
/// version of the `Active` secret of that name, of kind `Platform`, in the open scope marked as
/// the platform's (`weft.scope.Scope.platform`, cloudspec 7cc0c24, `story:platform-secret`): no
/// reserved name or prefix, and nothing while no open scope is marked.
pub struct StoreSecrets {
    ports: Ports,
    store: Arc<dyn SecretStore>,
}

impl StoreSecrets {
    /// The source over `ports`' platform secrets, read from `store`.
    pub fn new(ports: Ports, store: Arc<dyn SecretStore>) -> Self {
        Self { ports, store }
    }
}

/// The open scope marked as the platform's, if one is.
pub fn platform_scope(ports: &Ports) -> Option<ScopeId> {
    ScopeStorage::list(ports)
        .into_iter()
        .find(|row| row.data.platform == Some(true) && row.state == ScopeState::Open)
        .map(|row| row.data.scope_id)
}

impl SecretSource for StoreSecrets {
    fn resolve(&self, name: &str) -> Option<Secret> {
        let platform = platform_scope(&self.ports)?;
        let secret = SecretStorage::list(&self.ports).into_iter().find(|row| {
            row.state == SecretState::Active
                && row.data.scope == SecretScope::Platform
                && row.data.scope_id == platform
                && row.data.name.0 == name
        })?;
        let version = version_of(&self.ports, &secret.data.secret_id, None)?;
        self.store.get(&version.data.value_ref.0).ok()
    }

    /// The number of versions, secrets and scopes held: a value added, a secret created or the
    /// platform's scope opened changes it.
    fn generation(&self) -> u64 {
        let count = SecretVersionStorage::list(&self.ports).len()
            + SecretStorage::list(&self.ports).len()
            + ScopeStorage::list(&self.ports).len();
        u64::try_from(count).unwrap_or(u64::MAX)
    }
}

/// The usage line of [`cli`].
pub const USAGE: &str =
    "usage: weft secret set <name> [--key <key>] --control <http://host:port> --scope <scope_id>";

/// How long one request of [`cli`] waits.
const CLI_TIMEOUT: Duration = Duration::from_secs(30);

/// `weft secret set <name> [--key <key>] --control <url> --scope <scope_id>` (`args` after
/// `secret`): reads the value from standard input, without echo when it is a terminal (one line),
/// else to its end less one trailing line break; creates the secret (backend [`BACKEND`]) when the
/// scope has none of that name, of kind `Platform` when the `Scopes` view marks the scope as the
/// platform's (cloudspec 7cc0c24, `story:platform-secret`: a provider's token or a model
/// credential), else of kind `Scope`; sends `weft.secrets.AddSecretVersion` as
/// `weft.actors.AccountAdmin` of the scope, the value under the one key `<key>`, `value` without
/// `--key` (`story:secret-set-key`: from cloudspec 48a2311 a grant names the key its variable
/// reads, such as `MODEL_CREDENTIAL_A`, and a version must hold every key an `Active` grant of the
/// secret names). Answers the line to print: `secret <name> version <version_id>`.
///
/// # Errors
///
/// Arguments that do not read, an empty value, no backend [`BACKEND`], or a request the control
/// host refuses; the message names the step and the refusal, never the value.
pub fn cli(args: &[String]) -> Result<String, String> {
    let (name, key, control, scope) = match args {
        [set, name, rest @ ..] if set == "set" => {
            let mut key = None;
            let mut control = None;
            let mut scope = None;
            let mut words = rest.iter();
            while let Some(word) = words.next() {
                let value = words
                    .next()
                    .ok_or_else(|| format!("{word} needs a value"))?;
                match word.as_str() {
                    "--key" => key = Some(value.clone()),
                    "--control" => control = Some(value.trim_end_matches('/').to_owned()),
                    "--scope" => scope = Some(value.clone()),
                    other => return Err(format!("unknown argument {other}")),
                }
            }
            (
                name.clone(),
                key.unwrap_or_else(|| "value".to_owned()),
                control.ok_or("--control <url> is required")?,
                scope.ok_or("--scope <scope_id> is required")?,
            )
        }
        _ => return Err("expected `secret set <name>`".to_owned()),
    };
    let value = read_value(&name)?;
    if value.reveal_for_delivery().is_empty() {
        return Err("no value on standard input".to_owned());
    }
    let client = Cli {
        http: PlainHttp::new(CLI_TIMEOUT),
        control,
        caller: json!({"actor": "weft.actors.AccountAdmin", "caller": {"scope_id": scope}})
            .to_string(),
    };
    let scopes = client.get("/weft/views/Scopes")?;
    let kind = if rows(&scopes)
        .any(|row| row["scope_id"] == json!(scope) && row["platform"] == json!(true))
    {
        "Platform"
    } else {
        "Scope"
    };
    let secrets = client.get(&format!("/weft/views/Secrets?scope_id={scope}"))?;
    let existing = rows(&secrets).find(|row| {
        row["name"] == json!(name)
            && row["scope"] == json!(kind)
            && row["state"] != json!("Deleted")
    });
    let secret_id = match existing.and_then(|row| row["secret_id"].as_str()) {
        Some(secret_id) => secret_id.to_owned(),
        None => {
            let backends = client.get("/weft/views/SecretBackends")?;
            let backend_id = rows(&backends)
                .find(|row| row["name"] == json!(BACKEND))
                .and_then(|row| row["backend_id"].as_str())
                .ok_or_else(|| {
                    format!("the control host has no backend {BACKEND}: start it with --secret-store <dir>")
                })?
                .to_owned();
            let created = client.command(
                "CreateSecret",
                &json!({"scope_id": scope, "scope": kind, "path": null, "name": name, "backend_id": backend_id}),
            )?;
            published(&created, "secret_id")
        }
    };
    // A secret of one value holds it under the key `value` (cloudspec e3d24e0, D-sec1 = B), or
    // under the key `--key` names: the one a grant of it asks for (cloudspec 48a2311).
    let body = json!({
        "secret_id": secret_id,
        "scope_id": scope,
        "keys": [key],
        "values": [value.reveal_for_delivery()],
    });
    let added = client.command("AddSecretVersion", &body)?;
    Ok(format!(
        "secret {name} version {}",
        published(&added, "version_id")
    ))
}

fn rows(view: &Value) -> impl Iterator<Item = &Value> {
    view["rows"].as_array().into_iter().flatten()
}

/// The value on standard input: one line read without echo from a terminal, else everything less
/// one trailing line break.
fn read_value(name: &str) -> Result<Secret, String> {
    read_hidden(&format!("value of secret {name}")).map(Secret::new)
}

/// The text on standard input: one line read without echo from a terminal, after `prompt` and
/// ` (not shown): ` on standard error, else everything less one trailing line break.
///
/// # Errors
///
/// Standard input that does not read; the message holds no input.
pub(crate) fn read_hidden(prompt: &str) -> Result<String, String> {
    let stdin = std::io::stdin();
    let mut text = String::new();
    if stdin.is_terminal() {
        eprint!("{prompt} (not shown): ");
        let _ = std::io::stderr().flush();
        let echo = Echo::off();
        let read = stdin.lock().read_line(&mut text);
        drop(echo);
        eprintln!();
        read.map_err(|error| format!("standard input: {error}"))?;
    } else {
        stdin
            .lock()
            .read_to_string(&mut text)
            .map_err(|error| format!("standard input: {error}"))?;
    }
    if text.ends_with('\n') {
        text.pop();
        if text.ends_with('\r') {
            text.pop();
        }
    }
    Ok(text)
}

/// The terminal's echo, off while this lives.
struct Echo(Option<libc::termios>);

impl Echo {
    fn off() -> Self {
        // SAFETY: `termios` is plain data that `tcgetattr` fills for the terminal on fd 0.
        unsafe {
            let mut settings: libc::termios = std::mem::zeroed();
            if libc::tcgetattr(0, &mut settings) != 0 {
                return Self(None);
            }
            let saved = settings;
            settings.c_lflag &= !libc::ECHO;
            if libc::tcsetattr(0, libc::TCSANOW, &settings) != 0 {
                return Self(None);
            }
            Self(Some(saved))
        }
    }
}

impl Drop for Echo {
    fn drop(&mut self) {
        if let Some(saved) = &self.0 {
            // SAFETY: restores the settings `tcgetattr` read for the same fd.
            unsafe {
                libc::tcsetattr(0, libc::TCSANOW, saved);
            }
        }
    }
}

/// The requests of [`cli`].
struct Cli {
    http: PlainHttp,
    control: String,
    caller: String,
}

impl Cli {
    fn send(&self, method: &'static str, path: &str, body: Vec<u8>) -> Result<Value, String> {
        let request = HttpRequest {
            method,
            url: format!("{}{path}", self.control),
            headers: vec![
                ("Content-Type".to_owned(), "application/json".to_owned()),
                ("X-Weft-Caller".to_owned(), self.caller.clone()),
            ],
            body,
        };
        let step = path.split('?').next().unwrap_or(path).to_owned();
        let answer = self
            .http
            .send(&request)
            .map_err(|error| format!("{step}: {error:?}"))?;
        let text = String::from_utf8_lossy(&answer.body).into_owned();
        if !(200..300).contains(&answer.status) {
            return Err(format!("{step}: {} {text}", answer.status));
        }
        serde_json::from_str(&text).map_err(|_| format!("{step}: not JSON"))
    }

    fn get(&self, path: &str) -> Result<Value, String> {
        self.send("GET", path, Vec::new())
    }

    fn command(&self, short: &str, input: &Value) -> Result<Value, String> {
        self.send(
            "POST",
            &format!("/weft/commands/{short}"),
            input.to_string().into_bytes(),
        )
    }
}
