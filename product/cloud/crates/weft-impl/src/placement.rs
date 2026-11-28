//! Where the workloads of a placed cloudspec scope run (`story:slot-node-pool-placement`).
//!
//! The apply route resolves the `placement` of a part's scope (`weft.scope.Placement`: a pool by
//! name or a host by name) and writes it into the `node_selector` of the workload's
//! `DaemonSettings` under the keys below, as the identity of the pool or node. A part with
//! `per: <scope>` also names that scope's placement under the `per-` keys. A selector with none of
//! these keys selects nothing here: the workload gets no instance from the level step.
//!
//! - The scope nodes of a workload ([`Placed::scope`]): the `Ready` nodes of its `per` scope, or
//!   of its own scope when it has no `per`. The level step of `weft-controllers` gives each scope
//!   node one instance (`weft.workloads.Instance.scope_node_id`), and never a second.
//! - The nodes an instance may run on ([`Placed::runs_on`]): its scope node, for a workload with
//!   no `per`; the nodes of its own scope otherwise. The Scheduler's step offers no other node,
//!   so an instance of a node is never placed on another (decision D-S2 A).
//! - A node's name ([`node_name`]) is its identity: `weft.infrastructure.Node` has no name field.
//!   A `host` names a node by it, and each `${instance}` of an instance's processes
//!   ([`INSTANCE_WORD`], [`with_instance`]) is replaced by its scope node's name.
//! - The deployer of the node an instance runs on (`story:slot-node-host-paths`,
//!   [`Placed::run_node`], [`deployer_of`]): the user its open session reports
//!   (`weft.nodes.NodeSession.deployer`). A workload that runs as [`DEPLOYER`] or names
//!   [`HOME_WORD`] or [`RUNTIME_DIR_WORD`] ([`names_deployer`]) gets its instance there with that
//!   user and its two directories written in ([`with_deployer`]). The paths of its environment
//!   files count too (`story:slot-node-single-rules`, [`files_name_deployer`],
//!   [`files_with_deployer`]).
//! - The parity of a workload's scope (`story:slot-node-single-rules`, [`Parity`]): the named
//!   facts and the other scopes' placements, under [`PARITY`] keys of the selector. A node matches
//!   when it reports each fact with the value the other scopes' nodes report
//!   ([`parity_mismatch`], [`facts_of`]: the facts of its open session); the Scheduler's step
//!   offers no other node and keeps each refusal ([`refuse_parity`], [`parity_refusals`]).

use std::collections::BTreeMap;

use weft_types::behaviour::NodeSessionStorage;
use weft_types::nodes::{Deployer, NodeSessionSnapshot, NodeSessionState};
use weft_types::shared::{InstanceId, NodeId, NodePoolId};
use weft_types::workloads::{
    EnvironmentFile, HostPathMount, Process, RunAs, ServedPort, ShapeSettings,
};

use crate::Ports;

/// The selector key of a scope placed on a pool: the pool's identity.
pub const POOL: &str = "weft.placement/pool";
/// The selector key of a scope placed on a host: the node's identity.
pub const HOST: &str = "weft.placement/host";
/// [`POOL`] of the scope a part is `per`.
pub const PER_POOL: &str = "weft.placement/per-pool";
/// [`HOST`] of the scope a part is `per`.
pub const PER_HOST: &str = "weft.placement/per-host";

/// The word of a process's command or environment that names its scope instance.
pub const INSTANCE_WORD: &str = "${instance}";

/// The word of a command, an environment value, a host path or a mount that names the deployer's
/// home on the node the instance runs on.
pub const HOME_WORD: &str = "${home}";

/// As [`HOME_WORD`], for the deployer's runtime directory.
pub const RUNTIME_DIR_WORD: &str = "${runtime_dir}";

/// The `run_as` user that names the deployer of the node the instance runs on.
pub const DEPLOYER: &str = "deployer";

/// The nodes of one scope's placement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Nodes {
    /// Every node of the pool.
    Pool(NodePoolId),
    /// The one node.
    Host(NodeId),
}

impl Nodes {
    /// Whether the node `node_id`, of the pool `node_pool_id`, is one of these nodes.
    pub fn holds(&self, node_id: &NodeId, node_pool_id: Option<&NodePoolId>) -> bool {
        match self {
            Nodes::Pool(pool) => node_pool_id == Some(pool),
            Nodes::Host(id) => node_id == id,
        }
    }

