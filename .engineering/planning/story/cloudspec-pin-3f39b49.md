---
format: aep.planning-md/3
id: story:cloudspec-pin-3f39b49
kind: story
status: implemented
title: 'weft vendors cloudspec''s blocks at 3f39b49: group and storage outcomes weft asked for'
relations:
- decomposes: epic:cloud-blocks
- serves: vision:weft
- depends_on: story:cloudspec-pin-7cc0c24
scope:
- confidence: cited
  path: Taskfile.yml
- confidence: cited
  path: docs/
- confidence: cited
  path: ess/
- confidence: cited
  path: product/cloud/crates/
- confidence: cited
  path: quality/spec-diff-acknowledgements.json
- confidence: cited
  path: tests/fixtures/
- confidence: cited
  path: website/docs/
revision: 11
transitions:
- {from: "draft", to: "proposed", at: "2026-11-29T15:35:51Z", actor: "human:operator", revision: 9}
- {from: "proposed", to: "active", at: "2026-11-29T15:35:51Z", actor: "human:operator", revision: 10, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-29T17:12:10Z", actor: "human:operator", revision: 11, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Found

cloudspec main 3f39b49 (cloudspec#61) closes the eight gaps weft sent from its group and storage
behaviours (weft#69):
- RemoveGroup and AddToBorder check formation membership on the row; no-such-group and
  no-such-component are removed.
- CreateGroup refuses a parent that is not a group of the formation or its scope
  (GroupParentNotAdmitted) or names the group itself; RemoveGroup refuses holds-groups
  (GroupHoldsGroups).
- ControlPlane may run ReportBucketProvisioned and the new ReportBucketObjects.
- Volume, Filesystem and Bucket have a cancel transition Provisioning -> Deleted taken by the same
  delete command; a late report is refused deleted-before-report (UnitDeleted).
- Binding has Optional filesystem_id and bucket_id copied from the claim by BindClaim; the deletes
  refuse held-by-a-binding.
- Bucket.object_count is Optional (0 at provisioned, then from ReportBucketObjects); DeleteBucket
  of an Available bucket with no count is refused count-unknown (BucketCountUnknown).
- CreateBucket refuses name-not-admitted (empty, over 63, outside [a-z0-9.-]).

## Outcome

1. `task vendor-update REV=3f39b49557778fb1f566f6e2af0951877b5fcfd0` has run and the lock check
   passes; generated code, goldens and acknowledgements follow.
2. create_group, remove_group, add_to_border, create_bucket and the three deletes follow the new
   outcomes; ReportBucketObjects has a behaviour if the generator gives it none.
3. The state of the local weft opens with the new build (cloudspec's check:state holds old rows).

## Scope

`ess/`, `product/cloud/crates/`, `tests/fixtures/`, `quality/spec-diff-acknowledgements.json`,
`Taskfile.yml`, `docs/`, `website/docs/`.

## Acceptance

1. The lock check exits 0.
2. A test per new refusal: GroupParentNotAdmitted, GroupHoldsGroups, the cancel of a Provisioning
   unit, held-by-a-binding, count-unknown, name-not-admitted.
3. `slot --timeout 30m sh -c 'tools/test-setup.d/10-generated.sh && task check'` exits 0.
