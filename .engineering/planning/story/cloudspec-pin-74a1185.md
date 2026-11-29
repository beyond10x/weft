---
format: aep.planning-md/3
id: story:cloudspec-pin-74a1185
kind: story
status: implemented
title: weft vendors cloudspec's blocks at 74a1185 on ess 0.99.18 and refuses IdentityHeld
relations:
- decomposes: epic:model-gateway
- serves: vision:weft
scope:
- confidence: cited
  path: Taskfile.yml
- confidence: cited
  path: ess/
- confidence: cited
  path: product/cloud/crates/
- confidence: cited
  path: product/console/e2e/
- confidence: cited
  path: quality/spec-diff-acknowledgements.json
- confidence: cited
  path: tests/fixtures/cloudspec/
- confidence: cited
  path: tools/
- confidence: cited
  path: website/docs/
revision: 12
transitions:
- {from: "draft", to: "proposed", at: "2026-11-29T09:00:55Z", actor: "human:operator", revision: 9}
- {from: "proposed", to: "active", at: "2026-11-29T09:00:55Z", actor: "human:operator", revision: 10, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-29T09:59:36Z", actor: "human:operator", revision: 12, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Found

cloudspec main 74a1185 (cloudspec#52, workload-unique) changed the blocks weft vendors at 0b54f0c:
- DefineWorkload refuses `IdentityHeld` when a Defined workload of the same scope holds the
  identity, and nothing is written; an invariant says no two Defined workloads of one scope share
  an identity. The OPEN about a new revision is resolved as retire, then define.
- The blocks are written for ESS 0.99.18 (format ess/38), so a vendored copy needs ess 0.99.18 or
  later. weft's `ess/ess-inputs.yaml` requires ess 0.99.2, and CI downloads the release named there.
- Two level steps: component `control` reads view ScaleRequestsOfFailedPools and sends
  RecordScaleRefused every PT5S (new field NodePool.machine_failure, cleared by JoinNode);
  component `credential-pool` reads view PendingSessions and sends BindSession every PT1S
  (BindSession.used_at is now optional). A runtime runs these steps or refuses them by name.
- 24 guards gained `defined()` on optional fields, with the same answers.

## Outcome

1. `task vendor-update REV=74a11855f116806a55bf8cade68f75a597fabf0a` has run and
   `tools/check-vendor-lock.sh` passes. weft's own files, generated code and tests follow the
   vendored members.
2. `ess/ess-inputs.yaml` requires ess 0.99.18, and the local gate and CI both run that release.
3. weft's DefineWorkload behaviour answers `IdentityHeld` per the vendored contract
   (story:define-workload-duplicate outcome 1).
4. The two level steps run in weft, or weft refuses each by name at the point the spec says a
   runtime must; the story records which, per step.
5. `tests/fixtures/cloudspec/goldens.lock` names 74a1185 and the goldens test passes.

## Scope

`ess/`, `product/cloud/crates/`, `tests/fixtures/cloudspec/`, `quality/spec-diff-acknowledgements.json`,
`Taskfile.yml`, `tools/`, `website/docs/`.

## Acceptance

1. `tools/check-vendor-lock.sh` exits 0.
2. `slot --timeout 30m sh -c 'tools/test-setup.d/10-generated.sh && task check'` exits 0 with ess
   0.99.18 first on PATH.
3. A test defines a workload whose identity a Defined workload of the same scope holds and reads
   `IdentityHeld` with nothing written; it fails when the guard is removed.
4. A changed submission applied over a running release still retires the earlier workloads and
   defines the new ones without `IdentityHeld`.
