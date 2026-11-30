//! The node agent reports the host's GPUs as inventory devices (`story:node-gpu-facts`,
//! acceptance 2): a control host of the test build ([`ControlHost`]: the in-process host of
//! `weft_testkit::InProcess` serves no node channel) and the node agent's run
//! (`weft_agent::agent::run`) in a thread of this process, with a node-facts port of this file
//! that observes one GPU. The agent sends `weft.inventory.ReportDevice` for it with its node
//! facts, and `weft.inventory.NodeDevices` lists it. No case needs a GPU on the machine that runs
//! it: the GPU is a value of this file.
//!
//! The behaviour of `ReportDevice` (`weft_impl`, `src/behaviours/report_device.rs`) is driven
//! through the control host in each of its outcomes on seeded rows.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use weft_client::Client;
use weft_impl::context::mint;
use weft_impl::Row;
use weft_platform::node::{
    Capacity, Device, Exec, ExecError, ExecState, Exited, Facts, Isolation,
    IsolationLevel as PortIsolation, NodeFacts, Process,
};
use weft_platform::Refusal;
use weft_testkit::steps::{self, NODE_AGENT, OPERATOR};
use weft_testkit::ControlHost;
use weft_types::inventory::{
    DeviceData, DeviceSnapshot, DeviceState, ResourceCategory, ResourceClassData,
    ResourceClassSnapshot, ResourceClassState, ResourceLifetime, ResourceScope, ResourceUnit,
};
use weft_types::primitives::Uuid;
use weft_types::shared::{DeviceId, NodeId, ResourceClassName, Sharing};

/// How long a case waits for the agent or the control host.
const LIMIT: Duration = Duration::from_secs(30);

const NODE_DEVICES: &str = "weft.inventory.NodeDevices";

/// The GPU the node of this file observes.
fn the_gpu() -> Device {
    Device {
        class_name: "gpu".to_owned(),
        hardware_id: "GPU-00000000-1111-2222-3333-444444444444".to_owned(),
        vendor: "NVIDIA".to_owned(),
        model: "NVIDIA Test GPU".to_owned(),
        memory_bytes: Some(24 * 1024 * 1024 * 1024),
        driver_version: Some("550.54.14".to_owned()),
    }
}

/// A node that observes one cpu, `Container` isolation and [`the_gpu`], and whose `exec` port
/// runs nothing.
struct Node;

impl NodeFacts for Node {
    fn observe(&self) -> Result<Facts, Refusal> {
        Ok(Facts {
            capacity: vec![Capacity {
                resource_class: "cpu".to_owned(),
                amount: 1,
            }],
            isolation: Isolation {
                levels: vec![PortIsolation::Container],
                cgroups_delegated: Some(true),
                egress_denied: Some(true),
                kvm_present: Some(false),
                gpu_passthrough: Some(false),
            },
            deployer: None,
            devices: vec![the_gpu()],
        })
    }
}

impl Exec for Node {
    fn run(&self, _: &Process, _: &mut dyn FnMut(ExecState)) -> Result<Exited, ExecError> {
        Err(Refusal::NotServed {
            operation: "exec in a device test".to_owned(),
        }
        .into())
    }
}

/// A report file of this test process named `name`, absent.
fn report_path(name: &str) -> PathBuf {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("node-devices-{name}-{}.jsonl", std::process::id()));
    let _ = std::fs::remove_file(&path);
    path
}

/// The complete lines of the report file at `path`.
fn lines(path: &std::path::Path) -> Vec<Value> {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let complete = text.rfind('\n').map_or("", |end| &text[..end]);
    complete
        .lines()
        .map(|line| serde_json::from_str(line).expect("a report line"))
        .collect()
}

