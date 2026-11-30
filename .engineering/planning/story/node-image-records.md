---
format: aep.planning-md/3
id: story:node-image-records
kind: story
status: implemented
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
- confidence: cited
  path: product/cloud/crates/weft-impl/src/behaviours
- confidence: cited
  path: product/cloud/crates/weft-platform/src/node.rs
- confidence: cited
  path: product/cloud/crates/weft-testkit/tests
revision: 12
transitions:
- {from: "draft", to: "proposed", at: "2026-11-30T10:41:19Z", actor: "human:operator", revision: 10}
- {from: "proposed", to: "active", at: "2026-11-30T10:41:19Z", actor: "human:operator", revision: 11, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-30T13:10:40Z", actor: "human:operator", revision: 12, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Epic

Decomposes `epic:container-runtime`, outcome item 1: an instance of package kind `Image` starts only
from an image present on its node. Records the noun of `story:container-image-on-node-spec` on the
node around the `images` port call that `story:ports-node-images-local` builds. Holds whatever
runtime adapter serves kind `Image`: a runtime that keeps its own image store is the adapter of the
`images` port, not a second path. Waits on no cloudspec change.

## Found

Lines of `product/cloud/crates/` are those of the branch of `story:ports-node-images-local`
(commit 49806d1a, main with the `objects` and `images` ports), which this story builds on.

- On main the agent sends `RecordArtifactVerified` with the instance's own digest and fetches and
  checks nothing; `story:ports-node-images-local` replaced that. On its branch the follower calls
  `prepare` for each `Scheduled` instance before it verifies it
  (`weft-agent/src/follow.rs:448`, `fn prepare` at `:753`): `DigestMismatch` and `KindNotServed`
  are sent as `RecordArtifactRejected`, and `NotFound` and `Unavailable` leave the instance
  `Scheduled` for the next pass (`:11-17`). This story does not build that again.
- The follower reads the package kind of an instance's workload from its run row
  (`weft-agent/src/follow.rs:1205`, `is_image`) and puts the digest on the spec as
  `WorkloadSpec::image` (`:1184-1186`; the field at `weft-platform/src/node.rs:656`). The spec has
  no root reference (`WorkloadSpec` at `node.rs:645`). The `images` trait answers a `RootRef`
  (`node.rs:944`) from `prepare` and `Option<RootRef>` from `observe` (`:1007`, `:1033`).
- The commands and the view of `weft.node.NodeImage` are in `ess/` (`ess/5-runtime/node.yaml`:
  entity `:189`, `PrepareImage` `:809`, `RecordImagePresent` `:852`, `RecordImageFailed` `:881`
  with `reason` of `weft.node.ImageFailure` `:39-45`, `ImagesOfNode` `:1003-1013`), from
  `story:container-image-on-node-spec`. weft records no image on a node yet.
- `RecordImagePresent` and `RecordImageFailed` are generated whole: the generated code says
  "every outcome is one the specification fully determines" for both
  (`target/generated/crates/weft-types/src/behaviour.rs:8038`, `:7949`). `PrepareImage` is not: its
  generated form hands the command to `PrepareImageBehavior` of the ports (`:7943-7947`), because
  of its `already-present` check across rows (`ess/5-runtime/node.yaml:828-837`). No
  `prepare_image.rs` is in `product/cloud/crates/weft-impl/src/behaviours/`; `restart_process.rs`
  there is the form for a hand-written `weft.node` behaviour.
- The agent sends its `weft.node` records through the `NodeRecords` port
  (`weft-agent/src/records.rs:1-10`); a follower given none (`follow.rs:288`, `UNKEPT`) has each
  record refused and logged, and runs either way (`records.rs:8-10`).

## Outcome

For an assigned instance of package kind `Image`, the agent wraps the `prepare` call of
`story:ports-node-images-local` with `weft.node.NodeImage` records:

1. `weft.node.PrepareImage` for the instance's digest before `prepare` (the row reads
   `Preparing`). Where `ImagesOfNode` of the node already holds a `Preparing` row of the digest,
   the agent reuses that row and sends no second `PrepareImage`.
2. On success, `weft.node.RecordImagePresent` for the row before `RecordArtifactVerified`, and the
   root reference `prepare` answered goes on the spec of each start as the new field
   `WorkloadSpec::root` (`Option<RootRef>`, `weft-platform/src/node.rs`), beside `image`.
3. On `DigestMismatch` or `KindNotServed`, `weft.node.RecordImageFailed` with that reason, beside
   the `RecordArtifactRejected` that `ports-node-images-local` sends. On `NotFound` or
   `Unavailable` the agent sends no `RecordImageFailed`: the instance stays `Scheduled`, the row
   stays `Preparing`, and the next pass prepares again on that row, so retries add no row.
