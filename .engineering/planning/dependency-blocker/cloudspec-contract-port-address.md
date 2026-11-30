---
format: aep.planning-md/3
id: dependency-blocker:cloudspec-contract-port-address
kind: dependency-blocker
status: cleared
title: cloudspec does not declare the address of a contract port of a container workload, nor how a linked caller reaches it
relations:
- blocks: story:container-network-spec
revision: 3
transitions:
- {from: "open", to: "cleared", at: "2026-11-30T08:32:06Z", actor: "human:operator", revision: 3, decided_on: {"recorded":{"approval":1}}}
---
# cloudspec does not declare how a contract port of a container workload is reached

## Found

- A contract port (`{name, direction, kind, contract}` of a part, cloudspec
  `docs/layers/workload-ports.md` at 27da731) has no number, socket or address in the blocks.
  `weft.workloads.ServedPort` (`ess/cloud/5-workloads/workloads.yaml:554`) has `tcp`, `unix`,
  `fifo` and `udp`, and no contract.
- The vendored model has no Network entity and no per-instance network address (epic
  `container-runtime`, Found). `weft.workloads.NetworkNeed` `Isolated` reads "only the traffic its
  links and egress allow reaches it" (`ess/cloud/5-workloads/workloads.yaml:545-553`), and
  `weft.architecture.Link` is "an allowed call ... to one port by number or by name"
  (`ess/cloud/9-composition/architecture.yaml:325-345`); nothing says what address the caller
  dials.
- `cloudspec generate weft` refuses 7 contract ports of the target model-gateway as
  `weft_network_unsupported` (cloudspec 27da731,
  `crates/cloudspec/src/generate/weft/runs.rs:150-157`).

## cloudspec's draft

cloudspec drafts it in its story `contract-port-addresses`. The proposal, whose names may change in
its review: `cloud.shared.NetworkId`, one network per scope; the address of a contract port is the
label of its part plus a port number; a linked caller gets `<PORT>_ADDRESS=host:port`.

## What cloudspec has to declare

1. What a contract port of a workload becomes on a target: a served port with a number, a name
   the caller resolves, or both.
2. Where a running instance has its address (per instance or per workload), and what spans a
   network (the formation, the scope, one link): each relation as a `relations:` entry, or an
   `UNMAPPED:` marker where the owner of cloudspec has not decided.
3. How a linked caller learns the address it dials (an environment variable, a name, the
   binding).
4. How an out port of a container workload to a part outside the architecture is carried (an
   egress of a container workload is refused today: `runs.rs:162-165` at 27da731).

## What it stops

`story:container-network-spec`, and through it `story:container-contract-ports` and
`story:container-link-carriers`.

## Cleared when

cloudspec's blocks declare it at a commit weft can pin.
