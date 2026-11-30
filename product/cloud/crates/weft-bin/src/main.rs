//! `weft`: the control host binary.
//!
//! ```text
//! weft --state <path> --placement <Local|Hosts|Aws|Kubernetes> [--log <path>] [--port <n>]
//!      [--listen <address>] [--tick-ms <n>] [--docs-dir <dir>] [--providers <file>]
//!      [--secret-store <dir>] [--objects <dir>]
//! weft secret set <name> [--key <key>] --control <url> --scope <scope_id>
//! weft runpod pods|start|stop|terminate …
//! ```
//!
//! Serves the generated HTTP surfaces of `weft-api` and `weft-control` on loopback (default
//! `127.0.0.1`, port 0 binds an ephemeral one) over the SQLite state file `--state`, writing the
//! control host log to `--log` (default: the state file's path with `.log` appended). Once it
//! listens it prints one line, `listening <address> callers=<mode>`: `test-header` where the
//! build trusts the `X-Weft-Caller` header (cargo feature `test-callers`), `none` otherwise, in
//! which case every request is answered as no caller. The `test-header` build refuses a
//! `--listen` that is not loopback (exit 2). A state file another control host holds is refused
//! (exit 1); what opening repaired in the log is written to stderr. Before it listens it writes on
//! stderr what it does not run of the vendored blocks, one JSON line each
//! ([`weft_bin::not_run`]).
//!
//! `--placement` is the placement this control host serves, the setting `placement` of component
//! `weft-control` (cloudspec 00cddb2): `weft.infrastructure.CreateCloud` answers
//! `placement-not-served` for a cloud of another. It is required; another word is refused (exit 2).
//!
//! The same listener serves the node channel under `/node/` ([`node_channel`]): the node agent
//! dials it. Cloudspec submissions are taken, and the plans of their sources applied
//! ([`cloudspec_apply`]), under `/cloudspec/` ([`cloudspec`]).
//!
//! Every `--tick-ms` milliseconds (default 200, at least 1) the controllers run once
//! ([`weft_bin::Host::tick`]) under the same lock as the requests.
//!
//! With `--docs-dir <dir>` the built documentation site in `<dir>` is served under `/docs/`
//! ([`weft_bin::site`]); `/docs/weft-api`, `/docs/weft-control` and the
//! route of each domain page keep their answers. A `<dir>` that is not a directory is refused
//! (exit 2). Without it `/docs` is the documentation of both API documents, HTML for a browser
//! and Markdown for a tool ([`weft_bin::docs`]).
//!
//! With `--providers <file>` the providers of the YAML or JSON list in `<file>` are registered
//! ([`weft_bin::providers`], `docs/provider-registry.md`); a file it refuses stops the start (exit
//! 2). A provider's secrets resolve only with `--secret-store <dir>`, as the `Platform` secrets of
//! the open scope marked as the platform's (`weft.scope.Scope.platform`, opened by the cluster
//! operator with `OpenScope {platform: true}`, cloudspec 7cc0c24; [`StoreSecrets`]); otherwise,
//! and while no open scope is marked, every provider stays Registered with `secret-missing` and
//! none is called. `GET /weft/providers` lists them for the cluster operator, and `POST
//! /weft/providers/<name>/start` starts a Runpod preset the entry offers. The file is read
//! again every second; the test build (`test-callers`) also takes `--provider-reload-ms <n>`, a
//! shorter reload for the tests, which the usage does not name and any other build refuses.
//!
//! The member secrets of the providers' claude members are granted to the platform's part
//! `gateway` and the grants of removed members revoked on every tick, and the secret of a member
//! named by account is made ([`weft_bin::member_grants`], `story:claude-member-secrets`); `GET
//! /weft/managed-secrets` lists the secrets a provider manages, by their `managed_by`.
//!
//! With `--secret-store <dir>` the backend `ClusterStore` is an encrypted file in `<dir>`
//! ([`weft_bin::secrets`]): values entered with `weft secret set` are delivered to a starting
//! instance through an environment file of mode 0600. A store that does not open stops the start
//! (exit 2).
//!
//! With `--objects <dir>` the port `objects` is the `local` adapter in `<dir>`
//! ([`weft_platform::local::objects::LocalObjects`]): each tick makes the `Provisioning` buckets
//! there, reports their object counts and removes the `Deleted` ones
//! ([`weft_controllers::buckets`]). A directory that cannot be made stops the start (exit 2).
//! Without it no bucket is provisioned.
//!
//! `weft secret set <name> [--key <key>] --control <url> --scope <scope_id>` reads a value from
//! standard input (no echo on a terminal), sends `weft.secrets.AddSecretVersion` with the value
//! under `<key>` (`value` without `--key`) and prints the secret's name and version only.
//!
//! `weft runpod pods|start|stop|terminate` lists, starts, stops and removes a pod on Runpod's
//! secure cloud whose vLLM server takes an API key ([`weft_bin::runpod`]); the Runpod key comes
//! from `--key-file` or standard input, never from an argument.