    /// The selector entry of these nodes, under the `per-` key where `per`.
    pub fn entry(&self, per: bool) -> (&'static str, String) {
        match (self, per) {
            (Nodes::Pool(pool), false) => (POOL, pool.0 .0.clone()),
            (Nodes::Pool(pool), true) => (PER_POOL, pool.0 .0.clone()),
            (Nodes::Host(node), false) => (HOST, node.0 .0.clone()),
            (Nodes::Host(node), true) => (PER_HOST, node.0 .0.clone()),
        }
    }
}

/// The placement a workload's selector records.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Placed {
    /// The placement of its own scope, if any.
    pub own: Option<Nodes>,
    /// The placement of the scope it is `per`, if any.
    pub per: Option<Nodes>,
}

impl Placed {
    /// The placement `settings` record: `None` for a shape other than `Daemon` and for a selector
    /// with none of the keys.
    pub fn of(settings: &ShapeSettings) -> Option<Self> {
        let ShapeSettings::Daemon(daemon) = settings else {
            return None;
        };
        let selector = &daemon.node_selector;
        let nodes = |pool: &str, host: &str| {
            selector
                .get(pool)
                .map(|id| Nodes::Pool(NodePoolId(weft_types::primitives::Uuid(id.clone()))))
                .or_else(|| {
                    selector
                        .get(host)
                        .map(|id| Nodes::Host(NodeId(weft_types::primitives::Uuid(id.clone()))))
                })
        };
        let placed = Self {
            own: nodes(POOL, HOST),
            per: nodes(PER_POOL, PER_HOST),
        };
        (placed.own.is_some() || placed.per.is_some()).then_some(placed)
    }

    /// The nodes whose each gets one instance: those of the `per` scope, else of the own scope.
    pub fn scope(&self) -> Option<&Nodes> {
        self.per.as_ref().or(self.own.as_ref())
    }

    /// Whether an instance of the scope node `scope_node` may run on the node `node_id` of the
    /// pool `node_pool_id`: on its scope node with no `per`; with `per`, on a node of the own
    /// scope (any node when the own scope has no placement). An instance with no scope node may
    /// run on a node of the own scope.
    pub fn runs_on(
        &self,
        scope_node: Option<&NodeId>,
        node_id: &NodeId,
        node_pool_id: Option<&NodePoolId>,
    ) -> bool {
        match (scope_node, &self.per) {
            (Some(scope_node), None) => node_id == scope_node,
            _ => self
                .own
                .as_ref()
                .is_none_or(|own| own.holds(node_id, node_pool_id)),
        }
    }

    /// The one node an instance of the scope node `scope_node` runs on, known before placement:
    /// its scope node with no `per`; with `per`, the node of an own scope placed on a host. `None`
    /// for an own scope on a pool, or with none (any of several nodes).
    pub fn run_node(&self, scope_node: &NodeId) -> Option<NodeId> {
        match (&self.per, &self.own) {
            (None, _) => Some(scope_node.clone()),
            (Some(_), Some(Nodes::Host(node))) => Some(node.clone()),
            (Some(_), _) => None,
        }
    }

    /// The pool every node an instance runs on belongs to: the own scope's pool, if any.
    pub fn pool(&self) -> Option<&NodePoolId> {
        match &self.own {
            Some(Nodes::Pool(pool)) => Some(pool),
            _ => None,
        }
    }
}

/// The selector of a workload whose own scope is placed on `own` and which is `per` the scope
/// placed on `per`.
pub fn selector(own: Option<&Nodes>, per: Option<&Nodes>) -> BTreeMap<String, String> {
    own.map(|nodes| nodes.entry(false))
        .into_iter()
        .chain(per.map(|nodes| nodes.entry(true)))
        .map(|(key, id)| (key.to_owned(), id))
        .collect()
}

/// The name of `node`: its identity (`weft.infrastructure.Node` has no name).
pub fn node_name(node: &NodeId) -> String {
    node.0 .0.clone()
}

