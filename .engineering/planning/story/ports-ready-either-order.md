---
format: aep.planning-md/3
id: story:ports-ready-either-order
kind: story
status: implemented
title: An instance that plans ports goes Ready whichever of its running and port reports comes first
relations:
- decomposes: epic:slot-node-daemon
- serves: vision:weft
scope:
- confidence: cited
  path: ess/4-applications/workloads.yaml
- confidence: cited
  path: product/cloud/crates/weft-impl/src/behaviours/record_instance_running.rs
- confidence: cited
  path: product/cloud/crates/weft-testkit/tests/
revision: 5
transitions:
- {from: "draft", to: "proposed", at: "2026-11-28T19:17:12Z", actor: "human:operator", revision: 3}
- {from: "proposed", to: "active", at: "2026-11-28T19:17:13Z", actor: "human:operator", revision: 4, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-28T20:16:11Z", actor: "human:operator", revision: 5, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Found

Integration gate at b0b7cff (story slot-node-network merged beside story
released-assignment-start-race): `network::a_process_part_with_three_ports_runs_and_its_instance_records_them_observed`
failed with three `Observed` port observations, state Running and health Starting. The node agent
starts a process before it sends RecordInstanceRunning, and reads ports each supervision pass, so
RecordPortObservations can arrive while the instance is Starting (outcome `recorded`). The agent
then stops reporting, and RecordInstanceRunning takes `running` for an instance that plans ports.
Nothing makes the instance Ready.

## Outcome

1. RecordInstanceRunning takes `running-ready` for a Starting instance with health Starting and no
   `ready` check when it plans no port, or when its recorded port observations exist and none is
   `PortNotObserved`; whichever of the two commands comes second makes the instance Ready.

## Scope

`ess/4-applications/workloads.yaml`, `product/cloud/crates/weft-impl/src/behaviours/record_instance_running.rs`,
`product/cloud/crates/weft-testkit/tests/`, `quality/spec-diff-acknowledgements.json`.

## Acceptance

1. A testkit test records all-observed port observations on a Starting instance that plans ports,
   then RecordInstanceRunning, and reads health Ready and InstanceReady; red before the change.
2. `slot --timeout 30m sh -c 'tools/test-setup.d/10-generated.sh && task check'` exits 0.
