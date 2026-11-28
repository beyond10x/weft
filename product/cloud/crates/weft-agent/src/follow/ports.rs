//! The ports of a running process workload, observed on the node (`story:slot-node-network`).
//!
//! Each pass that sees a held process `running` calls [`observe`] for it (`follow::supervise`).
//! The first call reads the instance's row of `weft.workloads.Instances`: the ports it plans
//! (`ports`, with the node's deployer written into its paths at create) and its processes. Only
//! the `Main` process observes, and only an instance that plans ports; every other call returns at
//! once. Then, at most once a pass, the node reads which of the planned ports the processes of
//! the instance serve ([`weft_platform::ports::observe`]) in the process trees the `workloads`
//! port names for them ([`Workloads::processes`]; a port that names none, or refuses, gives an
//! empty tree). Once every port is served (observed, or bound wider than planned), or once
//! [`STARTUP_WINDOW`] passed since the first call, the observations are sent with
//! `weft.workloads.RecordPortObservations` as the NodeAgent and written to the report, and the
//! process is not observed again. A send that is not answered is made again in the next pass.
//!
//! What is being observed is kept in this module, per node, assignment and process, for the
//! process's lifetime: the follower has no field for it.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use weft_client::Client;
use weft_platform::node::{Observation, WorkloadKey, WorkloadState, Workloads};
use weft_platform::ports::{self, Bind, PlannedPort, PortReport, PortState};

use crate::agent::NODE_AGENT;
use crate::report::Report;

/// How long after the process is first seen running its ports may take to appear; a port not
/// served by then is reported `PortNotObserved`.
// OPEN: the story names "the instance's startup window"; the workload names no such length.
// Taken: one fixed length, the 30 s a slow daemon takes to bind its ports.
pub const STARTUP_WINDOW: Duration = Duration::from_secs(30);

/// The instances view, whose rows name the planned ports.
const INSTANCES: &str = "weft.workloads.Instances";

/// The command that records the observations.
const RECORD: &str = "weft.workloads.RecordPortObservations";

/// One process whose ports are observed.
enum Watch {
    /// Observed until `until`: the planned ports and the names of the instance's processes.
    Open {
        planned: Vec<PlannedPort>,
        processes: Vec<String>,
        until: Instant,
    },
    /// Reported, or nothing to observe.
    Done,
}

/// The processes observed, by node, assignment and process.
static WATCHES: Mutex<Option<HashMap<(String, WorkloadKey), Watch>>> = Mutex::new(None);

fn watches() -> MutexGuard<'static, Option<HashMap<(String, WorkloadKey), Watch>>> {
    WATCHES.lock().unwrap_or_else(PoisonError::into_inner)
}