/// `processes` with each [`INSTANCE_WORD`] of their commands and environment values replaced by
/// `name`.
pub fn with_instance(processes: Vec<Process>, name: &str) -> Vec<Process> {
    processes
        .into_iter()
        .map(|mut process| {
            for word in &mut process.command {
                *word = word.replace(INSTANCE_WORD, name);
            }
            for value in process.environment.values_mut() {
                *value = value.replace(INSTANCE_WORD, name);
            }
            process
        })
        .collect()
}

/// Whether a workload that runs as `run_as` with `processes` and `volumes` needs the deployer of
/// its node: it runs as [`DEPLOYER`], or a command word, an environment value, a host path or a
/// mount names [`HOME_WORD`] or [`RUNTIME_DIR_WORD`].
pub fn names_deployer(
    run_as: Option<&RunAs>,
    processes: &[Process],
    volumes: Option<&[HostPathMount]>,
) -> bool {
    let names = |text: &str| text.contains(HOME_WORD) || text.contains(RUNTIME_DIR_WORD);
    run_as.is_some_and(|run_as| run_as.user == DEPLOYER)
        || processes.iter().any(|process| {
            process.command.iter().any(|word| names(word))
                || process.environment.values().any(|value| names(value))
        })
        || volumes
            .into_iter()
            .flatten()
            .any(|volume| names(&volume.host_path) || names(&volume.mount))
}

/// Whether a unix or FIFO path of `ports` names [`HOME_WORD`] or [`RUNTIME_DIR_WORD`]
/// (`story:slot-node-network`): the instance then needs its node's deployer, as for
/// [`names_deployer`].
pub fn ports_name_deployer(ports: Option<&[ServedPort]>) -> bool {
    ports.into_iter().flatten().any(|port| {
        [&port.unix, &port.fifo]
            .into_iter()
            .flatten()
            .any(|path| path.contains(HOME_WORD) || path.contains(RUNTIME_DIR_WORD))
    })
}

/// `ports` with each [`HOME_WORD`] and [`RUNTIME_DIR_WORD`] of a unix or FIFO path replaced by
/// `deployer`'s home and runtime directory (`story:slot-node-network`).
pub fn ports_with_deployer(
    ports: Option<Vec<ServedPort>>,
    deployer: &Deployer,
) -> Option<Vec<ServedPort>> {
    let write = |text: String| {
        text.replace(HOME_WORD, &deployer.home)
            .replace(RUNTIME_DIR_WORD, &deployer.runtime_dir)
    };
    ports.map(|ports| {
        ports
            .into_iter()
            .map(|port| ServedPort {
                unix: port.unix.map(write),
                fifo: port.fifo.map(write),
                ..port
            })
            .collect()
    })
}

/// Whether a path of `files` names [`HOME_WORD`] or [`RUNTIME_DIR_WORD`]
/// (`story:slot-node-single-rules`): the instance then needs its node's deployer, as for
/// [`names_deployer`].
pub fn files_name_deployer(files: Option<&[EnvironmentFile]>) -> bool {
    files
        .into_iter()
        .flatten()
        .any(|file| file.path.contains(HOME_WORD) || file.path.contains(RUNTIME_DIR_WORD))
}

/// `files` with each [`HOME_WORD`] and [`RUNTIME_DIR_WORD`] of a path replaced by `deployer`'s
/// home and runtime directory (`story:slot-node-single-rules`).
pub fn files_with_deployer(
    files: Option<Vec<EnvironmentFile>>,
    deployer: &Deployer,
) -> Option<Vec<EnvironmentFile>> {
    files.map(|files| {
        files
            .into_iter()
            .map(|file| EnvironmentFile {
                path: file
                    .path
                    .replace(HOME_WORD, &deployer.home)
                    .replace(RUNTIME_DIR_WORD, &deployer.runtime_dir),
                ..file
            })
            .collect()
    })
}

/// The open session of `node` (the latest opened, where several read `Open`).
fn open_session(ports: &Ports, node: &NodeId) -> Option<NodeSessionSnapshot> {
    NodeSessionStorage::list(ports)
        .into_iter()
        .filter(|session| &session.data.node_id == node && session.state == NodeSessionState::Open)
        .max_by(|a, b| a.data.opened_at.0.cmp(&b.data.opened_at.0))
}

/// The deployer of `node`: the one its open session reports (the latest opened, where several
/// read `Open`); `None` without an open session or with one that reports none.
pub fn deployer_of(ports: &Ports, node: &NodeId) -> Option<Deployer> {
    open_session(ports, node).and_then(|session| session.data.deployer)
}

