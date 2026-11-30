---
format: aep.planning-md/3
id: story:ports-cloud-objects-local
kind: story
status: implemented
title: 'The `objects` port: buckets and the artifact store in a directory'
relations:
- decomposes: epic:platform-ports
- serves: vision:weft
scope:
- confidence: cited
  path: product/cloud/crates/weft-bin/src/lib.rs
- confidence: cited
  path: product/cloud/crates/weft-bin/src/main.rs
- confidence: inferred
  path: product/cloud/crates/weft-controllers/src
- confidence: cited
  path: product/cloud/crates/weft-impl/src/lib.rs
- confidence: cited
  path: product/cloud/crates/weft-platform/src/cloud.rs
- confidence: cited
  path: product/cloud/crates/weft-platform/src/local
- confidence: inferred
  path: product/cloud/crates/weft-platform/tests
- confidence: cited
  path: product/cloud/crates/weft-testkit/tests
revision: 10
transitions:
- {from: "draft", to: "proposed", at: "2026-11-30T09:47:52Z", actor: "human:operator", revision: 8}
- {from: "proposed", to: "active", at: "2026-11-30T09:47:53Z", actor: "human:operator", revision: 9, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-30T11:51:28Z", actor: "human:operator", revision: 10, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Epic

Decomposes `epic:platform-ports`, epic scope "other ports designed, not built". Design:
`cloudspec@2ed72c2:docs/platform-ports.md` § 6 C5 (`objects`), § 8 (`local`: a directory under the state directory
of the control host). It reads nothing from `story:ports-spec-step-block`: the grant it needs is in
`ess/` already (below).

## Context

- Operations: `create_bucket(bucket_id)`, `delete_bucket(bucket_id)` (refused while not empty),
  `is_empty(bucket_id)`, `put(bucket_id, key, bytes)`, `get(bucket_id, key)`, `list(bucket_id,
  prefix)`. The artifact store is a bucket of weft's own, keyed by digest; an artifact `put` of an
  existing digest is a no-op that answers `Existing` (a first one answers `Stored`).
- Refusals: `NotEmpty`, `NameTaken`, `NotFound`, `QuotaExceeded`, `NotServed`, `Unavailable`.
- `weft.claims.DeleteBucket` (`ess/cloud/5-workloads/claims.yaml:1045`) answers its not-empty
  branch (`:1094-1103`, error `weft.claims.BucketNotEmpty`) from the bucket's last reported
  `object_count`, not from an object store (`:1091-1093`). The behaviour does this already
  (`product/cloud/crates/weft-impl/src/behaviours/delete_bucket.rs:59-64`), and
  `delete_bucket_reads_the_reported_object_count`
  (`product/cloud/crates/weft-testkit/tests/storage_unit_deletes.rs:849`) passes with a count sent
  by hand.
- The gap: no actor outside the tests reports a bucket. `weft.resources.ReportBucketProvisioned`
  (`ess/cloud/4-resources/resources.yaml:891`, sets `object_count` 0) and
  `weft.resources.ReportBucketObjects` (`:934`) are named only by the behaviours and by
  `storage_unit_deletes.rs`; no step of `product/cloud/crates/weft-controllers/src/` and nothing in
  `product/cloud/crates/weft-bin/src/` sends them. A bucket made by `CreateBucket` stays
  `Provisioning`, and `DeleteBucket` cancels it whatever it holds.
- The ControlPlane holds both grants (`ess/9-actors/actors.yaml:1152-1153`), and the control
  component lists both commands (`ess/components.yaml:635-636`).
- This story builds the port and its `local` adapter, hands it to the control host the way the
  `secret-store` port is handed (`--secret-store` at `product/cloud/crates/weft-bin/src/main.rs:155`
  and `:286`, `open_secret_store` at `product/cloud/crates/weft-bin/src/lib.rs:199-207`,
  `Ports::set_secret_store` at `product/cloud/crates/weft-impl/src/lib.rs:130`), and adds the
  provisioner: a step of the control host's tick that creates each `Provisioning` bucket in the
  port and sends `ReportBucketProvisioned`, sends `ReportBucketObjects` with the count `list`
  reads whenever it differs from the bucket's `object_count`, and removes a `Deleted` bucket from
  the port.
- Serves: `weft.resources.CreateBucket` (`ess/cloud/4-resources/resources.yaml:743`, recorded by
  `ReportBucketProvisioned`), `weft.claims.DeleteBucket` not-empty (through
  `ReportBucketObjects`), `weft.artifacts.RegisterArtifact`
  (`ess/cloud/4-resources/artifacts.yaml:220`), `weft.observability.ConfigureBucketSink`
  (`ess/cloud/6-platform/observability.yaml:966`), `weft.services.BackupServiceInstance`
  (`ess/cloud/8-services/services.yaml:1186`).
- Ownership: cloudspec, a new repository being created, will later own the port definitions; weft
  keeps the wiring of the adapters.

## Domain relations

- `weft.resources.Bucket` -> `weft.scope.Scope`, references, cardinality one, via `scope_id` —
  declared: `ess/cloud/4-resources/resources.yaml:224` (entity), `:243-248` (relation `scope`).
  The artifact store bucket is weft's own and no `ess/` entity.

## Scope

- `product/cloud/crates/weft-platform/src/cloud.rs` (cited: the trait beside `SecretStore`)
- `product/cloud/crates/weft-platform/src/local/` (cited: the adapter in a directory)
- `product/cloud/crates/weft-impl/src/lib.rs` (cited: the port on `Ports`)
- `product/cloud/crates/weft-bin/src/main.rs`, `product/cloud/crates/weft-bin/src/lib.rs` (cited:
  the control host opens the directory and hands the port over)
- `product/cloud/crates/weft-controllers/src/` (inferred: the provisioner step)
- `product/cloud/crates/weft-testkit/tests/` (cited: `storage_unit_deletes.rs` or a module beside
  it)
- `product/cloud/crates/weft-platform/tests/` (inferred: the artifact store test)
- Not changed: `product/cloud/crates/weft-impl/src/behaviours/delete_bucket.rs`, which already
  reads the count.

## Acceptance

1. `cargo nextest run -p weft-testkit -E 'test(delete_bucket_refuses_a_bucket_holding_an_object)'`
   exits 0 and runs one test. The test starts the control host with `--objects {dir}/objects`
   (as `product/cloud/crates/weft-testkit/tests/secret_store.rs:104` does with `--secret-store`),
   so the `local` `objects` port sits in a directory of its own: `CreateBucket` of two buckets,
   one tick, one object `put` through the port into the first, one tick; then `DeleteBucket` of
   the first answers outcome `not-empty` with error `weft.claims.BucketNotEmpty` and the bucket
   reads `Available`, and `DeleteBucket` of the second moves it `Available` -> `Deleted`. After
   one more tick, `is_empty` of the second bucket answers `NotFound`; after the first bucket's
   object is removed from the port's directory and one tick, the first bucket's `object_count`
   reads 0. Red today: nothing reports the bucket, so the first reads `Provisioning` and
   `DeleteBucket` answers `cancelled`.
2. `cargo nextest run -p weft-platform -E 'test(objects_artifact_put_twice_holds_one_object)'`
   exits 0 and runs one test: a first `put` of digest D into the artifact store answers `Stored`;
   the second `put` of the same digest answers `Existing` and leaves the object's modification
   time unchanged, `list` answers one key, and `get` of D answers those bytes.
3. The gate exits 0 with items 1 and 2 in the run: `slot --tokens 7 --timeout 30m sh -c 'export TEST_STEP_THREADS=6; tools/test-setup.d/10-generated.sh && task check'`.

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
