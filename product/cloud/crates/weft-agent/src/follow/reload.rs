//! A new version of a running process workload whose `upgrade` is `Reload`
//! (`story:slot-node-single-rules`, outcome 4): the node signals the running process instead of
//! starting the new instance's.
//!
//! When the agent takes an instance whose workload (its row of `weft.workloads.NodeInstanceRuns`)
//! names `upgrade: {kind: Reload, signal}` and an identity, and it holds a process of another
//! instance of the same identity and process name that runs, it sends that process the signal
//! through the `workloads` port ([`Workloads::signal`]) and starts nothing: the process is handed
//! to the new instance ([`Supervised::hand_to`]), recorded for it with `weft.node.StartProcess`,
//! reported (`{"instance_id", "process", "reloaded": <signal>, "from": <instance>}`), and the new
//! instance is recorded `Running` as a start that ran would be. The process keeps its pid and its
//! restarts. A refused signal is one report line with its code, and the new instance does not
//! reach `Running`; nothing else is started. With no such process the instance starts as any
//! other does.

use std::sync::Arc;

use serde_json::Value;
use weft_platform::node::{IsolationLevel, WorkloadKey, Workloads};

use super::{lock, workload_refusal_code, Follower, Start};

impl Follower<'_> {
    /// Reloads the process `key` names for the instance of `start`, whose workload runs as `run`,
    /// when a held process of the same identity and process name runs at the same isolation
    /// `isolation` (so `workloads`, the adapter of that level, holds it;
    /// `story:node-workloads-by-isolation`): whether it did (or tried and the signal was refused,
    /// which is reported), so nothing is to be started.
    pub(super) fn reloaded(
        &self,
        workloads: &(dyn Workloads + Sync),
        isolation: Option<IsolationLevel>,
        start: &Arc<Start>,
        run: &Value,
        key: &WorkloadKey,
    ) -> bool {
        let upgrade = &run["upgrade"];
        let (Some("Reload"), Some(signal), Some(identity)) = (
            upgrade["kind"].as_str(),
            upgrade["signal"].as_str(),
            run["identity"].as_str(),
        ) else {
            return false;
        };
        let held = {
            let mut supervised = lock(&self.supervised);
            let found = supervised.iter().position(|held| {
                held.identity.as_deref() == Some(identity)
                    && held.process == key.process
                    && held.isolation == isolation
                    && held.instance_id != start.instance_id
                    && held.runs()
            });
            match found {
                Some(index) => supervised.remove(index),
                None => return false,
            }
        };
        let mut held = held;
        let instance_id = &start.instance_id;
        match workloads.signal(&held.key, signal) {
            Ok(_) => {
                let from = held.instance_id.clone();
                held.hand_to(start, &key.assignment);
                self.local_process(&mut held);
                if let Err(error) = self.write(|report| {
                    report.process_reloaded(instance_id, &key.process, signal, &from)
                }) {
                    eprintln!("weft-agent: {instance_id}: {error}");
                }
                lock(&self.supervised).push(held);
                self.ran(start);
            }
            Err(error) => {
                lock(&self.supervised).push(held);
                let code = workload_refusal_code(&error);
                eprintln!("weft-agent: the reload of {key} for {instance_id} was refused: {error}");
                if let Err(error) = self.write(|report| report.refused(instance_id, &code)) {
                    eprintln!("weft-agent: {instance_id}: {error}");
                }
                self.ended(start, false);
            }
        }
        true
    }
}