/// The named facts of `node` (`story:slot-node-single-rules`): those its open session reports
/// (the latest opened); `None` without an open session or with one that reports none.
pub fn facts_of(ports: &Ports, node: &NodeId) -> Option<BTreeMap<String, String>> {
    open_session(ports, node).and_then(|session| session.data.facts)
}

/// The selector key prefix of a parity a workload's scope is named in
/// (`story:slot-node-single-rules`): `weft.parity/<n>`, one per parity, from 0, whose value is
/// the JSON text `{"facts": [<name>, ...], "peers": [{"pool": <id>} | {"host": <id>}, ...]}`, the
/// facts the parity names and the placements of its other scopes. The apply route writes it
/// beside the placement keys ([`Parity::entry`]).
pub const PARITY: &str = "weft.parity/";

/// One parity a workload is held to: the named facts, and the nodes of each other scope of the
/// parity (a scope without a placement has none, and holds nothing).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Parity {
    pub facts: Vec<String>,
    pub peers: Vec<Nodes>,
}

/// Why a node does not match a workload's parity: the first named fact, in the parity's order,
/// whose value on the node (`value`, absent when the node reports none) differs from the value a
/// node of another scope reports (`expected`, of the node `peer`; absent with no such node, when
/// the node reports none).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mismatch {
    pub fact: String,
    pub value: Option<String>,
    pub expected: Option<String>,
    pub peer: Option<NodeId>,
}

impl Parity {
    /// The selector entry of the parity at `index` with `facts` and the other scopes' placements
    /// `peers`.
    pub fn entry(index: usize, facts: &[String], peers: &[Nodes]) -> (String, String) {
        let peers: Vec<serde_json::Value> = peers
            .iter()
            .map(|nodes| match nodes {
                Nodes::Pool(pool) => serde_json::json!({"pool": pool.0 .0}),
                Nodes::Host(node) => serde_json::json!({"host": node.0 .0}),
            })
            .collect();
        (
            format!("{PARITY}{index}"),
            serde_json::json!({"facts": facts, "peers": peers}).to_string(),
        )
    }

    /// The parities `settings` record, in the order of their keys; none for a shape other than
    /// `Daemon`. An entry that does not read is left out.
    pub fn of(settings: &ShapeSettings) -> Vec<Self> {
        let ShapeSettings::Daemon(daemon) = settings else {
            return Vec::new();
        };
        daemon
            .node_selector
            .iter()
            .filter(|(key, _)| key.starts_with(PARITY))
            .filter_map(|(_, text)| {
                let value: serde_json::Value = serde_json::from_str(text).ok()?;
                let facts = value["facts"]
                    .as_array()?
                    .iter()
                    .filter_map(|fact| fact.as_str().map(str::to_owned))
                    .collect();
                let id = |text: &str| weft_types::primitives::Uuid(text.to_owned());
                let peers = value["peers"]
                    .as_array()?
                    .iter()
                    .filter_map(
                        |peer| match (peer["pool"].as_str(), peer["host"].as_str()) {
                            (Some(pool), _) => Some(Nodes::Pool(NodePoolId(id(pool)))),
                            (None, Some(host)) => Some(Nodes::Host(NodeId(id(host)))),
                            _ => None,
                        },
                    )
                    .collect();
                Some(Self { facts, peers })
            })
            .collect()
    }
}

