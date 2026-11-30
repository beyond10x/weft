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
- confidence: cited
  path: product/cloud/crates/weft-platform/Cargo.toml
- confidence: inferred
  path: product/cloud/crates/weft-platform/src/local
- confidence: inferred
  path: product/cloud/crates/weft-platform/src/node.rs
- confidence: inferred
  path: product/cloud/crates/weft-platform/tests
- confidence: inferred
  path: product/cloud/crates/weft-testkit/tests
- confidence: inferred
  path: tools/slow.d
revision: 9
---
## Epic

Decomposes `epic:container-runtime`, outcome item 1 and Order 2: the one story that builds a
container runtime on the node.

**The runtime is decided.** `decision-blocker:container-runtime-choice` is cleared: substrate
unpacks the OCI image by digest and runs it rootless under its own confinement (crun or
bubblewrap, a single-uid mapping). Evidence: `aep plan artifact explain
decision-blocker:container-runtime-choice` shows the move `open -> cleared` at
2026-11-30T07:07:01Z on an approval from the operator (D5 = A). weft reaches the runtime only
through substrate's SDK; it runs no OCI runtime of its own.

**It waits on substrate**: `dependency-blocker:substrate-oci-image-run`. `b10x-substrate-sdk` at
1a10a30 (`product/cloud/crates/weft-platform/Cargo.toml:24`) has no image or root-filesystem call.
substrate's epic `oci-image-runs-rootless-on-the-host-driver` plans them (planning branch, not
merged). This story is implemented against the substrate release that clears the blocker.

## Found

- Isolation `Container` is today a bubblewrap-confined exec in an empty substrate workspace: no
  image, no root filesystem, no OCI runtime
  (`product/cloud/crates/weft-platform/src/local/substrate.rs:1-10`, `:247-338`). The node proves
  the namespaces and cgroup of `Container` from the daemon's facts (`:369-409`, `container()` at
  `:411-434`).
- The `workloads` port serves isolation `None` only and refuses a spec that names an image
  (`product/cloud/crates/weft-platform/src/local/workloads.rs:425-428`); its trait is
  `start`, `stop`, `restart`, `observe`, `processes`, `signal`
  (`product/cloud/crates/weft-platform/src/node.rs:866-932`). A spec names its image by artifact
  digest (`WorkloadSpec::image`, `node.rs:650-654`).
- The host-process adapter is tested against a stand-in of substrate's routes, so the test step
  starts no daemon (`product/cloud/crates/weft-platform/tests/fake_processes.rs:1-5`,
  `tools/slow.d/40-host-processes.sh:1-4`).

## Outcome

The story builds two adapters over substrate's SDK: the `images` adapter of kind `Image`
(`story:ports-node-images-local` builds the port and kind `Snippet` only) and the `workloads`
adapter of isolation `Container` (`story:node-workloads-by-isolation`).

The `images` adapter of kind `Image`:

- reads the image's bytes from its artifact in the `objects` port, checks the digest on the node,
  hands the blobs to substrate by digest (substrate story `oci-image-received-as-blobs-by-digest`)
  and answers a root reference; `DigestMismatch`, `NotFound` and `Unavailable` otherwise, and
  `KindNotServed` for any other kind;
- holds a prepared digest until the node is gone (no release: `story:container-image-on-node-spec`).

The `workloads` adapter of isolation `Container`:

1. runs an image by digest through substrate's workload routes (`sdk-drives-workload-routes`),
   with the image's config (`oci-workload-takes-the-image-config`), rootless under a single-uid
   mapping, in its own namespaces and cgroup with the spec's limits, writing only to a private top
   that is removed at its end (`oci-run-writes-to-a-private-top-removed-at-its-end`);
2. stops it with the spec's stop rule (signal, grace, then a kill of its cgroup);
3. reports its state as `WorkloadState` (`starting`, `running`, `exited` with its exit,
   `failed` with the reason, `stopped`, `unknown`), and the process ids of its tree for the port
   observation;
