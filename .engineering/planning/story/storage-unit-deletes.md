---
format: aep.planning-md/3
id: story:storage-unit-deletes
kind: story
status: implemented
title: Volumes, filesystems and buckets are deleted when nothing claims them, and buckets are created
relations:
- decomposes: epic:cloud-blocks
- serves: vision:weft
scope:
- confidence: cited
  path: product/cloud/crates/weft-impl/src/behaviours/
- confidence: cited
  path: product/cloud/crates/weft-testkit/tests/
revision: 6
transitions:
- {from: "draft", to: "proposed", at: "2026-11-29T14:14:10Z", actor: "human:operator", revision: 4}
- {from: "proposed", to: "active", at: "2026-11-29T14:14:10Z", actor: "human:operator", revision: 5, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-29T15:02:04Z", actor: "human:operator", revision: 6, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Found

DeleteVolume, DeleteFilesystem and DeleteBucket (ess/cloud/5-workloads/claims.yaml:859-1025) and
CreateBucket (ess/cloud/4-resources/resources.yaml:704) answer 501: no behaviour file.
declare_claim.rs already reads Volume, Filesystem, Bucket and Claim rows with the same foreign-scope
guards and shows how an external branch is "none taken".

## Outcome

1. CreateBucket creates a Bucket, refused name-taken.
2. DeleteVolume, DeleteFilesystem and DeleteBucket move the unit to its deleted state and emit the
   spec's event; each is refused while attached, while a Claim that is not Released names it, or
   while an Active Binding names it, as the spec says. DeleteBucket's external not-empty branch is
   reported as not taken, the way declare_claim.rs reports its external branches.

## Scope

`product/cloud/crates/weft-impl/src/behaviours/`, `product/cloud/crates/weft-testkit/tests/`.

## Acceptance

1. A test creates a bucket, deletes it and reads BucketDeleted; a second create with the same name
   reads name-taken.
2. For each unit kind a test reads the refusal while a Claim names it, and the delete after the
   claim is Released.
3. `slot --timeout 30m sh -c 'tools/test-setup.d/10-generated.sh && task check'` exits 0.
