//! The apply route applies a part as the submission states it and its coverage maps it
//! (`story:cloudspec-apply-args`): a part's `args` follow its `command` in the workload's command,
//! and what the coverage marks `refused` inside a mapped part (an entry `parts.<key>.<path>`,
//! such as a host-path volume or a port), among the links (`links[<n>]`) or on the border
//! (`border.<part>`) is applied nowhere. No network, no cloudspec binary: the goldens are the
//! committed copies of `tests/fixtures/cloudspec/`.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use weft_impl::behaviour::{ClaimStorage, ComponentStorage, WorkloadStorage};
use weft_impl::Ports;
use weft_testkit::cloudspec::{self, ProcessWorld};
use weft_testkit::ControlHost;
use weft_types::workloads::{
    CheckKind, CheckRole, EnvironmentFile, Limits, Upgrade, UpgradeKind, WorkloadData,
};

use crate::cloudspec_goldens::{ready_command, seed_placement, selector_values, served};
use crate::host_paths::World;

/// The workloads of the state file of a stopped control host, by component name.
fn workloads(ports: &Ports) -> BTreeMap<String, WorkloadData> {
    WorkloadStorage::list(ports)
        .into_iter()
        .map(|row| (row.data.component.0.clone(), row.data))
        .collect()
}

/// The volumes of `workload`, `(host_path, mount, mode)` each: none for none.
pub(crate) fn volumes(workload: &WorkloadData) -> Vec<(String, String, String)> {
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

/// Acceptance 0 (`story:cloudspec-apply-args`), following the coverage of cloudspec a76f807
/// (`story:cloudspec-goldens-host-paths`, acceptance 2). The `host-daemon` golden, with pool
/// `build` and a `Ready` node `workstation` for its scopes, applies its one mapped workload part
/// `pool-daemon` (in scope `workstation`, run as the deploying user) with its command, its text
/// environment, its two host-path volumes under `${home}` and the three ports it serves: the unix
/// socket `jobs`, the FIFO `jobserver` and TCP `web` 9090. It records the three links the coverage
/// maps, each on its carrier port: `session -> pool-daemon` on `jobs` and `build-job ->
/// pool-daemon` on `jobserver` (paths: port 0), `operator -> pool-daemon` on `web` (9090).
/// What the coverage refuses is applied nowhere: `node-daemon` (`weft_run_as_not_deployer`) and
/// `build-job` (`weft_process_shape_unsupported`) get no workload (build-job is a link end only),
/// and links[3] to links[5] (to node-daemon) are not recorded.
///
/// Since cloudspec 0319367 (`story:cloudspec-goldens-single-rules`): pool-daemon carries the
/// reload by `HUP` and the parity of the four toolchain facts with the nodes of pool `build`
/// (`weft.parity/0`, the scope `build-node`); its `http` ready check, which the coverage refuses
/// (`parts.pool-daemon.checks.ready`, `weft_check_unsupported`), is not applied: the process has
/// no check. It names no limits, priority or environment file, and gets none.
#[test]
fn the_host_daemon_golden_applies_its_mapped_part_with_volumes_ports_and_links_on_their_carriers() {
    let host = ControlHost::start();
    let world = ProcessWorld::new(&host.client());
    let (mut host, pool_id) = seed_placement(host);
    let answer = world.apply(&host.client(), &cloudspec::golden("host-daemon"));
    assert_eq!(answer.status, 202, "{}", answer.body);
    let parts: Vec<&str> = answer.body["parts"]
        .as_array()
        .expect("parts")
        .iter()
        .filter_map(|part| part["part"].as_str())
        .collect();
    assert_eq!(parts, ["pool-daemon"], "{}", answer.body);
    let links: Vec<Value> = answer.body["links"]
        .as_array()
        .expect("links")
        .iter()
        .map(|link| {
            json!({
                "from": link["from"],
                "to": link["to"],
                "data": link["data"],
                "port": link["port"],
                "to_port": link["to_port"],
            })
        })
        .collect();
    assert_eq!(
        links,
        [
            json!({"from": "session", "to": "pool-daemon", "data": null, "port": 0, "to_port": "jobs"}),
            json!({"from": "build-job", "to": "pool-daemon", "data": null, "port": 0, "to_port": "jobserver"}),
            json!({"from": "operator", "to": "pool-daemon", "data": null, "port": 9090, "to_port": "web"}),
        ],
        "{}",
        answer.body
    );

    host.stop();
    let ports = Ports::open(&host.state_path()).expect("the state file opens");
    let workloads = workloads(&ports);
    assert_eq!(
        workloads.keys().collect::<Vec<_>>(),
        ["pool-daemon"],
        "{workloads:?}"
    );
    let daemon = &workloads["pool-daemon"];
    let process = &daemon.processes[0];
    assert_eq!(
        process.command,
        vec!["poold", "serve", "--web", "127.0.0.1:9090"]
    );
    assert_eq!(
        process.environment,
        BTreeMap::from([
            ("POOLD_LOG".to_owned(), "info".to_owned()),
            ("POOLD_SLOTS".to_owned(), "8".to_owned()),
        ])
    );
    assert_eq!(
        daemon.run_as.as_ref().map(|run_as| run_as.user.as_str()),
        Some("deployer")
    );
    let rw = |path: &str| (path.to_owned(), "same".to_owned(), "Rw".to_owned());
    assert_eq!(
        volumes(daemon),
        vec![rw("${home}/checkouts"), rw("${home}/.local/state/poold")],
        "{daemon:?}"
    );
    assert_eq!(
        served(daemon),
        vec![
            (
                "jobs".to_owned(),
                None,
                Some("${runtime_dir}/poold/jobs.sock".to_owned()),
                None
            ),
            (
                "jobserver".to_owned(),
                None,
                None,
                Some("${home}/.local/state/poold/jobserver.fifo".to_owned())
            ),
            ("web".to_owned(), Some(9090), None, None),
        ],
        "{daemon:?}"
    );
    assert_eq!(
        selector_values(daemon),
        BTreeMap::from([
            ("weft.placement/host".to_owned(), json!("workstation")),
            (
                "weft.parity/0".to_owned(),
                json!({
                    "facts": ["rustc_commit", "rust_targets", "go_version", "node_version"],
                    "peers": [{"pool": pool_id}],
                })
            ),
        ])
    );
    assert_eq!(
        daemon.upgrade,
        Some(Upgrade {
            kind: UpgradeKind::Reload,
            signal: Some("HUP".to_owned()),
            new_pid: None,
        })
    );
    assert_eq!(process.checks, Vec::new(), "the refused ready check");
    assert_eq!(
        (
            &daemon.limits,
            &daemon.process_priority,
            &daemon.environment_files
        ),
        (&None, &None, &None)
    );
    let names: BTreeMap<String, String> = ComponentStorage::list(&ports)
        .into_iter()
        .map(|row| (row.data.component_id.0 .0, row.data.name.0))
        .collect();
    let mut components: Vec<&String> = names.values().collect();
    components.sort();
    assert_eq!(
        components,
        ["build-job", "operator", "pool-daemon", "session"]
    );
    /// caller, target, protocol, port, data, named port.
    type Recorded = (String, String, String, Option<i64>, String, Option<String>);
    let mut recorded: Vec<Recorded> = weft_impl::links::carried(&ports)
        .into_iter()
        .map(|(row, to_port)| {
            (
                names[&row.data.caller_component_id.0 .0].clone(),
                names[&row.data.target_component_id.0 .0].clone(),
                format!("{:?}", row.data.protocol),
                row.data.port.map(|port| port.0),
                format!("{:?}", row.data.data),
                to_port,
            )
        })
        .collect();
    recorded.sort();
    let link = |from: &str, protocol: &str, port: Option<i64>, to_port: &str| {
        (
            from.to_owned(),
            "pool-daemon".to_owned(),
            protocol.to_owned(),
            port,
            "None".to_owned(),
            Some(to_port.to_owned()),
        )
    };
    assert_eq!(
        recorded,
        vec![
            link("build-job", "None", None, "jobserver"),
            link("operator", "Some(Http)", Some(9090), "web"),
            link("session", "None", None, "jobs"),
        ]
    );
    assert_eq!(ClaimStorage::list(&ports), Vec::new(), "a claim");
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

/// A `port_not_served` entry (cloudspec 08fb5d0, `story:cloudspec-goldens-ports`) is a refused
/// entry like any other: a field of a part that needs a runtime port weft's target does not serve,
/// written as cloudspec writes it (`note`, `object`, `port`, `rule: port_not_served`, `status:
/// refused`). In the goldens each such field lies in a part refused as a whole; here the part is
/// mapped. A process part with an environment, two volumes and two environment files, whose
/// coverage names `environment` (port `secret-store`) and `volumes` (port `volumes`) not served,
/// defines its workload with no environment and no volume, and with both environment files.
#[test]
fn nothing_a_port_not_served_entry_names_reaches_its_workload() {
    let mut host = ControlHost::start();
    let client = host.client();
    let world = ProcessWorld::new(&client);
    let mut part = cloudspec::process_part();
    part["volumes"] = json!([
        {"host_path": "/srv/a", "mount": "same", "mode": "rw"},
        {"host_path": "/srv/b", "mount": "same", "mode": "ro"},
    ]);
    part["environment_files"] = json!([
        {"path": "/etc/poold/env"},
        {"path": "/etc/poold/local.env", "optional": true},
    ]);
    let mut doc: Value = serde_json::from_slice(&cloudspec::submission_with_part("daemon", &part))
        .expect("the submission is JSON");
    let entries = doc["coverage"]["steps"][0]["entries"]
        .as_array_mut()
        .expect("coverage entries");
    for (field, port, id) in [
        ("environment", "secret-store", "C6"),
        ("volumes", "volumes", "N5"),
    ] {
        entries.push(json!({
            "note": format!(
                "part daemon field {field} needs the runtime port {port} ({id}), which generate weft does not serve"
            ),
            "object": format!("parts.daemon.{field}"),
            "port": port,
            "rule": "port_not_served",
            "status": "refused",
        }));
    }
    let bytes = serde_json::to_vec_pretty(&doc).expect("a JSON value writes");
    let answer = world.apply(&client, &bytes);
    assert_eq!(answer.status, 202, "{}", answer.body);

    host.stop();
    let ports = Ports::open(&host.state_path()).expect("the state file opens");
    let workloads = workloads(&ports);
    let daemon = &workloads["daemon"];
    assert_eq!(daemon.processes[0].command, vec!["poold", "serve"]);
    assert_eq!(
        daemon.processes[0].environment,
        BTreeMap::new(),
        "{daemon:?}"
    );
    assert_eq!(volumes(daemon), Vec::new(), "{daemon:?}");
    assert_eq!(
        daemon.environment_files,
        Some(vec![
            EnvironmentFile {
                path: "/etc/poold/env".to_owned(),
                optional: None,
            },
            EnvironmentFile {
                path: "/etc/poold/local.env".to_owned(),
                optional: Some(true),
            },
        ]),
        "{daemon:?}"
    );
}

/// The class of outcome 2 among the single rules cloudspec 0319367 maps
/// (`story:cloudspec-goldens-single-rules`): what its coverage still refuses inside a mapped
/// process part is not applied, and the rest of each rule is. A process part with limits of 500
/// millis, 256 MiB and 4096 open files, a `ready` check of kind `exec` and an `alive` check of
/// kind `http`, a required environment file and an optional one naming `${instance}`, and a stop
/// that kills `main` after 5 s, whose coverage refuses `limits.open_files`
/// (`weft_open_files_unsupported`), `checks.alive` (`weft_check_unsupported`),
/// `environment_files[1]` (a path naming `${instance}`) and `stop.kill` (`weft_stop_unsupported`),
/// defines its workload with the two ceilings, the `ready` check alone, the first file alone and
/// the 5 s grace with no kill scope. Since cloudspec 5aa070f (`story:cloudspec-goldens-stop-rule`)
/// `kill: mixed` maps and `kill: main` is the stop cloudspec still refuses, so the stop here kills
/// `main`.
#[test]
fn nothing_the_coverage_refuses_of_a_single_rule_reaches_its_workload() {
    let mut host = ControlHost::start();
    let client = host.client();
    let world = ProcessWorld::new(&client);
    let mut part = cloudspec::process_part();
    part["limits"] = json!({"cpu_millis": 500, "memory_mib": 256, "open_files": 4096});
    part["checks"] = json!({
        "ready": {"kind": "exec", "command": ["poold", "status"]},
        "alive": {"kind": "http", "port": 8080, "path": "/alive"},
    });
    part["environment_files"] = json!([
        {"path": "/etc/poold/env"},
        {"path": "/etc/poold/${instance}.env", "optional": true},
    ]);
    part["stop"] = json!({"grace": "5s", "kill": "main"});
    let bytes = refusing(
        &cloudspec::submission_with_part("daemon", &part),
        &[
            "parts.daemon.limits.open_files",
            "parts.daemon.checks.alive",
            "parts.daemon.environment_files[1]",
            "parts.daemon.stop.kill",
        ],
    );
    let answer = world.apply(&client, &bytes);
    assert_eq!(answer.status, 202, "{}", answer.body);

    host.stop();
    let ports = Ports::open(&host.state_path()).expect("the state file opens");
    let workloads = workloads(&ports);
    let daemon = &workloads["daemon"];
    assert_eq!(
        daemon.limits,
        Some(Limits {
            cpu_millis: Some(500),
            memory_mib: Some(256),
            open_files: None,
        }),
        "{daemon:?}"
    );
    let checks = &daemon.processes[0].checks;
    assert_eq!(checks, &vec![ready_command(&["poold", "status"])]);
    assert!(
        !checks
            .iter()
            .any(|check| check.role == CheckRole::Alive || check.kind == CheckKind::Http),
        "{checks:?}"
    );
    assert_eq!(
        daemon.environment_files,
        Some(vec![EnvironmentFile {
            path: "/etc/poold/env".to_owned(),
            optional: None,
        }])
    );
    let stop = daemon.stop.as_ref().expect("the stop");
    assert_eq!(
        (stop.grace.as_deref(), &stop.kill),
        (Some("5s"), &None),
        "{stop:?}"
    );
}

/// The whole-part refusal of the class: a process part whose `upgrade` reloads to a new process
/// ID (`new_pid: true`) is refused as a whole by cloudspec 0319367 (`parts.<key>` and
/// `parts.<key>.upgrade.reload.new_pid`). The apply takes the coverage's word: it answers `202`,
/// defines no workload and adds no component, rather than checking the refused part and answering
/// `422` `ReloadNewPidUnsupported` (which it answers for such a part the coverage maps).
#[test]
fn a_part_refused_for_a_reload_to_a_new_pid_reaches_no_workload() {
    let mut host = ControlHost::start();
    let client = host.client();
    let world = ProcessWorld::new(&client);
    let mut part = cloudspec::process_part();
    part["upgrade"] = json!({"reload": {"signal": "USR2", "new_pid": true}});
    let submission = cloudspec::submission_with_part("daemon", &part);
    let mapped = world.apply(&client, &submission);
    assert_eq!(mapped.status, 422, "{}", mapped.body);
    assert_eq!(
        mapped.body,
        json!({"refusal": "ReloadNewPidUnsupported", "part": "daemon"})
    );
    let bytes = refusing(
        &submission,
        &["parts.daemon", "parts.daemon.upgrade.reload.new_pid"],
    );
    let answer = world.apply(&client, &bytes);
    assert_eq!(answer.status, 202, "{}", answer.body);
    assert_eq!(answer.body["parts"], json!([]), "{}", answer.body);

    host.stop();
    let ports = Ports::open(&host.state_path()).expect("the state file opens");
    assert_eq!(WorkloadStorage::list(&ports), Vec::new());
    assert_eq!(ComponentStorage::list(&ports), Vec::new());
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
    architecture["parts"]["workstation"]["placement"]["host"] = json!(w.name_of(&workstation));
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