4. A second instance of a digest the node holds `Present` gets `ImageAlreadyPresent` from
   `PrepareImage` (outcome `already-present`); the agent reads that as present, calls no
   `prepare`, takes the root reference from `observe(D)`, and sends `RecordArtifactVerified`.
5. `weft.node.ImagesOfNode` of the node shows each row in the state it reached.

Only `PrepareImage` needs a hand-written behaviour (`prepare_image.rs`, the `already-present`
check); `RecordImagePresent` and `RecordImageFailed` run as generated.

A follower given no records port prepares and verifies as it does on the branch of
`ports-node-images-local` (each record refused and logged, `records.rs:8-10`), so the three tests
of `product/cloud/crates/weft-testkit/tests/images.rs` stay green unchanged. The new tests give
the follower the control host's records.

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
- `product/cloud/crates/weft-impl/src/behaviours/` (cited: `prepare_image.rs` only)
- `product/cloud/crates/weft-platform/src/node.rs` (cited: the field `root` on `WorkloadSpec`)
- `product/cloud/crates/weft-testkit/tests/` (cited: `node_images.rs` and its `mod` line in
  `main.rs`)

## Preconditions

- No item waits on `dependency-blocker:ess-witness-row-guard`. It withholds only the
  `not-own-node` scenarios of `RecordImagePresent` and `RecordImageFailed` that
  `tools/synth-domain.sh node` would list; the gate synthesizes the code of the whole system, and
  these tests drive the agent on its own node only. It carries no `blocks` edge to this story.
- If `already-present` is ever dropped from `PrepareImage` to clear that blocker, item 3 changes
  and this story is drafted again.

## Acceptance

Each test runs the follower with the control host's records and a fake `images` port that records
every call, serves kind `Image`, and reads the instance's row from the control host inside
`prepare` (as `FakeImages` does at `product/cloud/crates/weft-testkit/tests/images.rs:111-118`).
The tests are the module `node_images` (`product/cloud/crates/weft-testkit/tests/node_images.rs`,
wired in `tests/main.rs`): `cargo nextest run -p weft-testkit -E 'test(node_images::)'` lists and
passes exactly three tests, `prepares_and_records_present`, `records_failed_on_digest_mismatch`
and `prepares_a_shared_digest_once`. With the work undone it lists none.

1. `prepares_and_records_present`: the fake answers root reference R for digest D.
   - The instance of D reads `Starting`, and `weft.node.ImagesOfNode` lists D `Present`.
   - The one start the fake `workloads` adapter got has a spec with `root == R` and
     `image == D`.
   - The order is PrepareImage, the port's `prepare`, RecordImagePresent, RecordArtifactVerified:
     inside `prepare` the fake reads `ImagesOfNode` with a `Preparing` row of D and the instance
     `Scheduled`; the commands the agent sent have `RecordImagePresent` for D before
     `RecordArtifactVerified` for the instance.
2. `records_failed_on_digest_mismatch`:
   - The fake answers `DigestMismatch` for D: `ImagesOfNode` lists D `Failed` with reason
     `DigestMismatch`, the agent sent `RecordImageFailed` for D and `RecordArtifactRejected` for
     the instance, and the fake `workloads` adapter got no start.
   - A second instance of digest E whose `prepare` the fake answers `NotFound` for two passes:
     after them `ImagesOfNode` holds exactly one row of E, `Preparing`, the instance reads
     `Scheduled`, and the agent sent no `RecordImageFailed` for E.
3. `prepares_a_shared_digest_once`: two instances of one digest D on one node, the fake answering
   `prepare(D)` and `observe(D)` with R. Both instances read `Starting`; both starts of the fake
   `workloads` adapter carry `root == R`; the fake got exactly one `prepare` of D; the second
   instance's `PrepareImage` answered `ImageAlreadyPresent`.
4. The gate exits 0 with items 1 to 3 in the run: `slot --tokens 7 --timeout 30m sh -c 'export TEST_STEP_THREADS=6; tools/test-setup.d/10-generated.sh && task check'`.

## Rules for this work

- Builds and tests run through `slot`: `cargo` is shimmed; anything else that compiles or tests
  carries the `slot` prefix. A script that only measures, probes or waits runs without it.
- No test runs over 60 s (nextest kills it); the test step ends within 120 s. A test over 5 s is
  named with its time in the report.
- A pool job is killed after 10 minutes unless it names its time with `slot --timeout` (at most
  30m; `SLOT_TIMEOUT=30m cargo ...` for a shimmed call).
- No Python in anything committed: Rust or POSIX sh.
- The test step makes no request that leaves the host.