/// One pass of the observation of the ports of `instance_id`, whose process `key` runs on
/// `node_id` through `workloads` and was just observed as `observation`; nothing unless it reads
/// `running`. See the module. Failures are logged; the process runs either way.
pub(crate) fn observe(
    client: &Client,
    node_id: &str,
    workloads: Option<&(dyn Workloads + Sync)>,
    report: &Mutex<Report>,
    key: &WorkloadKey,
    instance_id: &str,
    observation: &Observation,
) {
    if observation.state != WorkloadState::Running {
        return;
    }
    let id = (node_id.to_owned(), key.clone());
    let known = watches().get_or_insert_with(HashMap::new).contains_key(&id);
    if !known {
        let watch = match planned(client, instance_id, &key.process) {
            Ok(watch) => watch,
            Err(error) => {
                eprintln!("weft-agent: the ports of {instance_id}: {error}");
                return;
            }
        };
        watches()
            .get_or_insert_with(HashMap::new)
            .insert(id.clone(), watch);
    }
    let (planned, processes, until) = match watches().as_ref().and_then(|all| all.get(&id)) {
        Some(Watch::Open {
            planned,
            processes,
            until,
        }) => (planned.clone(), processes.clone(), *until),
        Some(Watch::Done) | None => return,
    };
    let mut pids = Vec::new();
    for process in &processes {
        let roots = workloads.map_or_else(
            || Ok(Vec::new()),
            |port| port.processes(&WorkloadKey::new(&key.assignment, process)),
        );
        match roots {
            Ok(roots) => {
                for root in roots {
                    pids.extend(ports::process_tree(root));
                }
            }
            Err(error) => eprintln!("weft-agent: the processes of {key}: {error}"),
        }
    }
    let reports = ports::observe(&pids, &planned);
    let served = reports
        .iter()
        .all(|report| report.state != PortState::PortNotObserved);
    if !served && Instant::now() < until {
        return;
    }
    let observations: Vec<Value> = reports.iter().map(port_observation).collect();
    let answered = client
        .command(
            RECORD,
            NODE_AGENT,
            json!({}),
            json!({"instance_id": instance_id, "node_id": node_id, "observations": observations}),
        )
        .map_err(|error| format!("the control host did not answer: {error}"))
        .and_then(|answer| {
            if answer.status < 500 || answer.body["committed"] == true {
                if answer.status >= 300 {
                    eprintln!(
                        "weft-agent: {RECORD} {instance_id} answered {}: {}",
                        answer.status, answer.body
                    );
                }
                Ok(())
            } else {
                Err(format!("answered {}: {}", answer.status, answer.body))
            }
        });
    if let Err(error) = answered {
        eprintln!("weft-agent: {RECORD} {instance_id}: {error}");
        return;
    }
    if let Some(all) = watches().as_mut() {
        all.insert(id, Watch::Done);
    }
    let written = report
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .ports_observed(instance_id, &observations);
    if let Err(error) = written {
        eprintln!("weft-agent: {instance_id}: report: {error}");
    }
}

/// What to observe of `instance_id` for its process `process`: its planned ports and the names
/// of its processes, when it plans ports and `process` is its `Main` process; else nothing.
fn planned(client: &Client, instance_id: &str, process: &str) -> Result<Watch, String> {
    let answer = client
        .view(INSTANCES, &[])
        .map_err(|error| format!("{INSTANCES}: {error}"))?;
    if answer.status != 200 {
        return Err(format!(
            "{INSTANCES} answered {}: {}",
            answer.status, answer.body
        ));
    }
    let row = answer.body["rows"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|row| row["instance_id"] == instance_id)
        .ok_or_else(|| format!("{INSTANCES} has no row {instance_id}"))?;
    let processes = row["processes"].as_array().map_or(&[][..], Vec::as_slice);
    let main = processes
        .iter()
        .any(|row| row["role"] == "Main" && row["name"] == process);
    let planned: Vec<PlannedPort> = row["ports"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(planned_port)
        .collect();
    if !main || planned.is_empty() {
        return Ok(Watch::Done);
    }
    Ok(Watch::Open {
        planned,
        processes: processes
            .iter()
            .filter_map(|row| row["name"].as_str().map(str::to_owned))
            .collect(),
        until: Instant::now() + STARTUP_WINDOW,
    })
}

/// A `weft.workloads.ServedPort` as the node observes it: a unix or FIFO port at its path, else a
/// TCP port (`port`, or `tcp`) on its bind (`All` when none is named); `None` for a row that names
/// no port.
fn planned_port(row: &Value) -> Option<PlannedPort> {
    let name = row["name"].as_str().unwrap_or_default();
    if let Some(path) = row["unix"].as_str() {
        return Some(PlannedPort::unix(name, path));
    }
    if let Some(path) = row["fifo"].as_str() {
        return Some(PlannedPort::fifo(name, path));
    }
    let port = row["port"].as_u64().or_else(|| row["tcp"].as_u64())?;
    let bind = if row["bind"] == "Loopback" {
        Bind::Loopback
    } else {
        Bind::All
    };
    Some(PlannedPort::tcp(name, u16::try_from(port).ok()?, bind))
}

/// A report as `weft.workloads.PortObservation`: the name, the outcome and the address.
fn port_observation(report: &PortReport) -> Value {
    let (outcome, address) = match &report.state {
        PortState::Observed { address } => ("Observed", Some(address)),
        PortState::BindWider { address } => ("BindWider", Some(address)),
        PortState::PortNotObserved => ("PortNotObserved", None),
    };
    json!({"name": report.name, "outcome": outcome, "address": address})
}
