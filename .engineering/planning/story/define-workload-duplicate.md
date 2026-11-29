---
format: aep.planning-md/3
id: story:define-workload-duplicate
kind: story
status: implemented
title: A duplicate DefineWorkload is refused; a changed submission replaces the previous workloads
relations:
- decomposes: epic:model-gateway
- serves: vision:weft
scope:
- confidence: cited
  path: product/cloud/crates/weft-bin/src/cloudspec_apply.rs
- confidence: cited
  path: product/cloud/crates/weft-impl/
- confidence: cited
  path: product/cloud/crates/weft-testkit/tests/
revision: 7
transitions:
- {from: "draft", to: "proposed", at: "2026-11-29T06:30:37Z", actor: "human:operator", revision: 5}
- {from: "proposed", to: "active", at: "2026-11-29T06:30:37Z", actor: "human:operator", revision: 6, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-29T09:59:36Z", actor: "human:operator", revision: 7, decided_on: {"recorded":{"test_result":2,"approval":1}}}
---
## Found

The local run of model-gateway-host on 2026-11-29 found that the control host accepts a
`DefineWorkload` with a workload id that already exists, without refusing it. Applying the same
submission twice would therefore start a second gateway. A changed submission applied onto a
formation that already runs one defines new workloads beside the old ones, and nothing retires the
old release's workloads. `tools/local-weft.sh apply` works around the first case by not applying a
submission again when a release already runs its source hash.

## Outcome

1. DefineWorkload of an existing workload id is refused by name, per the vendored specification. If
   the specification has no refusal for it, the gap goes to cloudspec.
2. Applying a changed submission onto a formation replaces the previous release's workloads and does
   not add workloads beside them.

## Scope

`product/cloud/crates/weft-impl/`, `product/cloud/crates/weft-bin/src/cloudspec_apply.rs`,
`product/cloud/crates/weft-testkit/tests/`.

## Acceptance

1. A test sends DefineWorkload twice with one id and reads the refusal.
2. A test applies two submissions in turn onto one formation and reads only the second one's
   workloads running.
3. The gate exits 0.