mod cloudspec;
mod cloudspec_apply;
mod node_channel;

use std::io::Write;
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use std::sync::OnceLock;

use weft_bin::member_grants;
use weft_bin::providers::{self, Providers};
use weft_bin::secrets::StoreSecrets;
use weft_bin::site::Site;
use weft_bin::Reply;
use weft_platform::providers::{HttpClient, PlainHttp, Secret, SecretSource};

/// The providers' secret source, set once the store is open: until then, and without
/// `--secret-store`, every name is missing.
#[derive(Default)]
struct LateSecrets(OnceLock<Arc<dyn SecretSource>>);

impl SecretSource for LateSecrets {
    fn resolve(&self, name: &str) -> Option<Secret> {
        self.0.get().and_then(|source| source.resolve(name))
    }

    fn generation(&self) -> u64 {
        self.0.get().map_or(0, |source| source.generation())
    }
}

/// Whether this build trusts the caller header.
const TRUST_CALLERS: bool = cfg!(feature = "test-callers");

/// How long one call to a provider waits to connect, and for each read and write.
const PROVIDER_TIMEOUT: Duration = Duration::from_secs(10);

/// How often the providers file is read again.
const PROVIDER_RELOAD: Duration = Duration::from_secs(1);

struct Options {
    state: PathBuf,
    placement: weft_types::infrastructure::Placement,
    log: PathBuf,
    listen: String,
    port: u16,
    tick: Duration,
    /// How often the providers file is read again: [`PROVIDER_RELOAD`], or the test build's
    /// `--provider-reload-ms`.
    provider_reload: Duration,
    docs: Option<PathBuf>,
    providers: Option<PathBuf>,
    secret_store: Option<PathBuf>,
    objects: Option<PathBuf>,
}