4. refuses a start whose digest is not present on the node, before anything runs, with a refusal
   that names the digest; it never pulls an image or starts one by tag. "Present" is read from the
   spec, not from a view: the adapter starts only a spec that carries a root reference for its
   image digest, and `story:node-image-records` puts that reference on the `WorkloadSpec` only
   after the `images` port prepared the digest and `RecordImagePresent` was sent (its Outcome, the
   root reference handed to the `workloads` adapter; its scope, the root reference on the spec in
   `node.rs`). The adapter reads no `weft.node.ImagesOfNode`; that is why this story depends on
   `story:node-image-records`.

The node reports `Container` in its isolation facts only while this adapter is connected and the
daemon proves a rootless OCI run (`machine-proves-a-rootless-oci-run`), as `container()` proves the
exec floor today.

Secrets at a file path and ports reached only by allowed runs (`per-run-secret-value-at-a-file-path`,
`a-port-reached-only-by-the-runs-it-allows`) are part of the release the blocker waits on and are
not wired by this story.

## Domain relations

- `weft.workloads.Instance` -> `weft.artifacts.Artifact`, many-to-one, references — declared:
  `ess/4-applications/workloads.yaml:71`, entity `weft.workloads.Instance`, relation `artifact`
  (`:230-234`).
- `weft.node.NodeImage` -> `weft.infrastructure.Node`: declared (`ess/5-runtime/node.yaml:217-221`,
  relation `node`).

## Scope

- `product/cloud/crates/weft-platform/src/local/` (inferred: the adapters in a file of their own)
- `product/cloud/crates/weft-platform/Cargo.toml` (cited: the SDK pin moves to the release)
- `product/cloud/crates/weft-agent/src/main.rs` (cited: the adapter wired beside the host one)
- `product/cloud/crates/weft-platform/tests/` (inferred: the stand-in of the daemon's routes)
- `product/cloud/crates/weft-testkit/tests/` (inferred)
- `tools/slow.d/` (inferred: the real-runtime hook)

## Tests stay fast

The test step drives both adapters against a stand-in of the substrate daemon's image and workload
routes of the pinned release, as the host-process adapter is tested against `fake_processes.rs`.
The run on a real `substrate-daemon` is one hook of the `slow` lane: one image, built once per run
and cached under `target/` by its digest, one container per check.

## Acceptance

1. A test against the stand-in: a start of a spec naming digest D with the root reference the
   `images` adapter answered for D, `cpu_millis` 500
   and `memory_mib` 64 sends one workload request that names D, no tag, and those limits, and ends
   `running`; `processes` answers the pids the stand-in reports; the stand-in's exit 3 reads
   `exited` with code 3; a refused start reads `failed` with the stand-in's reason; a stop reads
   `stopped` with `WithinGrace`.
2. A test against the stand-in: a start of a spec naming digest D with no root reference (D not
   present: `story:node-image-records` put none on the spec) is refused naming
   the digest, and the stand-in got no request; the `images` adapter answers `DigestMismatch` for
   an artifact whose bytes differ from its digest and sends no blob, and `KindNotServed` for kind
   `Snippet`.
3. A test of the agent's facts: with the `Container` adapter connected and the stand-in proving a
   rootless OCI run, `RecordNodeObservation` lists `Container` in `isolation_facts.levels`; with
   the stand-in unreachable at start-up, it does not.
4. `task slow` runs the hook against a real `substrate-daemon` of the release the blocker names:
   the `images` adapter prepares the cached image from the `objects` port; a container of it reads
   `running`; inside it each of `/proc/self/ns/{user,mnt,pid,ipc,uts,net}` differs from the
   host's and `/proc/self/uid_map` holds one line; its cgroup's `memory.max` equals the spec's
   limit; a stop reads `stopped` and its private top no longer exists; the hook prints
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
- The test step makes no request that leaves the host; no test starts a `substrate-daemon`.
