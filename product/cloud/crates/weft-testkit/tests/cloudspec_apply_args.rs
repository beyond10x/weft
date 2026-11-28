//! The apply route applies a part as the submission states it and its coverage maps it
//! (`story:cloudspec-apply-args`): a part's `args` follow its `command` in the workload's command,
//! and what the coverage marks `refused` inside a mapped part (an entry `parts.<key>.<path>`,
//! such as a host-path volume or a port), among the links (`links[<n>]`) or on the border
//! (`border.<part>`) is applied nowhere. No network, no cloudspec binary: the goldens are the
//! committed copies of `tests/fixtures/cloudspec/`.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use weft_impl::Ports;
use weft_testkit::cloudspec::{self, ProcessWorld};
use weft_testkit::steps::OPERATOR;
use weft_testkit::ControlHost;
use weft_types::behaviour::{ClaimStorage, ComponentStorage, WorkloadStorage};
use weft_types::workloads::WorkloadData;

use crate::host_paths::World;

/// The workloads of the state file of a stopped control host, by component name.
fn workloads(ports: &Ports) -> BTreeMap<String, WorkloadData> {
    WorkloadStorage::list(ports)
        .into_iter()
        .map(|row| (row.data.component.0.clone(), row.data))
        .collect()
}

/// The volumes of `workload`, `(host_path, mount, mode)` each: none for none.
fn volumes(workload: &WorkloadData) -> Vec<(String, String, String)> {
    workload
        .volumes
        .iter()
        .flatten()
        .map(|volume| {
            (
                volume.host_path.clone(),
                volume.mount.clone(),
                format!("{:?}", volume.mode),
            )
        })
        .collect()
}

/// The names of the ports `workload` serves: none for none.
fn port_names(workload: &WorkloadData) -> Vec<String> {
    workload
        .ports
        .iter()
        .flatten()
        .map(|port| port.name.clone().unwrap_or_default())
        .collect()
}

/// `bytes`, a submission, with one coverage entry `refused` for each of `objects` (the coverage
/// is not under a digest).
fn refusing(bytes: &[u8], objects: &[&str]) -> Vec<u8> {
    let mut doc: Value = serde_json::from_slice(bytes).expect("the submission is JSON");
    let entries = doc["coverage"]["steps"][0]["entries"]
        .as_array_mut()
        .expect("coverage entries");
    for object in objects {
        entries.push(json!({
            "note": "a test refusal",
            "object": object,
            "rule": "weft_test_unsupported",
            "status": "refused",
        }));
    }
    serde_json::to_vec_pretty(&doc).expect("a JSON value writes")
}

/// Acceptance 0: the `host-daemon` golden (cloudspec 4510b4a), with pool `build` for its scope
/// `build-node`, applies its one mapped workload part `node-daemon` with its command and run-as
/// user, but not its volume `/srv/pool/work` (`parts.node-daemon.volumes[0]`,
/// `weft_host_path_unsupported`), and records none of its links: links[4] and links[5] move data
/// and the coverage refuses them (`weft_data_link_unsupported`), so no component is added for
/// their end `pool-daemon` either (a part refused whole). links[0] to links[3] are refused too
/// (`weft_network_unsupported`), and so is node-daemon's port `ssh` (`ports[0]`): no link is
/// checked for a carrier, and the workload serves no port.
#[test]
fn the_host_daemon_golden_applies_no_refused_volume_and_records_no_refused_data_link() {
    let mut host = ControlHost::start();
    let client = host.client();
    let world = ProcessWorld::new(&client);
    let pool = client
        .command(
            "weft.infrastructure.CreateNodePool",
            OPERATOR,
            json!({}),
            json!({"name": "build", "zone": "z1", "machine_type": "m1", "image": "weft-node", "min_size": 0, "max_size": 8}),
        )
        .expect("the control host answers");
    assert_eq!(pool.body["outcome"], json!("created"), "{}", pool.body);

    let answer = world.apply(&client, &cloudspec::golden("host-daemon"));
    assert_eq!(answer.status, 202, "{}", answer.body);
    let parts: Vec<&str> = answer.body["parts"]
        .as_array()
        .expect("parts")
        .iter()
        .filter_map(|part| part["part"].as_str())
        .collect();
    assert_eq!(parts, ["node-daemon"], "{}", answer.body);
    assert_eq!(answer.body["links"], json!([]), "{}", answer.body);

    host.stop();
    let ports = Ports::open(&host.state_path()).expect("the state file opens");
    let workloads = workloads(&ports);
    assert_eq!(
        workloads.keys().collect::<Vec<_>>(),
        ["node-daemon"],
        "{workloads:?}"
    );
    let daemon = &workloads["node-daemon"];
    assert_eq!(daemon.processes[0].command, vec!["poold", "node"]);
    assert_eq!(
        daemon.run_as.as_ref().map(|run_as| run_as.user.as_str()),
        Some("builder")
    );
    assert_eq!(volumes(daemon), Vec::new(), "{daemon:?}");
    assert_eq!(port_names(daemon), Vec::<String>::new(), "{daemon:?}");
    assert_eq!(weft_impl::links::list(&ports), Vec::new(), "a link");
    let components: Vec<String> = ComponentStorage::list(&ports)
        .into_iter()
        .map(|row| row.data.name.0)
        .collect();
    assert_eq!(components, ["node-daemon"]);
}

