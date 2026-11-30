---
format: aep.planning-md/3
id: story:ports-node-images-local
kind: story
status: implemented
title: 'The `images` port: artifact bytes to a root filesystem'
relations:
- decomposes: epic:platform-ports
- serves: vision:weft
- depends_on: story:ports-cloud-objects-local
- decomposes: epic:container-runtime
- depends_on: story:node-workloads-by-isolation
scope:
- confidence: cited
  path: product/cloud/crates/weft-agent/src/follow.rs
- confidence: cited
  path: product/cloud/crates/weft-impl/src/behaviours
- confidence: inferred
  path: product/cloud/crates/weft-platform/src/local
- confidence: cited
  path: product/cloud/crates/weft-platform/src/local/substrate.rs
- confidence: cited
  path: product/cloud/crates/weft-platform/src/node.rs
- confidence: inferred
  path: product/cloud/crates/weft-platform/tests
- confidence: inferred
  path: product/cloud/crates/weft-testkit/tests
revision: 14
transitions:
- {from: "draft", to: "proposed", at: "2026-11-30T10:10:30Z", actor: "human:operator", revision: 12}
- {from: "proposed", to: "active", at: "2026-11-30T10:10:31Z", actor: "human:operator", revision: 13, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-30T11:51:29Z", actor: "human:operator", revision: 14, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Epic

Decomposes `epic:platform-ports`, epic scope "other ports designed, not built". Design:
`cloudspec@2ed72c2:docs/platform-ports.md` § 5 N6 (`images`), § 8, § 10 gap 5. Depends on
`story:ports-cloud-objects-local` (the bytes come from the `objects` port) and lands after
`story:node-workloads-by-isolation` (both change the agent and `node.rs`).

Decomposes `epic:container-runtime` too, outcome item 1: this story builds the port, its trait,
the agent's call of it and kind `Snippet`. Kind `Image` is the `images` adapter that
`story:container-runtime-adapter` builds; this story serves no `Image`.

A root filesystem made by substrate waits on substrate gap 5. Kind `Snippet` needs none: a snippet
runs in an empty workspace (`product/cloud/crates/weft-platform/src/local/substrate.rs:5-10`), so
this story does not wait on gap 5.

## Context

- Operations: `prepare(digest, kind) -> root ref` (bytes from C5 `objects`, digest checked on the
  node), `release(root ref)`, `observe(digest)`. Kinds: the package kinds of
  `weft.artifacts.ArtifactKind` (`ess/cloud/4-resources/artifacts.yaml:15-45`); an adapter names
  the kinds it serves. This story serves kind `Snippet` only (design § 8).
- Refusals: `DigestMismatch`, `KindNotServed`, `NotFound`, `Unavailable`. Keyed by digest.
- Today the follower sends `RecordArtifactVerified` for a `Scheduled` instance with no prepare
  (`product/cloud/crates/weft-agent/src/follow.rs:412-414`, `fn verify` at `:700-708`; the module
  says so at `:11-13`).
- On success the agent sends `weft.workloads.RecordArtifactVerified`
  (`ess/4-applications/workloads.yaml:850-893`, `Scheduled` -> `Starting`). Both refusals
  `DigestMismatch` and `KindNotServed` go through `weft.workloads.RecordArtifactRejected`
  (`:896-926`): its input `reason` is a `String` (`:902`), and outcome `rejected` moves the
  instance `Scheduled` -> `Failed` with `failure_reason` set to it (`:915`). The agent writes the
  refusal's name into `reason`.
- No behaviour of `RecordArtifactRejected` exists yet: `product/cloud/crates/weft-impl/src/behaviours/`
  holds `record_artifact_verified.rs` and nothing for the rejection, and no code of
  `weft-agent` sends it. This story adds both.
- Ownership: cloudspec, a new repository being created, will later own the port definitions; weft
  keeps the wiring of the adapters.

## Domain relations

- `weft.workloads.Instance` -> `weft.artifacts.Artifact`, many-to-one, references — inferable:
  `ess/4-applications/workloads.yaml:71`, entity `weft.workloads.Instance`, relation `artifact`
  (`:230-234`).

## Scope

- `product/cloud/crates/weft-platform/src/node.rs` (cited: the trait)
- `product/cloud/crates/weft-platform/src/local/substrate.rs` (cited)
- `product/cloud/crates/weft-platform/src/local/` (inferred: the adapter of kind `Snippet`)
- `product/cloud/crates/weft-agent/src/follow.rs` (cited: the agent prepares before
  `RecordArtifactVerified`)
- `product/cloud/crates/weft-impl/src/behaviours/` (cited: the behaviour of
  `RecordArtifactRejected`)
- `product/cloud/crates/weft-testkit/tests/` (inferred)
- `product/cloud/crates/weft-platform/tests/` (inferred: the test of the `local` adapter)

## Acceptance

Items 1 to 3 run the follower against a control host with a fake `images` port that records every
call and serves kind `Snippet` only, over an instance of digest D whose run row (view
`weft.workloads.NodeInstanceRuns`, `ess/4-applications/workloads.yaml:2106`) names
`package_kind` `Snippet` unless the item says otherwise.

1. `cargo nextest run -p weft-testkit -E 'test(follower_prepares_before_artifact_verified)'` exits
   0 and runs one test: the fake port got exactly one `prepare` of D; inside that `prepare` the
   fake reads the instance's row and it reads `Scheduled`; and afterwards the instance reads
   `Starting`. Red today: the follower sends `RecordArtifactVerified` with no prepare
   (`follow.rs:412-414`).
2. `cargo nextest run -p weft-testkit -E 'test(follower_rejects_a_digest_mismatch)'` exits 0 and
   runs one test: the fake port answers `DigestMismatch` for D; the instance reads `Failed` with
   `failure_reason` containing `DigestMismatch`, and the agent sent no `RecordArtifactVerified`
   for it.
3. `cargo nextest run -p weft-testkit -E 'test(follower_rejects_a_kind_not_served)'` exits 0 and
   runs one test: the instance's run row names `package_kind` `Image` (an `Instance` has no kind
   field; the follower reads the run row's, `follow.rs:1099-1101`, field at
   `workloads.yaml:2115-2117`), and the fake port answers `KindNotServed`; the instance reads
   `Failed` with `failure_reason` containing `KindNotServed`, and the agent sent no
   `RecordArtifactVerified` for it.
4. `cargo nextest run -p weft-platform -E 'test(local_images_prepare_checks_the_digest)'` exits 0
   and runs one test: the `local` `images` adapter, given bytes in the `local` `objects` port
   (`story:ports-cloud-objects-local`) whose sha256 is not D, answers `DigestMismatch` for
   `prepare(D, Snippet)`; with bytes whose sha256 is D, `prepare` answers a root reference.
5. The gate exits 0 with items 1 to 4 in the run: `slot --tokens 7 --timeout 30m sh -c 'export TEST_STEP_THREADS=6; tools/test-setup.d/10-generated.sh && task check'`.

## Rules for this work

- Builds and tests run through `slot`: `cargo` is shimmed; anything else that compiles or tests
  carries the `slot` prefix (`slot task check`). A script that only measures, probes or waits runs
  without it.
- No test runs over 60 s (nextest kills it); the test step ends within 120 s. A test over 5 s is
  named with its time in the report.
- A pool job is killed after 10 minutes unless it names its time with `slot --timeout` (at most
  30m; `SLOT_TIMEOUT=30m cargo ...` for a shimmed call).
- No Python in anything committed: Rust or POSIX sh.
- The test step makes no request that leaves the host; no test starts a `substrate-daemon` of its
  own except where this story says so (design § 12.6).
