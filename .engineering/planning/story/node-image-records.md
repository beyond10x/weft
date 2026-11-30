---
format: aep.planning-md/3
id: story:node-image-records
kind: story
status: draft
title: The node records each image it holds and starts an Image instance only once its digest is present
relations:
- decomposes: epic:container-runtime
- serves: vision:weft
- depends_on: story:container-image-on-node-spec
- depends_on: story:ports-node-images-local
- depends_on: story:node-workloads-by-isolation
scope:
- confidence: cited
  path: product/cloud/crates/weft-agent/src/follow.rs
- confidence: inferred
  path: product/cloud/crates/weft-platform/src/node.rs
- confidence: inferred
  path: product/cloud/crates/weft-testkit/tests
revision: 4
---
## Epic

Decomposes `epic:container-runtime`, outcome item 1: an instance of package kind `Image` starts only
from an image present on its node. Implements the noun of `story:container-image-on-node-spec` on
the node, over the `images` port of `story:ports-node-images-local`. Holds whatever runtime is
chosen: a runtime that keeps its own image store is the adapter of the `images` port, not a second
path. Waits on no cloudspec change.

## Found

- The agent records `RecordArtifactVerified` with the instance's own digest and fetches and checks
  nothing (`product/cloud/crates/weft-agent/src/follow.rs:11-13`).
- The `images` port is designed (`prepare(digest, kind) -> root ref`, `release`, `observe`) and
  not built, and its first build serves kind `Snippet` only (`story:ports-node-images-local`).
- weft records no image on a node (`story:container-image-on-node-spec`, Found).

## Outcome

1. For an assigned instance of package kind `Image`, the agent asks the `images` port to prepare
   the instance's digest, records `weft.node.NodeImage` `Preparing`, then `Present` with the root
   reference, or `Failed` with the refusal of the port.
2. Only after `Present` does the agent send `RecordArtifactVerified`; on `Failed` it sends
   `RecordArtifactRejected` with the reason, and the instance never moves `Scheduled` ->
   `Starting`.
3. A second instance of the same digest on the same node reuses the `Present` image and prepares
   nothing again.
4. The agent hands the root reference to the `workloads` adapter of the instance
   (`story:node-workloads-by-isolation`); no adapter reads the objects store itself.

## Domain relations

- `weft.node.NodeImage` -> `weft.artifacts.Artifact` and -> `weft.infrastructure.Node`: as
  declared by `story:container-image-on-node-spec` (`ess/5-runtime/node.yaml`, entity
  `weft.node.NodeImage`, relations `artifact` and `node`).
- `weft.workloads.Instance` -> `weft.artifacts.Artifact`, many-to-one, references — inferable:
  `ess/4-applications/workloads.yaml`, entity `weft.workloads.Instance`, relation `artifact`.

## Scope

- `product/cloud/crates/weft-agent/src/follow.rs` (cited)
- `product/cloud/crates/weft-platform/src/node.rs` (inferred: the root reference on the spec)
- `product/cloud/crates/weft-testkit/tests/` (inferred)

## Acceptance

1. A test with a fake `images` port that answers `Present` with root reference R for digest D:
   the instance of D reads `Starting`; `weft.node.ImagesOfNode` lists D `Present` on the node; in
   the commands the agent sent, `RecordImagePresent` for D comes before `RecordArtifactVerified`
   for the instance; and the one start the fake `workloads` adapter got carries R in its spec.
2. A test with a fake `images` port that answers `DigestMismatch`: the instance reads `Failed`
   with that reason, `ImagesOfNode` lists the digest `Failed`, the agent sent no
   `RecordArtifactVerified` for the instance, and the fake `workloads` adapter got no start.
3. A test with two instances of one digest on one node: the fake `images` port got one prepare.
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