/// Acceptance 1: a process part with `command` and `args` defines a workload whose `Main`
/// process runs the command words followed by the args.
#[test]
fn a_process_parts_args_follow_its_command_words() {
    let mut host = ControlHost::start();
    let client = host.client();
    let world = ProcessWorld::new(&client);
    let mut part = cloudspec::process_part();
    part["args"] = json!(["--slots", "8", "--log=json"]);
    let answer = world.apply(&client, &cloudspec::submission_with_part("daemon", &part));
    assert_eq!(answer.status, 202, "{}", answer.body);

    host.stop();
    let ports = Ports::open(&host.state_path()).expect("the state file opens");
    let workloads = workloads(&ports);
    assert_eq!(
        workloads["daemon"].processes[0].command,
        vec!["poold", "serve", "--slots", "8", "--log=json"]
    );
}

/// The rest of the class of outcome 2: whatever the coverage marks `refused` inside a mapped
/// part is not applied, whichever member it is. A process part with two environment variables,
/// two prestart steps, two volumes, two ports and args, whose coverage refuses the variable
/// `TOKEN`, prestart step 0, volume 1, port 1 and the args, defines its workload with the variable
/// `POOLD_LOG`, prestart step 1, volume 0, the port `web` and the command alone.
#[test]
fn nothing_the_coverage_refuses_inside_a_mapped_part_reaches_its_workload() {
    let mut host = ControlHost::start();
    let client = host.client();
    let world = ProcessWorld::new(&client);
    let mut part = cloudspec::process_part();
    part["environment"] = json!({"POOLD_LOG": "info", "TOKEN": "secret"});
    part["prestart"] = json!([
        {"command": ["mkdir", "-p", "/srv/refused"], "privileged": true},
        {"command": ["mkdir", "-p", "/srv/kept"]},
    ]);
    part["volumes"] = json!([
        {"host_path": "/srv/kept", "mount": "same", "mode": "rw"},
        {"host_path": "/srv/refused", "mount": "same", "mode": "ro"},
    ]);
    part["ports"] = json!([
        {"name": "web", "port": 8080, "protocol": "http"},
        {"name": "refused", "port": 9090},
    ]);
    part["args"] = json!(["--refused"]);
    let bytes = refusing(
        &cloudspec::submission_with_part("daemon", &part),
        &[
            "parts.daemon.environment.TOKEN",
            "parts.daemon.prestart[0]",
            "parts.daemon.volumes[1]",
            "parts.daemon.ports[1]",
            "parts.daemon.args",
        ],
    );
    let answer = world.apply(&client, &bytes);
    assert_eq!(answer.status, 202, "{}", answer.body);

    host.stop();
    let ports = Ports::open(&host.state_path()).expect("the state file opens");
    let workloads = workloads(&ports);
    let daemon = &workloads["daemon"];
    let process = &daemon.processes[0];
    assert_eq!(process.command, vec!["poold", "serve"]);
    assert_eq!(
        process.environment,
        BTreeMap::from([("POOLD_LOG".to_owned(), "info".to_owned())])
    );
    let prestart: Vec<Vec<String>> = daemon
        .prestart
        .iter()
        .flatten()
        .map(|step| step.command.clone())
        .collect();
    assert_eq!(prestart, vec![vec!["mkdir", "-p", "/srv/kept"]]);
    assert_eq!(
        volumes(daemon),
        vec![("/srv/kept".to_owned(), "same".to_owned(), "Rw".to_owned())],
        "{daemon:?}"
    );
    assert_eq!(port_names(daemon), vec!["web".to_owned()], "{daemon:?}");
}

