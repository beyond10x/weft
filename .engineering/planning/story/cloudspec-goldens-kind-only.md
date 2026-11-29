---
format: aep.planning-md/3
id: story:cloudspec-goldens-kind-only
kind: story
status: implemented
title: 'cloudspec goldens at 84663ec (architecture/2): weft reads parts by kind only'
relations:
- serves: vision:weft
scope:
- confidence: cited
  path: product/cloud/crates/weft-bin/src/cloudspec_apply.rs
- confidence: cited
  path: product/cloud/crates/weft-cloudspec/
- confidence: cited
  path: product/cloud/crates/weft-testkit/
- confidence: cited
  path: tests/fixtures/cloudspec/
revision: 5
transitions:
- {from: "draft", to: "proposed", at: "2026-11-29T00:50:47Z", actor: "human:operator", revision: 3}
- {from: "proposed", to: "active", at: "2026-11-29T00:50:48Z", actor: "human:operator", revision: 4, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-29T01:31:11Z", actor: "human:operator", revision: 5, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Found

cloudspec main 84663ec (cloudspec#43) is `cloudspec-architecture/2`: every part names one `kind`
and no `block`; endpoints are `kind: endpoint` with `visibility: public | internal | node_address`;
actor kinds are `human` and `remote_agent`. All five weft goldens changed:

- snippet cce9243d7595e1aa31adb9d5a99315aaf9aa1f19fedbc962f59649c24c3fe33f
- process 040ac92b744ba15587e10ba9eb0891b7dc76e358747427ec3654a433e80d632a
- workstation 6450fb9f88afbb5206c8f8facef5b8f1af7df29f444916e69812efe3970efac8
- host-daemon 79e3bb1fb4f70ff01c9495a4307a083aa1d1f24905460128d615867a61f3f4ed
- workload-config d80e02da85d8c2919e03e0c590d4eeb79cf06d8086c627a3dc8c808de8bcde87

weft main d73913b reads both forms (story cloudspec-parts-by-kind): block when present, else kind.

## Outcome

1. `tests/fixtures/cloudspec/goldens.lock` names cloudspec 84663ec and the five digests; the goldens
   are the files of that commit, and every golden test applies them with the same workloads,
   placements, links and border as before, or names each difference.
2. weft tells a workload part and the scope part by `kind` only; the `block` branch of
   `weft-cloudspec` (`block_of`) and test builders that write `block` are removed.
3. A part that still names `block` is handled as cloudspec /2 says (refused by cloudspec; weft
   reads only `kind`), with a test.

## Scope

`tests/fixtures/cloudspec/`, `product/cloud/crates/weft-cloudspec/`,
`product/cloud/crates/weft-bin/src/cloudspec_apply.rs`, `product/cloud/crates/weft-testkit/`.

## Acceptance

1. The golden tests fail with the new lock and the 08fb5d0 files, and pass with the 84663ec files.
2. `slot --timeout 30m sh -c 'tools/test-setup.d/10-generated.sh && task check'` exits 0;
   `tools/slow.d/30-cloudspec-goldens.sh` exits 0 against 84663ec.
