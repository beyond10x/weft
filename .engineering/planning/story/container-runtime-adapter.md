---
format: aep.planning-md/3
id: story:container-runtime-adapter
kind: story
status: draft
title: The container runtime adapter on the node
relations:
- decomposes: epic:container-runtime
- serves: vision:weft
- depends_on: story:node-workloads-by-isolation
- depends_on: story:node-image-records
- depends_on: story:ports-node-images-local
scope:
- confidence: cited
  path: product/cloud/crates/weft-agent/src/main.rs
- confidence: inferred
  path: product/cloud/crates/weft-platform/src/local
- confidence: inferred
  path: product/cloud/crates/weft-platform/src/node.rs
- confidence: inferred
  path: product/cloud/crates/weft-testkit/tests
- confidence: inferred
  path: tools/slow.d
revision: 5
---
## Epic

Decomposes `epic:container-runtime`, outcome item 1 and Order 2: the one story that builds a
container runtime on the node.

**It waits on the runtime decision**: `decision-blocker:container-runtime-choice` (which OCI
runtime, rootless or not, directly or through substrate). That choice is the operator's. Nothing
below assumes an answer; the story is refined with the answer before it is proposed, and no other
story of the epic assumes a runtime.

## Found

- No container runtime is chosen or rejected anywhere in the repository (epic Found).
- Isolation `Container` is today a bubblewrap-confined exec in an empty substrate workspace: no
  image, no root filesystem, no OCI runtime
  (`product/cloud/crates/weft-platform/src/local/substrate.rs:1-10`, `:247-300`). The node proves
  the namespaces and cgroup of `Container` from the daemon's facts (`:383-437`).
- The `workloads` port serves isolation `None` only
  (`product/cloud/crates/weft-platform/src/local/workloads.rs:425-428`); its trait is
  `start`, `stop`, `restart`, `observe`, `processes`, `signal`
  (`product/cloud/crates/weft-platform/src/node.rs:854-920`).
- `b10x-substrate-sdk` at 1a10a30 has no image, OCI or root filesystem call (epic Found).

## Outcome

Whatever the choice, the story builds two adapters of the chosen runtime: the `images` adapter of
kind `Image` (`story:ports-node-images-local` builds the port and kind `Snippet` only) and the
`workloads` adapter of isolation `Container` (`story:node-workloads-by-isolation`).

The `images` adapter of kind `Image`:

- prepares an OCI image by digest from the bytes of its artifact in the `objects` port, checks the
  digest on the node, and answers a root reference; `DigestMismatch`, `NotFound` and
  `Unavailable` otherwise, and `KindNotServed` for any other kind;
- holds a prepared digest until the node is gone (no release: `story:container-image-on-node-spec`).

The `workloads` adapter of isolation `Container`:

1. runs an image by digest in its own writable root filesystem over the root reference the
   `images` adapter answered for that digest (`story:node-image-records`), in its own namespaces (user, mount,
   pid, ipc, uts, network) and its own cgroup with the spec's limits;
2. stops it with the spec's stop rule (signal, grace, then a kill of its cgroup) and removes
   its writable root;
3. reports its state as `WorkloadState` (`starting`, `running`, `exited` with its exit,
   `failed` with the reason, `stopped`, `unknown`), and the process ids of its tree for the port
   observation;
4. refuses a start whose digest is not present on the node, before anything runs, with a refusal
   that names the digest; it never pulls an image or starts one by tag.

The node reports `Container` in its isolation facts only while this adapter is connected and
proves the same facts as `substrate.rs:383-437` does today.

## Domain relations

- `weft.workloads.Instance` -> `weft.artifacts.Artifact`, many-to-one, references — inferable:
  `ess/4-applications/workloads.yaml`, entity `weft.workloads.Instance`, relation `artifact`.
- `weft.node.NodeImage` -> `weft.infrastructure.Node`: as declared by
  `story:container-image-on-node-spec`.

## Scope

- `product/cloud/crates/weft-platform/src/local/` (inferred: the adapter in a file of its own)
- `product/cloud/crates/weft-agent/src/main.rs` (cited: the adapter wired beside the host one)
- `product/cloud/crates/weft-testkit/tests/` (inferred)
- `tools/slow.d/` (inferred: the real-runtime hook)

## Tests stay fast

The test step drives the adapter against a stub of the runtime's operations (create, start,
state, kill, delete; the OCI runtime spec's `runtime.md`, or the operations of the runtime
chosen), as the host-process adapter is tested against a fake server
(`tools/slow.d/40-host-processes.sh:1-4`). The run on a real runtime is one hook of the `slow`
lane: one image, built once per run and cached under `target/` by its digest, one container per
check.

## Acceptance

1. A test against the stub: a start of a spec naming present digest D with `cpu_millis` 500 and
   `memory_mib` 64 asks the stub for the namespaces user, mount, pid, ipc, uts and network and a
   cgroup with those limits, and ends `running`; `processes` answers the pids the stub reports; the
   stub's exit 3 reads `exited` with code 3; a failed create reads `failed` with the stub's
   reason; a stop reads `stopped` with `WithinGrace`, the stub got create, start, kill and delete
   in that order, and the writable root of the run no longer exists.
2. A test against the stub: a start naming a digest the node does not hold is refused naming the
   digest, and the stub got no call; the `images` adapter answers `DigestMismatch` for an artifact
   whose bytes differ from its digest and `KindNotServed` for kind `Snippet`.
3. A test of the agent's facts: with the `Container` adapter connected,
   `RecordNodeObservation` lists `Container` in `isolation_facts.levels`; with the stub runtime
   unreachable at start-up, it does not.
4. `task slow` runs the hook of the real runtime: the `images` adapter prepares the cached image
   from the `objects` port; a container of it reads `running`; inside it each of
   `/proc/self/ns/{user,mnt,pid,ipc,uts,net}` differs from the host's; its cgroup's `memory.max`
   equals the spec's limit; a stop reads `stopped` and removes its writable root; the hook prints
   `container-runtime: ok`.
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