/// slot's architecture as cloudspec reads it (the copy `story:slot-node-network` tests with).
const SLOT: &str = include_str!("network/slot.architecture.yaml");

/// The class of outcome 2 among the network constructs `story:slot-node-network` applies: slot's
/// architecture, its scope `workstation` on a node of the world, applied with a coverage that
/// refuses the link `slot-daemon -> sccache` (`links[5]`), the border entry `slot-daemon`
/// (`border.slot-daemon`, as cloudspec writes a border entry) and node-daemon's egress
/// `crates.io:443` (`parts.node-daemon.egress[0]`): the other five links are recorded, no
/// component is on the border, and no claim is declared.
#[test]
fn a_refused_link_border_entry_and_egress_of_slots_architecture_are_not_applied() {
    let w = World::new();
    let deployer = json!({"user": "u", "home": "/var/lib/deploy", "runtime_dir": "/run/user/1000"});
    let workstation = w.node(&w.hosts, &deployer);
    let mut architecture: Value = serde_norway::from_str(SLOT).expect("the architecture reads");
    architecture["parts"]["workstation"]["placement"]["host"] = json!(workstation);
    let bytes = refusing(
        &cloudspec::submission_of(&architecture, &[]),
        &[
            "links[5]",
            "border.slot-daemon",
            "parts.node-daemon.egress[0]",
        ],
    );
    let answer = w.process.apply(&w.client, &bytes);
    assert_eq!(answer.status, 202, "{}", answer.body);
    assert_eq!(
        (&answer.body["border"], &answer.body["claims"]),
        (&json!([]), &json!([])),
        "{}",
        answer.body
    );

    let mut w = w;
    w.host.stop();
    let ports = Ports::open(&w.host.state_path()).expect("the state file opens");
    let names: BTreeMap<String, (String, bool)> = ComponentStorage::list(&ports)
        .into_iter()
        .map(|row| {
            (
                row.data.component_id.0 .0,
                (row.data.name.0, row.data.on_border),
            )
        })
        .collect();
    let mut links: Vec<(String, String)> = weft_impl::links::list(&ports)
        .into_iter()
        .map(|row| {
            (
                names[&row.data.caller_component_id.0 .0].0.clone(),
                names[&row.data.target_component_id.0 .0].0.clone(),
            )
        })
        .collect();
    links.sort();
    let link = |from: &str, to: &str| (from.to_owned(), to.to_owned());
    assert_eq!(
        links,
        vec![
            link("agent-session", "node-daemon"),
            link("agent-session", "slot-daemon"),
            link("node-daemon", "agent-session"),
            link("operator", "slot-daemon"),
            link("slot-daemon", "node-daemon"),
        ]
    );
    let bordered: Vec<&String> = names
        .values()
        .filter(|(_, on_border)| *on_border)
        .map(|(name, _)| name)
        .collect();
    assert_eq!(bordered, Vec::<&String>::new());
    assert_eq!(ClaimStorage::list(&ports), Vec::new(), "a claim");
}
