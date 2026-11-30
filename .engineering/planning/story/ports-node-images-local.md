---
format: aep.planning-md/3
id: story:ports-node-images-local
kind: story
status: draft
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
- confidence: inferred
  path: product/cloud/crates/weft-platform/src/local
- confidence: cited
  path: product/cloud/crates/weft-platform/src/local/substrate.rs
- confidence: cited
  path: product/cloud/crates/weft-platform/src/node.rs
- confidence: inferred
  path: product/cloud/crates/weft-testkit/tests
revision: 7
---
## Epic

Decomposes `epic:platform-ports`, epic scope "other ports designed, not built". Design:
`cloudspec@2ed72c2:docs/platform-ports.md` § 5 N6 (`images`), § 8, § 10 gap 5. Depends on
`story:ports-cloud-objects-local` (the bytes come from the `objects` port) and lands after
`story:node-workloads-by-isolation` (both change the agent and `node.rs`).

Decomposes `epic:container-runtime` too, outcome item 1: this story builds the port, its trait,
the agent's call of it and kind `Snippet`. Kind `Image` is the `images` adapter that
`story:container-runtime-adapter` builds with the chosen runtime; this story serves no `Image`.

A root filesystem made by substrate waits on substrate gap 5. Kind `Snippet` needs none: a snippet
runs in an empty workspace (`product/cloud/crates/weft-platform/src/local/substrate.rs:5-10`), so
this story does not wait on gap 5.

## Context

- Operations: `prepare(digest, kind) -> root ref` (bytes from C5 `objects`, digest checked on the
  node), `release(root ref)`, `observe(digest)`. Kinds: the package kinds of
  `weft.artifacts.ArtifactKind` (`ess/cloud/4-resources/artifacts.yaml:15-45`); an adapter names
  the kinds it serves. This story serves kind `Snippet` only (design § 8).
- Refusals: `DigestMismatch` (recorded as `workloads.RecordArtifactRejected`), `KindNotServed`,
  `NotFound`, `Unavailable`. Keyed by digest.
- Serves: `workloads.RecordArtifactVerified` (`ess/4-applications/workloads.yaml:850-893`).
- Ownership: cloudspec, a new repository being created, will later own the port definitions; weft
  keeps the wiring of the adapters.

## Domain relations

- `weft.workloads.Instance` -> `weft.artifacts.Artifact`, many-to-one, references — inferable:
  `ess/4-applications/workloads.yaml`, entity `weft.workloads.Instance`, relation `artifact`.

## Scope

- `product/cloud/crates/weft-platform/src/node.rs` (cited: the trait)
- `product/cloud/crates/weft-platform/src/local/substrate.rs` (cited)
- `product/cloud/crates/weft-platform/src/local/` (inferred: the adapter of kind `Snippet`)
- `product/cloud/crates/weft-agent/src/follow.rs` (cited: the agent prepares before
  `RecordArtifactVerified`)
- `product/cloud/crates/weft-testkit/tests/` (inferred)

## Acceptance

1. A test puts a `Snippet` artifact in the `objects` port and assigns its instance: `prepare`
   answers a root reference, `observe` reads the digest present, and the instance reads
   `Starting`.
2. A test whose `Snippet` bytes differ from their digest: the instance is recorded with
   `RecordArtifactRejected` (`DigestMismatch`) and never moves `Scheduled` -> `Starting`.
3. A test that prepares kind `Image` with no `Image` adapter reads `KindNotServed`, and the
   instance fails without starting.
4. The gate: `slot --tokens 7 --timeout 30m sh -c 'export TEST_STEP_THREADS=6; tools/test-setup.d/10-generated.sh && task check'` exits 0.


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