/// Whether the node `candidate` matches every one of `parities`: `None` when it does, else the
/// first [`Mismatch`]. For each named fact, the candidate must report it (a node that reports none
/// does not match) and its value must equal the value each node of each other scope reports
/// (`peers_of` names the nodes of a placement, `facts` the facts a node reports); a node of
/// another scope that reports none of the fact sets no value to equal.
pub fn parity_mismatch(
    parities: &[Parity],
    candidate: &NodeId,
    peers_of: impl Fn(&Nodes) -> Vec<NodeId>,
    facts: impl Fn(&NodeId) -> Option<BTreeMap<String, String>>,
) -> Option<Mismatch> {
    let own = facts(candidate).unwrap_or_default();
    for parity in parities {
        let peers: Vec<(NodeId, BTreeMap<String, String>)> = parity
            .peers
            .iter()
            .flat_map(&peers_of)
            .filter(|node| node != candidate)
            .map(|node| {
                let reported = facts(&node).unwrap_or_default();
                (node, reported)
            })
            .collect();
        for fact in &parity.facts {
            let value = own.get(fact);
            let differing = peers.iter().find_map(|(node, reported)| {
                let expected = reported.get(fact)?;
                (Some(expected) != value).then(|| (node.clone(), expected.clone()))
            });
            let first_peer = || {
                peers
                    .iter()
                    .find_map(|(node, reported)| Some((node.clone(), reported.get(fact)?.clone())))
            };
            let found = match (value, differing) {
                (None, _) => Some(first_peer()),
                (Some(_), Some(differing)) => Some(Some(differing)),
                (Some(_), None) => None,
            };
            if let Some(peer) = found {
                return Some(Mismatch {
                    fact: fact.clone(),
                    value: value.cloned(),
                    expected: peer.as_ref().map(|(_, expected)| expected.clone()),
                    peer: peer.map(|(node, _)| node),
                });
            }
        }
    }
    None
}

/// The table of the parity refusals (`story:slot-node-single-rules`), by instance identity: the
/// last [`Mismatch`] the Scheduler's step found for the instance on each node it could run on,
/// kept beside the rows as [`crate::links`] keeps the links. No generated record names a
/// placement that was not made.
pub const PARITY_REFUSALS: &str = "weft.impl.ParityRefusal";

/// A row of [`PARITY_REFUSALS`]: the refusal as JSON.
struct Refusal(serde_json::Value);

impl crate::storage::codec::Codec for Refusal {
    fn encode(&self) -> serde_json::Value {
        self.0.clone()
    }

    fn decode(value: &serde_json::Value) -> Result<Self, String> {
        Ok(Self(value.clone()))
    }
}

/// Keeps the refusal of placing `instance` on `node` because of `mismatch`, replacing an earlier
/// one of the instance, in the open transaction if any: `{"refusal": "ParityMismatch",
/// "instance_id", "node_id", "fact", "value", "expected", "peer_node_id"}`.
pub fn refuse_parity(ports: &Ports, instance: &InstanceId, node: &NodeId, mismatch: &Mismatch) {
    let row = serde_json::json!({
        "refusal": "ParityMismatch",
        "instance_id": instance.0 .0,
        "node_id": node.0 .0,
        "fact": mismatch.fact,
        "value": mismatch.value,
        "expected": mismatch.expected,
        "peer_node_id": mismatch.peer.as_ref().map(|peer| peer.0 .0.clone()),
    });
    ports
        .store()
        .put(PARITY_REFUSALS, &instance.0 .0.clone(), &Refusal(row));
}

/// Every parity refusal kept, in the order of their instances' identities.
pub fn parity_refusals(ports: &Ports) -> Vec<serde_json::Value> {
    ports
        .store()
        .list::<Refusal>(PARITY_REFUSALS)
        .into_iter()
        .map(|row| row.0)
        .collect()
}

