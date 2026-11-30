---
format: aep.planning-md/3
id: story:container-contract-ports
kind: story
status: draft
title: A contract port of a container workload is reachable by the workloads linked to it and by nothing else
relations:
- decomposes: epic:container-runtime
- serves: vision:weft
- depends_on: story:container-network-spec
- depends_on: story:container-runtime-adapter
- depends_on: story:ess-system-runtime
scope:
- confidence: inferred
  path: product/cloud/crates/weft-agent/src
- confidence: inferred
  path: product/cloud/crates/weft-platform/src/local
- confidence: cited
  path: product/cloud/crates/weft-platform/src/ports.rs
- confidence: inferred
  path: product/cloud/crates/weft-testkit/tests/network
- confidence: inferred
  path: tools/slow.d
revision: 4
---
## Epic

Decomposes `epic:container-runtime`, outcome item 3: the 7 contract ports of the target
model-gateway (gateway.ports[0-3], local-models.ports[0], pool.ports[0-1],
`weft_network_unsupported`). A contract port of a container workload is reachable by the
workloads linked to it and by nothing else.

Waits on cloudspec through `story:container-network-spec` (what address a contract port has and
how a caller learns it). Its content holds whatever runtime is chosen; it runs on the adapter of
`story:container-runtime-adapter`.

## Found

- The node only observes the ports of host processes, read from `/proc` in the host's
  namespaces; "weft moves no byte and enforces nothing"
  (`product/cloud/crates/weft-platform/src/ports.rs:1-7`). A container instance has its own
  network namespace (`story:container-runtime-adapter`, outcome 1), where nothing reaches it.
- `ServedPort` has no contract port (`ess/cloud/5-workloads/workloads.yaml:554-588`); cloudspec
  refuses each contract port for weft (cloudspec 27da731,
  `crates/cloudspec/src/generate/weft/runs.rs:150-157`).
- `story:ports-node-endpoints-local` publishes a port on a host address for the border; it says
  nothing of reach between linked workloads.

## Outcome

1. Each contract port of a container instance gets the address `story:container-network-spec`
   vendors, and the node observes it listening there, as `InstancePortsObserved` reports host
   ports today.
2. The caller of a link that names the port learns the address the way the spec declares (the
   proposal: `<PORT>_ADDRESS=host:port` in the caller's environment) and reaches the port there.
3. A workload with no link to the port does not reach it, and the node never opens the port on a
   host address (default deny); publishing on a host address for the border is
   `story:ports-node-endpoints-local`'s.
4. The pool's two ports: `sessions` (in) is served on the port the binding gives the pool's ESS
   runtime and reached as in 1 to 3, under the isolation `story:ess-system-runtime` runs the pool
   with; `runtime` (out, a need on `ess_runtime`) is met by the runtime the pool runs in and gets
   no address.
5. Egress: an out port of a container workload to a part outside the architecture (the gateway's
   `hosted` to `provider`) reaches its destination from that workload, as the spec declares it,
   and from no other workload.

## Domain relations

- `weft.architecture.Link` -> the served port that carries it, many-to-one, references —
  inferable: `ess/cloud/9-composition/architecture.yaml`, entity `weft.architecture.Link`, field
  `to_port` (a field, not a `relations:` entry).
- A contract port -> its address: as `story:container-network-spec` vendors it.

## Scope

- `product/cloud/crates/weft-platform/src/ports.rs` (cited)
- `product/cloud/crates/weft-platform/src/local/` (inferred: the network of the adapter)
- `product/cloud/crates/weft-agent/src/` (inferred)
- `product/cloud/crates/weft-testkit/tests/network/` (inferred)
- `tools/slow.d/` (inferred)

## Tests stay fast

The test step checks the address plan and the observation against the stub runtime of
`story:container-runtime-adapter`. The reach and the refusal between two real containers are one
check of the `slow` lane, two containers of the cached image per run.

## Acceptance

The tests of the test step build their workloads and links with the commands of the spec
(`DefineWorkload`, `AddLink`), not through the apply route, and run on the stub runtime of
`story:container-runtime-adapter`.

1. A test with a container workload serving one contract port and a second workload linked to it:
   the port is observed at the address the spec gives it, and the caller's start spec holds the
   variable the spec names with that address.
2. The same test reads no host address for the port: the start request to the stub publishes no
   port on the host, and the node's endpoints record none.
3. A test with the pool built as an `ess_system` workload and the gateway linked to `sessions`:
   `sessions` has an address and the gateway's variable names it; `runtime` has none.
4. The `slow` hook: from a container of the linked caller a connection to the port succeeds; from a
   container of an unlinked workload it fails; the gateway's container reaches a provider stub
   outside the architecture and the unlinked container does not; the hook prints
   `contract-ports: ok`.
5. The gate: `slot --tokens 7 --timeout 30m sh -c 'export TEST_STEP_THREADS=6; tools/test-setup.d/10-generated.sh && task check'` exits 0.

## Rules for this work

- Builds and tests run through `slot`: `cargo` is shimmed; anything else that compiles or tests
  carries the `slot` prefix. A script that only measures, probes or waits runs without it.
- No test runs over 60 s (nextest kills it); the test step ends within 120 s. A test over 5 s is
  named with its time in the report.
- A pool job is killed after 10 minutes unless it names its time with `slot --timeout` (at most
  30m; `SLOT_TIMEOUT=30m cargo ...` for a shimmed call).
- No Python in anything committed: Rust or POSIX sh.
- The test step makes no request that leaves the host.
