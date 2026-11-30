//! `weft-agent`: the node agent binary.
//!
//! ```text
//! weft-agent --control http://<host>:<port> --node-id <id> --join-token <token> --substrate <socket> --report <path> [--host-processes <cgroup root>]
//! ```
//!
//! Joins its node, reports what it observed and opens its session on the node channel of the
//! control host ([`weft_agent::agent`]), writing each answer to its `hello` to the report file
//! ([`weft_agent::report`]); then follows its work list and runs the instances assigned to its
//! node ([`weft_agent::follow`]). It reaches its node through the local adapter of the node-layer
//! ports, the `substrate-daemon` at `--substrate`. With `--host-processes` (the daemon's
//! delegated cgroup root) and a daemon that serves host processes, workloads of isolation `None`
//! run as its host processes (`weft_platform::local::workloads::HostWorkloads`, as the daemon's
//! user, read once from its socket); without either, the agent runs exec-only. That adapter is
//! the agent's one adapter of the `workloads` port, the one of `None`: an image or process
//! workload of any other level is refused `not-served` (an image workload's line names the field
//! `isolation`), never run through it or the `exec` port (`story:node-workloads-by-isolation`).
//! Exit 2 on bad arguments, 1 on a failure.
//!
//! A build with debug assertions, the one the tests run, also reads its pass and its redial delay
//! from `WEFT_AGENT_TEST_PASS_MS` and `WEFT_AGENT_TEST_REDIAL_MS` when they are set
//! ([`Options::test_timers`]); a release build never reads them.

use std::process::ExitCode;

use weft_agent::agent::{self, Options};
use weft_platform::local::substrate::Confine;
use weft_platform::local::workloads::{HostWorkloads, HostWorkloadsConfig};
use weft_platform::node::{IsolationLevel, Workloads};

/// The workloads adapter on the daemon's host processes, when `--host-processes` names the
/// daemon's cgroup root and the daemon serves them; else none, said once on standard error.
fn host_workloads(options: &Options) -> Option<HostWorkloads> {
    let root = options.host_processes.as_ref()?;
    let Some(user) = HostWorkloadsConfig::daemon_user(&options.substrate) else {
        eprintln!(
            "weft-agent: the user of the substrate daemon {} is not known; running exec-only",
            options.substrate.display()
        );
        return None;
    };
    let session = format!("weft-agent-{}", options.node_id);
    let config = HostWorkloadsConfig::new(&options.substrate, root, user, session);
    match HostWorkloads::connect(config) {
        Ok(workloads) => Some(workloads),
        Err(error) => {
            eprintln!("weft-agent: host processes are not used ({error}); running exec-only");
            None
        }
    }
}

fn main() -> ExitCode {
    let options = match Options::parse(std::env::args().skip(1)) {
        Ok(options) => options,
        Err(error) => {
            eprintln!("weft-agent: {error}\n{}", agent::USAGE);
            return ExitCode::from(2);
        }
    };
    // The build of the tests (debug assertions) takes its pass and redial delay from its
    // environment when the harness names them (story:test-step-timer-waits); a release build
    // keeps the product's.
    let options = if cfg!(debug_assertions) {
        match options.test_timers(|name| std::env::var(name).ok()) {
            Ok(options) => options,
            Err(error) => {
                eprintln!("weft-agent: {error}");
                return ExitCode::from(2);
            }
        }
    } else {
        options
    };
    let local = match Confine::connect(&options.substrate) {
        Ok(local) => local,
        Err(error) => {
            eprintln!(
                "weft-agent: substrate daemon {}: {error}",
                options.substrate.display()
            );
            return ExitCode::FAILURE;
        }
    };
    // One adapter of the `workloads` port per isolation level the agent serves
    // (story:node-workloads-by-isolation): the host processes for `None`, when served.
    let host = host_workloads(&options);
    let mut adapters: Vec<(IsolationLevel, &(dyn Workloads + Sync))> = Vec::new();
    if let Some(host) = host.as_ref() {
        adapters.push((IsolationLevel::None, host));
    }
    match agent::run_by_isolation(&options, &local, &local, &adapters) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("weft-agent: {error}");
            ExitCode::FAILURE
        }
    }
}
