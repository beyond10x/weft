---
format: aep.planning-md/3
id: story:container-network-spec
kind: story
status: implemented
title: 'Spec, cloudspec first: a contract port of a container workload has an address only its linked workloads reach; weft pins it'
relations:
- decomposes: epic:container-runtime
- serves: vision:weft
- depends_on: story:container-secret-keys-spec
scope:
- confidence: cited
  path: Taskfile.yml
- confidence: cited
  path: ess/cloud
- confidence: inferred
  path: ess/ess-inputs.yaml
- confidence: inferred
  path: product/cloud/crates
- confidence: cited
  path: quality/spec-diff-acknowledgements.json
revision: 10
transitions:
- {from: "draft", to: "proposed", at: "2026-11-30T08:32:06Z", actor: "human:operator", revision: 7}
- {from: "proposed", to: "active", at: "2026-11-30T08:32:06Z", actor: "human:operator", revision: 8, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-30T10:26:57Z", actor: "human:operator", revision: 10, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Epic

Decomposes `epic:container-runtime`, Order 1 (spec first) for outcome items 3 and 5: the noun "a
network or reachability between linked workloads" is declared before any runtime code. Its home is
cloudspec's blocks under `ess/cloud/` (`AGENTS.md:228-240`, Vendored blocks), so it changes in
cloudspec first and this story ends with a weft pin bump. It does not edit `ess/cloud/`.

Waits on cloudspec: `dependency-blocker:cloudspec-contract-port-address`. Waits on no runtime
decision.

## Found

- A contract port of a part has no number and no address in the blocks;
  `weft.workloads.ServedPort` has `tcp`, `unix`, `fifo` and `udp`, and no contract
  (`ess/cloud/5-workloads/workloads.yaml:554-588`).
- The vendored model has no Network entity and no per-instance network address. Reachability is
  stated only in words: `NetworkNeed` `Isolated`, "only the traffic its links and egress allow
  reaches it" (`ess/cloud/5-workloads/workloads.yaml:545-553`), and `weft.architecture.Link`, "an
  allowed call ... to one port by number or by name" (`ess/cloud/9-composition/architecture.yaml:325-345`).
- cloudspec refuses the 7 contract ports of the target model-gateway (gateway.ports[0-3],
  local-models.ports[0], pool.ports[0-1]) as `weft_network_unsupported` (cloudspec 27da731,
  `crates/cloudspec/src/generate/weft/runs.rs:150-157`).
- weft pins cloudspec at 8d47f02 (`Taskfile.yml:4`).
- cloudspec settled the design in its story `contract-port-addresses` (2026-11-30, in build): no
  new network entity. The network is the formation's private network the architecture block
  already declares (`Formation.internal_domain`, `Component.internal_name`
  `<name>.<formation>.internal`). A contract port's address is the part's internal name and the
  port's number (`tcp` or `published` on the contract in port; an `ess_system`'s in ports use
  `ess_runtime.<part>.port`). One new field: `Link.from_port` (Optional, also on `AddLink` and
  `LinkAdded`). A linked caller gets `<PORT>_ADDRESS=<host>:<n>` (PORT: the link's `from_port`
  upper-cased, `-` to `_`); refusals `address_variable_form` and `contract_port_unnumbered`. An
  out port linked to an external part is carried by that part's reach. Interior contract in
  ports are reachable only by link peers; border parts stay open. weft's coverage keeps
  CONTRACT_PORT refused and adds PORT_ADDRESS and EXTERNAL_PORT, all `weft_network_unsupported`
  until weft serves them.

## Outcome

1. A request to cloudspec names what weft needs declared (the points of
   `dependency-blocker:cloudspec-contract-port-address`): what a contract port becomes on a target,
   where an instance has its address and what spans a network, how a linked caller learns the
   address it dials, and how an out port to an external part is carried. Each relation a `relations:` entry, or `UNMAPPED:` where the owner of
   cloudspec has not decided.
2. `task vendor-update REV=<that commit>` moves `CLOUDSPEC_REV` and `ess/cloud/` to the commit
   that declares it; weft's own files and code follow any renamed field.
3. Reachability stays default deny: a contract port is reachable by the callers of the links that
   name it and by nothing else, as `NetworkNeed` `Isolated` says.

## Domain relations

- `weft.architecture.Link` -> the served port that carries it (on the target), many-to-one,
  references — inferable: `ess/cloud/9-composition/architecture.yaml`, entity
  `weft.architecture.Link`, field `to_port` ("the name of a port the target serves"), with the
  invariant "exactly one of `port` and `to_port`"; it is a field, not a `relations:` entry.
- A contract port -> its address, and an instance -> its network: requires-stakeholder-input,
  cloudspec's to declare (`dependency-blocker:cloudspec-contract-port-address`). This story
  writes no answer of its own.

## Scope

- `Taskfile.yml` (cited: `CLOUDSPEC_REV`)
- `ess/cloud/` (cited: only through `task vendor-update`)
- `ess/ess-inputs.yaml` (inferred: a new vendored file is added by hand)
- `product/cloud/crates/` (inferred: code that names a renamed field)
- `quality/spec-diff-acknowledgements.json` (cited: a pin bump acknowledges the diff of the
  vendored blocks, `tools/check.d/50-spec-diff`)

`story:container-secret-keys-spec` moves the same pin and rewrites the same acknowledgements:
this story lands after it (`depends_on`).

## Acceptance

1. `grep -c 'name: from_port$' ess/cloud/9-composition/architecture.yaml` prints `0` at the
   current pin 8d47f02 and at least `1` after the bump (the field on `weft.architecture.Link`,
   and on `AddLink` and `LinkAdded`), and weft carries a link's `from_port` through `AddLink`,
   `LinkAdded`, the links storage and the `FormationLinks` view (a test in
   `weft-bin/tests/link_from_port.rs`). Amended at implementation: the coverage rows
   CONTRACT_PORT, PORT_ADDRESS and EXTERNAL_PORT are constants in cloudspec's code and appear in no
   submission JSON, and none of cloudspec's weft goldens at af65fd2 has a contract-port link, so
   the first wording's `grep` in `tests/fixtures/cloudspec/` could not print more than `0`. A
   golden with a contract-port link comes from cloudspec with story:container-contract-ports.
2. `tools/check-vendor-lock.sh` exits 0 with `CLOUDSPEC_REV` at the cloudspec commit that merges
   `contract-port-addresses`, and `ess specify validate --path ess --strict-requires` exits 0.
3. The goldens tests pass at the new pin; a golden whose coverage gained a refused row is updated
   in the same change, and no part that was applied before is refused after.
4. The gate: `slot --tokens 7 --timeout 30m sh -c 'export TEST_STEP_THREADS=6; tools/test-setup.d/10-generated.sh && task check'` exits 0.

## Rules for this work

- Builds and tests run through `slot`: `cargo` is shimmed; anything else that compiles or tests
  carries the `slot` prefix. A script that only measures, probes or waits runs without it.
- No test runs over 60 s (nextest kills it); the test step ends within 120 s. A test over 5 s is
  named with its time in the report.
- A pool job is killed after 10 minutes unless it names its time with `slot --timeout` (at most
  30m; `SLOT_TIMEOUT=30m cargo ...` for a shimmed call).
- No Python in anything committed: Rust or POSIX sh.
- The test step makes no request that leaves the host.
