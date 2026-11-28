---
format: aep.planning-md/3
id: story:release-later-steps
kind: story
status: implemented
title: A release with several steps starts each step after the one before completes, and goes live
relations:
- decomposes: epic:cloudspec-submission
- serves: vision:weft
- depends_on: story:release-controller-loop
scope:
- confidence: cited
  path: ess/
- confidence: cited
  path: product/cloud/crates/weft-bin/src/cloudspec_apply.rs
- confidence: cited
  path: product/cloud/crates/weft-controllers/src/release.rs
- confidence: cited
  path: product/cloud/crates/weft-impl/src/behaviours/
- confidence: cited
  path: product/cloud/crates/weft-testkit/tests/
revision: 5
transitions:
- {from: "draft", to: "proposed", at: "2026-11-28T20:54:41Z", actor: "human:operator", revision: 3}
- {from: "proposed", to: "active", at: "2026-11-28T20:54:42Z", actor: "human:operator", revision: 4, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-28T21:36:39Z", actor: "human:operator", revision: 5, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Found

While building `story:release-controller-loop`: a release with more than one step stays Applying.
The cloudspec apply route starts step 1 only, and nothing starts a later step: StartReleaseStep
needs the step's workload, which the release step row does not carry. The process golden of
cloudspec produces a two-step release (two daemons), so its release never goes live
(`product/cloud/crates/weft-testkit/tests/cloudspec_goldens.rs`: step 1 started, step 2 Pending).

## Outcome

1. A release step row names its workload (`ess/`, the deployments domain: AddReleaseStep records
   it), so the step can be started from its row alone.
2. The release controller starts the next Pending step of an Applying release once the step before
   it is complete (CompleteRolloutStep), and marks the release live after the last step.
3. The cloudspec apply route records each step's workload and keeps starting step 1 only.

## Scope

`ess/` (deployments domain), `product/cloud/crates/weft-impl/src/behaviours/`,
`product/cloud/crates/weft-controllers/src/release.rs`, `product/cloud/crates/weft-bin/src/cloudspec_apply.rs`,
`product/cloud/crates/weft-testkit/tests/`, `quality/spec-diff-acknowledgements.json`.

## Acceptance

1. A testkit test applies the process golden and reads both steps started in order and the release
   Live, with no command sent by the test beyond the apply; red before.
2. `ess specify validate --path ess --strict-requires` exits 0; `tools/check-spec-diff.sh
   --acknowledge` re-run after the last ess change.
3. `slot --timeout 30m sh -c 'tools/test-setup.d/10-generated.sh && task check'` exits 0.
