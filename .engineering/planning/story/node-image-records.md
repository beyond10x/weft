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
- confidence: cited
  path: product/cloud/crates/weft-agent/src/records.rs
- confidence: inferred
  path: product/cloud/crates/weft-impl/src/behaviours
- confidence: inferred
  path: product/cloud/crates/weft-platform/src/node.rs
- confidence: inferred
  path: product/cloud/crates/weft-testkit/tests
revision: 7
---
## Epic

Decomposes `epic:container-runtime`, outcome item 1: an instance of package kind `Image` starts only
from an image present on its node. Records the noun of `story:container-image-on-node-spec` on the
node around the `images` port call that `story:ports-node-images-local` builds. Holds whatever
runtime adapter serves kind `Image`: a runtime that keeps its own image store is the adapter of the
`images` port, not a second path. Waits on no cloudspec change.

## Found

- The agent records `RecordArtifactVerified` with the instance's own digest and fetches and checks
  nothing (`product/cloud/crates/weft-agent/src/follow.rs:11-13`, `:412-414`).
- `story:ports-node-images-local` builds the prepare: for each `Scheduled` instance the agent
  calls `prepare(digest, kind)` once and sends `RecordArtifactVerified` after it, and on
  `DigestMismatch` or `KindNotServed` sends `RecordArtifactRejected` instead, so the instance
  never reads `Starting`. This story does not build that again.
- The commands and the view of `weft.node.NodeImage` are in `ess/` (`ess/5-runtime/node.yaml`:
  entity `:189`, `PrepareImage` `:809`, `RecordImagePresent` `:852`, `RecordImageFailed` `:881`
  with `reason` of `weft.node.ImageFailure` `:39-45`, `ImagesOfNode` `:1003-1013`), from
  `story:container-image-on-node-spec`. weft records no image on a node yet.
- The agent reads the package kind of an instance's workload already
  (`product/cloud/crates/weft-agent/src/follow.rs:1099-1101`, `is_image`).
- No behaviour of `PrepareImage`, `RecordImagePresent` or `RecordImageFailed` is in
  `product/cloud/crates/weft-impl/src/behaviours/` yet (`restart_process.rs` there is the form for
  a `weft.node` command), and the agent sends its `weft.node` records through
  `ControlRecords` (`product/cloud/crates/weft-agent/src/records.rs:1-10`). This story adds the
  three behaviours unless `story:container-image-on-node-spec` lands them first.

## Outcome

For an assigned instance of package kind `Image`, the agent wraps the `images-local` call with
`weft.node.NodeImage` records:

1. `weft.node.PrepareImage` for the instance's digest before `prepare` (the row reads
   `Preparing`);
2. on success, `weft.node.RecordImagePresent` for the row before `RecordArtifactVerified`;
3. on a refusal of the port, `weft.node.RecordImageFailed` with the refusal as `reason`, beside the
   `RecordArtifactRejected` that `images-local` sends;
4. `weft.node.ImagesOfNode` of the node shows the row in the state it reached.

A second instance of a digest the node holds `Present` gets `ImageAlreadyPresent` from
`PrepareImage` (outcome `already-present`, `ess/5-runtime/node.yaml:828-837`); the agent reads that
as present, calls no `prepare`, and sends `RecordArtifactVerified`.

This reorders what test 1 of `story:ports-node-images-local` pins: the commands the agent sends for
one `Image` instance become `PrepareImage`, then the port's `prepare`, then `RecordImagePresent`,
then `RecordArtifactVerified`. The prepare still comes before `RecordArtifactVerified`; that test is
updated where it pins the full sequence.

The agent hands the root reference to the `workloads` adapter of the instance
(`story:node-workloads-by-isolation`); no adapter reads the objects store itself.

## Domain relations

- `weft.node.NodeImage` -> `weft.artifacts.Artifact` and -> `weft.infrastructure.Node`: declared
  (`ess/5-runtime/node.yaml:206-221`, relations `artifact` and `node`).
- `weft.workloads.Instance` -> `weft.artifacts.Artifact`, many-to-one, references — declared:
  `ess/4-applications/workloads.yaml:71`, entity `weft.workloads.Instance`, relation `artifact`
  (`:230-234`).

## Scope

- `product/cloud/crates/weft-agent/src/follow.rs` (cited)
- `product/cloud/crates/weft-agent/src/records.rs` (cited: the port the follower sends `weft.node`
  commands through)
- `product/cloud/crates/weft-impl/src/behaviours/` (inferred: the three behaviours)
- `product/cloud/crates/weft-platform/src/node.rs` (inferred: the root reference on the spec)
- `product/cloud/crates/weft-testkit/tests/` (inferred)

## Preconditions

- `dependency-blocker:ess-witness-row-guard` (open) withholds the conformance scenarios of
  `not-own-node` of `RecordImagePresent` and `RecordImageFailed` that
  `tools/synth-domain.sh node` would list. The gate of this story (item 4) does not need them:
  `tools/synth.sh` synthesizes the code of the whole system, which the commands above are already
  part of, and the tests of this story drive the agent on its own node only. So the blocker gates
  no item here and carries no `blocks` edge to this story; a node-domain synthesis that lists those
  two scenarios waits on it.

## Acceptance

Each test runs the follower against a control host with a fake `images` port that records every
call and serves kind `Image`.

1. The fake port answers present with root reference R for digest D: the instance of D reads
   `Starting`; `weft.node.ImagesOfNode` lists D `Present` on the node; in the commands the agent
   sent, `PrepareImage` for D comes before the port's `prepare` of D, and `RecordImagePresent` for
   D before `RecordArtifactVerified` for the instance; and the one start the fake `workloads`
   adapter got carries R in its spec.
2. The fake port answers `DigestMismatch` for D: `ImagesOfNode` lists D `Failed` with reason
   `DigestMismatch`, the agent sent `RecordImageFailed` for D and `RecordArtifactRejected` for the
   instance, and the fake `workloads` adapter got no start.
3. Two instances of one digest D on one node: both instances read `Starting`, and the fake port got
   exactly one `prepare` of D.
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