fn options() -> Result<Options, String> {
    let mut state = None;
    let mut placement = None;
    let mut log = None;
    let mut listen = "127.0.0.1".to_owned();
    let mut port = 0;
    let mut tick_ms = 200;
    let mut provider_reload = PROVIDER_RELOAD;
    let mut docs = None;
    let mut providers = None;
    let mut secret_store = None;
    let mut objects = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let mut value = |name: &str| args.next().ok_or_else(|| format!("{name} needs a value"));
        match arg.as_str() {
            "--state" => state = Some(PathBuf::from(value("--state")?)),
            "--placement" => {
                let word = value("--placement")?;
                placement = Some(weft_bin::placement(&word).ok_or_else(|| {
                    let names: Vec<&str> =
                        weft_bin::PLACEMENTS.iter().map(|(name, _)| *name).collect();
                    format!("--placement {word} is none of {}", names.join(", "))
                })?);
            }
            "--log" => log = Some(PathBuf::from(value("--log")?)),
            "--listen" => listen = value("--listen")?,
            "--docs-dir" => docs = Some(PathBuf::from(value("--docs-dir")?)),
            "--providers" => providers = Some(PathBuf::from(value("--providers")?)),
            "--secret-store" => secret_store = Some(PathBuf::from(value("--secret-store")?)),
            "--objects" => objects = Some(PathBuf::from(value("--objects")?)),
            "--port" => {
                let text = value("--port")?;
                port = text
                    .parse()
                    .map_err(|_| format!("--port {text} is not a port"))?;
            }
            "--tick-ms" => {
                let text = value("--tick-ms")?;
                tick_ms = text
                    .parse::<u64>()
                    .ok()
                    .filter(|ms| *ms > 0)
                    .ok_or_else(|| format!("--tick-ms {text} is not a positive number"))?;
            }
            // The test build only (story:test-step-timer-waits): the tests wait on a lowered
            // reload; the usage names no such flag and a build without the feature refuses it.
            "--provider-reload-ms" if TRUST_CALLERS => {
                let text = value("--provider-reload-ms")?;
                provider_reload = text
                    .parse::<u64>()
                    .ok()
                    .filter(|ms| *ms > 0)
                    .map(Duration::from_millis)
                    .ok_or_else(|| {
                        format!("--provider-reload-ms {text} is not a positive number")
                    })?;
            }
            other => return Err(format!("unknown argument {other}")),
        }
    }
    let state = state.ok_or("--state <path> is required")?;
    let placement = placement.ok_or("--placement <Local|Hosts|Aws|Kubernetes> is required")?;
    let log = log.unwrap_or_else(|| {
        let mut path = state.clone().into_os_string();
        path.push(".log");
        PathBuf::from(path)
    });
    Ok(Options {
        state,
        placement,
        log,
        listen,
        port,
        tick: Duration::from_millis(tick_ms),
        provider_reload,
        docs,
        providers,
        secret_store,
        objects,
    })
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("runpod") {
        return match weft_bin::runpod::cli(&args[1..]) {
            Ok(text) => {
                println!("{text}");
                ExitCode::SUCCESS
            }
            Err(error @ weft_bin::runpod::CliError::Usage(_)) => {
                eprintln!("weft runpod: {error}\n{}", weft_bin::runpod::USAGE);
                ExitCode::from(error.code())
            }
            Err(error) => {
                eprintln!("weft runpod: {error}");
                ExitCode::from(error.code())
            }
        };
    }
    if args.first().map(String::as_str) == Some("secret") {
        return match weft_bin::secrets::cli(&args[1..]) {
            Ok(line) => {
                println!("{line}");
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("weft secret: {error}\n{}", weft_bin::secrets::USAGE);
                ExitCode::from(2)
            }
        };
    }
    let options = match options() {
        Ok(options) => options,
        Err(error) => {
            eprintln!(
                "weft: {error}\nusage: weft --state <path> --placement <Local|Hosts|Aws|Kubernetes> [--log <path>] [--port <n>] [--listen <address>] [--tick-ms <n>] [--docs-dir <dir>] [--providers <file>] [--secret-store <dir>] [--objects <dir>]\n       weft secret set <name> [--key <key>] --control <url> --scope <scope_id>\n       weft runpod pods|start|stop|terminate …"
            );
            return ExitCode::from(2);
        }
    };
    let site = match options.docs.as_deref().map(Site::open).transpose() {
        Ok(site) => site,
        Err(error) => {
            eprintln!("weft: {error}");
            return ExitCode::from(2);
        }
    };
    let late = Arc::new(LateSecrets::default());
    let secrets: Arc<dyn SecretSource> = late.clone();
    let http: Arc<dyn HttpClient> = Arc::new(PlainHttp::new(PROVIDER_TIMEOUT));
    let providers = match options.providers.as_deref() {
        Some(file) => match Providers::open(file, secrets, http) {
            Ok(providers) => providers,
            Err(error) => {
                eprintln!("weft: {error}");
                return ExitCode::from(2);
            }
        },
        None => Providers::new(Vec::new(), secrets, http),
    };
    let addresses = match weft_bin::listen_addresses(&options.listen, options.port, TRUST_CALLERS) {
        Ok(addresses) => addresses,
        Err(error) => {
            eprintln!("weft: {error}");
            return ExitCode::from(2);
        }
    };
    let host = match weft_bin::Host::open(&options.state, &options.log, options.placement) {
        Ok(host) => host,
        Err(error) => {
            eprintln!("weft: {error}");
            return ExitCode::FAILURE;
        }
    };
    for note in host.notes() {
        eprintln!("weft: {note}");
    }
    for record in weft_bin::not_run::records() {
        eprintln!("{record}");
    }
    if let Some(dir) = options.secret_store.as_deref() {
        let store = match host.open_secret_store(dir) {
            Ok(store) => store,
            Err(error) => {
                eprintln!("weft: {error}");
                return ExitCode::from(2);
            }
        };
        let source = StoreSecrets::new(host.ports().clone(), store);
        let _ = late.0.set(Arc::new(source));
    }
    if let Some(dir) = options.objects.as_deref() {
        if let Err(error) = host.open_objects(dir) {
            eprintln!("weft: {error}");
            return ExitCode::from(2);
        }
    }
    let listener = match TcpListener::bind(&addresses[..]) {
        Ok(listener) => listener,
        Err(error) => {
            eprintln!(
                "weft: cannot listen on {}:{}: {error}",
                options.listen, options.port
            );
            return ExitCode::FAILURE;
        }
    };
    let address = match listener.local_addr() {
        Ok(address) => address,
        Err(error) => {
            eprintln!("weft: {error}");
            return ExitCode::FAILURE;
        }
    };
    let mode = if TRUST_CALLERS { "test-header" } else { "none" };
    let mut stdout = std::io::stdout();
    if writeln!(stdout, "listening {address} callers={mode}")
        .and_then(|()| stdout.flush())
        .is_err()
    {
        return ExitCode::FAILURE;
    }
    host.members()
        .set(member_grants::member_secrets(&providers.statuses()));
    let host = &host;
    let providers = &providers;
    std::thread::scope(|scope| {
        scope.spawn(move || loop {
            std::thread::sleep(options.tick);
            host.tick();
        });
        let late = &late;
        scope.spawn(move || {
            providers.refresh();
            let mut generation = late.generation();
            loop {
                std::thread::sleep(options.provider_reload);
                let now = late.generation();
                match providers.reload() {
                    Err(error) => eprintln!("weft: {error}"),
                    // A value added to the store: the providers are checked again.
                    Ok(false) if now != generation => providers.refresh(),
                    Ok(false) => {}
                    // Changed bytes: the members the next tick grants.
                    Ok(true) => host
                        .members()
                        .set(member_grants::member_secrets(&providers.statuses())),
                }
                generation = now;
            }
        });
        weft_bin::serve(&listener, |request| -> Reply {
            if let Some(reply) = site.as_ref().and_then(|site| site.answer(request)) {
                reply
            } else if request.path == member_grants::PATH {
                let answer = member_grants::answer(host.ports(), request, TRUST_CALLERS);
                let (caller, _) = weft_bin::authenticate(request, TRUST_CALLERS);
                let actor = caller.as_ref().map(|caller| caller.actor.name());
                host.log().request(None, actor, answer.status);
                answer.into()
            } else if providers::serves(&request.path) {
                let answer = providers.answer(request, TRUST_CALLERS);
                let (caller, _) = weft_bin::authenticate(request, TRUST_CALLERS);
                let actor = caller.as_ref().map(|caller| caller.actor.name());
                host.log().request(None, actor, answer.status);
                answer.into()
            } else if request.path.starts_with(node_channel::PREFIX) {
                node_channel::answer(host, request).into()
            } else if request.path.starts_with(cloudspec::PREFIX) {
                cloudspec::answer(host, request, TRUST_CALLERS).into()
            } else {
                host.handle(request, TRUST_CALLERS).into()
            }
        });
    });
    ExitCode::FAILURE
}