/// What an instance holds with `deployer` written in: `processes` with each [`HOME_WORD`] and
/// [`RUNTIME_DIR_WORD`] of their commands and environment values replaced by the deployer's home
/// and runtime directory, `run_as` [`DEPLOYER`] as the deployer's user, and the same words of each
/// host path and mount of `volumes` replaced.
pub fn with_deployer(
    processes: Vec<Process>,
    run_as: Option<RunAs>,
    volumes: Option<Vec<HostPathMount>>,
    deployer: &Deployer,
) -> (Vec<Process>, Option<RunAs>, Option<Vec<HostPathMount>>) {
    let write = |text: &str| {
        text.replace(HOME_WORD, &deployer.home)
            .replace(RUNTIME_DIR_WORD, &deployer.runtime_dir)
    };
    let processes = processes
        .into_iter()
        .map(|mut process| {
            for word in &mut process.command {
                *word = write(word);
            }
            for value in process.environment.values_mut() {
                *value = write(value);
            }
            process
        })
        .collect();
    let run_as = run_as.map(|run_as| match run_as.user.as_str() {
        DEPLOYER => RunAs {
            user: deployer.user.clone(),
        },
        _ => run_as,
    });
    let volumes = volumes.map(|volumes| {
        volumes
            .into_iter()
            .map(|volume| HostPathMount {
                host_path: write(&volume.host_path),
                mount: write(&volume.mount),
                mode: volume.mode,
            })
            .collect()
    });
    (processes, run_as, volumes)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use weft_types::nodes::Deployer;
    use weft_types::primitives::Uuid;
    use weft_types::shared::{NodeId, NodePoolId, ProcessName};
    use weft_types::workloads::{HostPathMount, MountMode, Process, ProcessRole, RunAs};

    use super::{names_deployer, with_deployer, Nodes, Placed};

    fn process(command: &[&str], environment: &[(&str, &str)]) -> Process {
        Process {
            name: ProcessName("main".to_owned()),
            role: ProcessRole::Main,
            artifact_digest: None,
            command: command.iter().map(|word| (*word).to_owned()).collect(),
            environment: environment
                .iter()
                .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
                .collect::<BTreeMap<_, _>>(),
            checks: Vec::new(),
        }
    }

    fn volume(host_path: &str, mount: &str) -> HostPathMount {
        HostPathMount {
            host_path: host_path.to_owned(),
            mount: mount.to_owned(),
            mode: MountMode::Rw,
        }
    }

    fn deployer() -> Deployer {
        Deployer {
            user: "u".to_owned(),
            home: "/var/lib/deploy".to_owned(),
            runtime_dir: "/run/user/1000".to_owned(),
        }
    }

    #[test]
    fn the_deployer_is_written_into_commands_environment_user_and_host_paths() {
        let (processes, run_as, volumes) = with_deployer(
            vec![process(
                &["${home}/.local/bin/slot", "serve"],
                &[("SOCK", "${runtime_dir}/slot.sock"), ("LOG", "info")],
            )],
            Some(RunAs {
                user: "deployer".to_owned(),
            }),
            Some(vec![
                volume("${home}/", "same"),
                volume("${home}/.local/state/slot", "same"),
            ]),
            &deployer(),
        );
        assert_eq!(
            processes[0].command,
            ["/var/lib/deploy/.local/bin/slot", "serve"]
        );
        assert_eq!(
            processes[0].environment.get("SOCK").map(String::as_str),
            Some("/run/user/1000/slot.sock")
        );
        assert_eq!(
            processes[0].environment.get("LOG").map(String::as_str),
            Some("info")
        );
        assert_eq!(run_as.map(|run_as| run_as.user), Some("u".to_owned()));
        assert_eq!(
            volumes,
            Some(vec![
                volume("/var/lib/deploy/", "same"),
                volume("/var/lib/deploy/.local/state/slot", "same"),
            ])
        );
    }

    #[test]
    fn a_named_user_stays_and_a_workload_without_the_words_needs_no_deployer() {
        let build = RunAs {
            user: "build".to_owned(),
        };
        let plain = [process(&["/usr/local/bin/slot", "serve"], &[])];
        let fixed = [volume("/srv/slot", "same")];
        assert!(!names_deployer(Some(&build), &plain, Some(&fixed)));
        assert!(names_deployer(
            Some(&RunAs {
                user: "deployer".to_owned()
            }),
            &plain,
            None
        ));
        assert!(names_deployer(
            Some(&build),
            &[process(&["${home}/bin/x"], &[])],
            None
        ));
        assert!(names_deployer(
            Some(&build),
            &plain,
            Some(&[volume("${runtime_dir}/x", "same")])
        ));
        let (_, run_as, _) = with_deployer(Vec::new(), Some(build.clone()), None, &deployer());
        assert_eq!(run_as, Some(build));
    }

    #[test]
    fn the_run_node_is_the_scope_node_or_the_host_of_a_per_workload() {
        let node = |id: &str| NodeId(Uuid(id.to_owned()));
        let pool = Nodes::Pool(NodePoolId(Uuid("p".to_owned())));
        let scope = node("scope");
        let own = Placed {
            own: Some(pool.clone()),
            per: None,
        };
        assert_eq!(own.run_node(&scope), Some(scope.clone()));
        let per_host = Placed {
            own: Some(Nodes::Host(node("workstation"))),
            per: Some(pool.clone()),
        };
        assert_eq!(per_host.run_node(&scope), Some(node("workstation")));
        let per_pool = Placed {
            own: Some(pool.clone()),
            per: Some(pool),
        };
        assert_eq!(per_pool.run_node(&scope), None);
    }
}