/// Waits until `done` answers, at most [`LIMIT`]; `what` and `state` say what was missing.
fn wait<T>(what: &str, state: impl Fn() -> String, mut done: impl FnMut() -> Option<T>) -> T {
    let start = Instant::now();
    loop {
        if let Some(value) = done() {
            return value;
        }
        assert!(
            start.elapsed() < LIMIT,
            "{what} after {LIMIT:?}: {}",
            state()
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// A node of a new fixed pool, provisioned and not joined: its identity and join token.
fn provisioned(client: &Client) -> steps::Provisioned {
    let cloud_id = steps::create_cloud(client);
    steps::declare_zone(client, &cloud_id, "z1");
    let pool = steps::create_node_pool(client, &cloud_id);
    steps::provision_pool_node(client, &pool)
}

/// `DefineResourceClass` of `gpu` as ClusterOperator: a node-local count of exclusive units.
fn define_gpu_class(client: &Client) {
    let answer = client
        .command(
            "weft.inventory.DefineResourceClass",
            OPERATOR,
            json!({}),
            json!({
                "class_name": "gpu",
                "category": "Compute",
                "unit": "Count",
                "divisible": false,
                "sharing": ["Exclusive"],
                "scope": "NodeLocal",
                "lifetime": "Independent",
            }),
        )
        .expect("the control host answers");
    assert_eq!(answer.body["outcome"], json!("defined"), "{}", answer.body);
}

/// Runs the node agent of `node` against `host` in a thread of its own; its report file.
fn start_agent(host: &ControlHost, node: &steps::Provisioned, name: &str) -> PathBuf {
    let report = report_path(name);
    let mut options = weft_agent::agent::Options::parse([
        "--control".to_owned(),
        format!("http://{}", host.address()),
        "--node-id".to_owned(),
        node.node_id.clone(),
        "--join-token".to_owned(),
        node.join_token.clone(),
        "--substrate".to_owned(),
        "/nonexistent/substrate.sock".to_owned(),
        "--report".to_owned(),
        report.to_string_lossy().into_owned(),
    ])
    .expect("the arguments parse");
    options.pass = crate::host_paths::PASS;
    std::thread::spawn(move || weft_agent::agent::run(&options, &Node, &Node));
    report
}

/// The rows of `weft.inventory.NodeDevices` for `node_id`.
fn node_devices(client: &Client, node_id: &str) -> Vec<Value> {
    let answer = client
        .view(NODE_DEVICES, &[("node_id", node_id)])
        .expect("the control host answers");
    assert_eq!(answer.status, 200, "{NODE_DEVICES}: {}", answer.body);
    answer.body["rows"]
        .as_array()
        .unwrap_or_else(|| panic!("no rows in {}", answer.body))
        .clone()
}

/// The report line of the agent's answer for the device `hardware_id`, when written.
fn device_line(report: &[Value], hardware_id: &str) -> Option<Value> {
    report
        .iter()
        .find(|line| line["device"] == json!(hardware_id))
        .cloned()
}

fn opened(report: &[Value]) -> bool {
    report.iter().any(|line| line["hello"] == json!("opened"))
}

/// Acceptance 2 of `story:node-gpu-facts`: the node agent reads its GPU at start and reports it
/// with its node facts as a device of class `gpu`; `weft.inventory.NodeDevices` of its node lists
/// it with its vendor, model, memory, driver version and hardware id, in `Wiping`, the state a new
/// device starts in. The agent's report names the outcome `reported`, and the agent goes on to
/// open its session.
#[test]
fn the_node_agent_reports_its_gpu_and_the_inventory_view_lists_it() {
    let host = ControlHost::start();
    let client = &host.client();
    let node = provisioned(client);
    define_gpu_class(client);
    assert!(node_devices(client, &node.node_id).is_empty());

    let report = start_agent(&host, &node, "reported");
    let rows = wait(
        "no device of the node in weft.inventory.NodeDevices",
        || format!("{:?}", lines(&report)),
        || {
            let rows = node_devices(client, &node.node_id);
            (!rows.is_empty()).then_some(rows)
        },
    );
    let gpu = the_gpu();
    assert_eq!(rows.len(), 1, "{rows:?}");
    let row = &rows[0];
    assert_eq!(row["node_id"], json!(node.node_id), "{row}");
    assert_eq!(row["class_name"], json!("gpu"), "{row}");
    assert_eq!(row["hardware_id"], json!(gpu.hardware_id), "{row}");
    assert_eq!(row["vendor"], json!(gpu.vendor), "{row}");
    assert_eq!(row["model"], json!(gpu.model), "{row}");
    assert_eq!(row["memory_bytes"], json!(gpu.memory_bytes), "{row}");
    assert_eq!(row["driver_version"], json!(gpu.driver_version), "{row}");
    assert_eq!(row["state"], json!("Wiping"), "{row}");
    assert!(row["parent_device_id"].is_null(), "{row}");
    assert!(
        row["device_id"].as_str().is_some_and(|id| !id.is_empty()),
        "{row}"
    );

    let lines = wait(
        "the agent does not open its session",
        || format!("{:?}", lines(&report)),
        || {
            let lines = lines(&report);
            opened(&lines).then_some(lines)
        },
    );
    assert_eq!(
        device_line(&lines, &gpu.hardware_id),
        Some(json!({"device": gpu.hardware_id, "outcome": "reported"})),
        "{lines:?}"
    );
}

/// The class `gpu` is the operator's to define (`weft.inventory.ResourceClass`, "classes are
/// defined by the ClusterOperator through DefineResourceClass"): before it is, `ReportDevice`
/// answers `unknown-class`. The agent writes that answer to its report and runs on: it opens its
/// session, and no device is listed.
#[test]
fn without_the_gpu_class_the_agent_reports_the_refusal_and_runs_on() {
    let host = ControlHost::start();
    let client = &host.client();
    let node = provisioned(client);

    let report = start_agent(&host, &node, "unknown-class");
    let lines = wait(
        "the agent does not open its session",
        || format!("{:?}", lines(&report)),
        || {
            let lines = lines(&report);
            opened(&lines).then_some(lines)
        },
    );
    let gpu = the_gpu();
    assert_eq!(
        device_line(&lines, &gpu.hardware_id),
        Some(json!({"device": gpu.hardware_id, "outcome": "unknown-class"})),
        "{lines:?}"
    );
    assert!(node_devices(client, &node.node_id).is_empty());
}

/// A `weft.inventory.ResourceClass` row named `name` in `state`.
fn class_row(name: &str, state: ResourceClassState) -> Row {
    Row::ResourceClass(ResourceClassSnapshot {
        state,
        data: ResourceClassData {
            class_name: ResourceClassName(name.to_owned()),
            category: ResourceCategory::Compute,
            unit: ResourceUnit::Count,
            divisible: false,
            sharing: vec![Sharing::Exclusive],
            scope: ResourceScope::NodeLocal,
            lifetime: ResourceLifetime::Independent,
        },
    })
}

/// A `weft.inventory.Device` row of class `gpu` with a new identity on `node_id` in `state`:
/// its identity and the row.
fn device_row(node_id: &str, state: DeviceState) -> (String, Row) {
    let id = mint();
    let row = Row::Device(DeviceSnapshot {
        state,
        data: DeviceData {
            device_id: DeviceId(Uuid(id.clone())),
            node_id: NodeId(Uuid(node_id.to_owned())),
            class_name: ResourceClassName("gpu".to_owned()),
            hardware_id: format!("hw-{id}"),
            vendor: "NVIDIA".to_owned(),
            model: "seeded".to_owned(),
            memory_bytes: None,
            driver_version: None,
            parent_device_id: None,
            interconnect_id: None,
        },
    });
    (id, row)
}

/// `ReportDevice` as NodeAgent on `node_id` of class `class_name` with `hardware_id`, and the
/// optional parent and interconnect: the answer's body.
fn report_device(
    client: &Client,
    node_id: &str,
    class_name: &str,
    hardware_id: &str,
    parent: Option<&str>,
    interconnect: Option<&str>,
) -> Value {
    let answer = client
        .command(
            "weft.inventory.ReportDevice",
            NODE_AGENT,
            json!({}),
            json!({
                "node_id": node_id,
                "class_name": class_name,
                "hardware_id": hardware_id,
                "vendor": "NVIDIA",
                "model": "NVIDIA Test GPU",
                "memory_bytes": 1024,
                "driver_version": null,
                "parent_device_id": parent,
                "interconnect_id": interconnect,
            }),
        )
        .expect("the control host answers");
    answer.body
}

fn outcome(body: &Value) -> &str {
    body["outcome"].as_str().unwrap_or("<none>")
}

/// `ReportDevice` in each of its outcomes, in the selection precedence of its contract: the
/// missing references first (`unknown-class`, `parent-missing`, `interconnect-missing`), then the
/// predicate refusals in declaration order (`known`, `class-retired`, `parent-not-sliced`,
/// `interconnect-elsewhere`), then `reported`, which creates a `Wiping` device and publishes
/// `weft.inventory.DeviceReported`. An absent parent or interconnect is no reference and refuses
/// nothing; a hardware id known on one node is new on another, and a `Removed` device of the same
/// hardware id does not make it known.
#[test]
fn report_device_takes_each_outcome() {
    let (node, other) = (mint(), mint());
    let (sliced, sliced_row) = device_row(&node, DeviceState::Sliced);
    let (elsewhere, elsewhere_row) = device_row(&other, DeviceState::Free);
    let (removed, removed_row) = device_row(&node, DeviceState::Removed);
    let host = ControlHost::start_seeded(vec![
        class_row("gpu", ResourceClassState::Active),
        class_row("old", ResourceClassState::Retired),
        sliced_row,
        elsewhere_row,
        removed_row,
    ]);
    let client = &host.client();
    let removed_hw = format!("hw-{removed}");

    let body = report_device(client, &node, "tpu", "a", None, None);
    assert_eq!(outcome(&body), "unknown-class", "{body}");
    let body = report_device(client, &node, "gpu", "a", Some(&mint()), None);
    assert_eq!(outcome(&body), "parent-missing", "{body}");
    let body = report_device(client, &node, "gpu", "a", None, Some(&mint()));
    assert_eq!(outcome(&body), "interconnect-missing", "{body}");
    let body = report_device(client, &node, "old", "a", None, None);
    assert_eq!(outcome(&body), "class-retired", "{body}");
    let body = report_device(client, &node, "gpu", "a", Some(&elsewhere), None);
    assert_eq!(outcome(&body), "parent-not-sliced", "{body}");
    let body = report_device(client, &other, "gpu", "a", Some(&sliced), None);
    assert_eq!(outcome(&body), "parent-not-sliced", "{body}");
    let body = report_device(client, &node, "gpu", "a", None, Some(&elsewhere));
    assert_eq!(outcome(&body), "interconnect-elsewhere", "{body}");
    assert!(
        node_devices(client, &node).len() == 2,
        "only the seeded rows"
    );

    let body = report_device(client, &node, "gpu", "a", None, None);
    assert_eq!(outcome(&body), "reported", "{body}");
    let event = &body["published"][0];
    assert_eq!(
        event["event"],
        json!("weft.inventory.DeviceReported"),
        "{body}"
    );
    assert_eq!(event["payload"]["node_id"], json!(node), "{body}");
    assert_eq!(event["payload"]["hardware_id"], json!("a"), "{body}");
    let device_id = event["payload"]["device_id"]
        .as_str()
        .expect("the reported device's identity")
        .to_owned();

    let body = report_device(client, &node, "gpu", "a", None, None);
    assert_eq!(outcome(&body), "known", "{body}");
    // `known` precedes `class-retired` in the declaration order.
    let body = report_device(client, &node, "old", "a", None, None);
    assert_eq!(outcome(&body), "known", "{body}");
    let body = report_device(client, &other, "gpu", "a", None, None);
    assert_eq!(outcome(&body), "reported", "{body}");
    let body = report_device(client, &node, "gpu", &removed_hw, None, None);
    assert_eq!(outcome(&body), "reported", "{body}");
    let body = report_device(client, &node, "gpu", "slice-0", Some(&sliced), None);
    assert_eq!(outcome(&body), "reported", "{body}");
    let body = report_device(client, &other, "gpu", "b", None, Some(&elsewhere));
    assert_eq!(outcome(&body), "reported", "{body}");

    let rows = node_devices(client, &node);
    let row = rows
        .iter()
        .find(|row| row["device_id"] == json!(device_id))
        .unwrap_or_else(|| panic!("no row of {device_id} in {rows:?}"));
    assert_eq!(row["state"], json!("Wiping"), "{row}");
    assert_eq!(row["memory_bytes"], json!(1024), "{row}");
    assert!(row["driver_version"].is_null(), "{row}");
    let slice = rows
        .iter()
        .find(|row| row["hardware_id"] == json!("slice-0"))
        .unwrap_or_else(|| panic!("no slice in {rows:?}"));
    assert_eq!(slice["parent_device_id"], json!(sliced), "{slice}");
    assert_eq!(rows.len(), 5, "{rows:?}");
}
