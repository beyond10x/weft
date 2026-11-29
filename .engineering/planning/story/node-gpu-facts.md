---
format: aep.planning-md/3
id: story:node-gpu-facts
kind: story
status: implemented
title: The node agent reports the host's GPUs as inventory devices (the devices port on one host)
relations:
- decomposes: epic:model-gateway
- serves: vision:weft
scope:
- confidence: cited
  path: product/cloud/crates/weft-agent/
- confidence: cited
  path: product/cloud/crates/weft-impl/
- confidence: cited
  path: product/cloud/crates/weft-platform/
- confidence: cited
  path: product/cloud/crates/weft-testkit/tests/
revision: 8
transitions:
- {from: "draft", to: "proposed", at: "2026-11-29T03:43:04Z", actor: "human:operator", revision: 6}
- {from: "proposed", to: "active", at: "2026-11-29T03:43:04Z", actor: "human:operator", revision: 7, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-29T04:39:17Z", actor: "human:operator", revision: 8, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Found

The owner asked on 2026-11-29, relayed by cloudspec, that weft detect a host's GPUs. weft's node
agent reports node facts, but no GPU: `product/cloud/crates/weft-platform/src/node.rs:276` holds
only `gpu_passthrough`. cloudspec's runtime port `devices` (crates/cloudspec/format/ports.yaml:41
in cloudspec) is not served by weft. The entity is `cloud.inventory.Device`
(blocks/2-infrastructure/inventory.yaml in cloudspec, vendored in `ess/cloud/`), with these fields:
- device_id, node_id;
- class_name `gpu`;
- hardware_id, a GPU UUID or PCI address;
- vendor, model, memory_bytes, driver_version.

## Outcome

1. The node agent reads the host's GPUs at start and reports each one as a device of class `gpu`:
   vendor, model, memory, driver version and hardware id. A host with no GPU reports none.
2. Reading the GPUs uses what the host offers without root: `nvidia-smi --query-gpu` where it
   exists, otherwise the PCI display devices under `/sys/bus/pci/devices` (vendor and device id,
   no memory).
3. The device rows reach the control host with the node facts and are listed by the inventory view
   that holds devices.
4. cloudspec's list of what weft serves can move `devices` to served for one host, with file:line.

## Scope

`product/cloud/crates/weft-platform/`, `product/cloud/crates/weft-agent/`,
`product/cloud/crates/weft-impl/`, `product/cloud/crates/weft-testkit/tests/`.

## Acceptance

1. A test feeds recorded `nvidia-smi` output (one GPU, two GPUs) and a recorded sysfs tree with no
   GPU, and reads the expected device rows, or none.
2. A test runs a node agent against the control host in-process and reads the node's GPU device in
   the inventory view.
3. The gate `slot --timeout 30m sh -c 'tools/test-setup.d/10-generated.sh && task check'` exits 0.
   No test needs a GPU on the machine that runs it.
