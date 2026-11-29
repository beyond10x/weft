---
format: aep.planning-md/3
id: story:cloudspec-pin-00cddb2
kind: story
status: implemented
title: 'weft vendors cloudspec''s blocks at 00cddb2: machine failure and unserved placement'
relations:
- serves: vision:weft
scope:
- confidence: cited
  path: Taskfile.yml
- confidence: cited
  path: ess/
- confidence: cited
  path: product/cloud/crates/
- confidence: cited
  path: tests/fixtures/cloudspec/
- confidence: cited
  path: tools/
- confidence: cited
  path: website/docs/
revision: 5
transitions:
- {from: "draft", to: "proposed", at: "2026-11-29T02:21:14Z", actor: "human:operator", revision: 3}
- {from: "proposed", to: "active", at: "2026-11-29T02:21:14Z", actor: "human:operator", revision: 4, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-29T03:49:27Z", actor: "human:operator", revision: 5, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Found

weft vendors cloudspec's blocks into `ess/cloud/` at 59129eb (`CLOUDSPEC_REV`, `ess/cloud/cloud.lock`).
cloudspec main 00cddb2 (cloudspec#45) holds weft's two asks on the infrastructure domain:
`RecordNodeMachineFailed` (Provisioning -> Gone, actor ControlPlane, event `NodeMachineFailed`) and
the `CreateCloud` outcome `placement-not-served` / `PlacementNotServed` with a required `placement`
setting on component `control`. Since 59129eb cloudspec also renamed its namespaces (`cloud.*`, for
example `cloud.infrastructure`, `cloud.actors.ControlPlane`) and moved to cloudspec-architecture/2.
The draft `story:cloudspec-pin-4510b4a` aimed at an older commit.

## Outcome

1. `task vendor-update REV=00cddb20fe2a0b4b5ee7d4a69b56f81ebe2170c8` has run: `ess/cloud/` and
   `CLOUDSPEC_REV` name 00cddb2 and `tools/check-vendor-lock.sh` passes.
2. weft's own files, its generated code, its hand-written obligations and its tests follow the
   vendored names; `ess specify validate`, synthesis and the gate pass.
3. The two new members are wired: the behaviour of `RecordNodeMachineFailed` and the control host's
   `placement` setting answering `placement-not-served`; until the scale-refusal binding exists in
   cloudspec, weft refuses the node's open scale request itself when a machine fails.
4. The pin exception of the goldens (59129eb with 84663ec) is gone if the pin reaches the goldens'
   commit or later.

## Scope

`ess/`, `Taskfile.yml`, `product/cloud/crates/`, `tools/`, `website/docs/` (names of vendored
members), `tests/fixtures/cloudspec/`.

## Acceptance

1. `tools/check-vendor-lock.sh` and `slot --timeout 30m sh -c 'tools/test-setup.d/10-generated.sh && task check'`
   exit 0.
2. A test sends `RecordNodeMachineFailed` for a Provisioning node and reads it Gone with its scale
   request refused; a test sends `CreateCloud` with a placement the control host does not serve and
   reads `placement-not-served`.
