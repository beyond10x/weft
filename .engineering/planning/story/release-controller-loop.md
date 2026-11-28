---
format: aep.planning-md/3
id: story:release-controller-loop
kind: story
status: implemented
title: A release controller completes rollout steps and marks releases live
relations:
- decomposes: epic:slot-node-daemon
- serves: vision:weft
scope:
- confidence: cited
  path: product/cloud/crates/weft-controllers/src/
- confidence: cited
  path: product/cloud/crates/weft-controllers/tests/
- confidence: cited
  path: product/cloud/crates/weft-testkit/tests/
revision: 5
transitions:
- {from: "draft", to: "proposed", at: "2026-11-28T20:37:10Z", actor: "human:operator", revision: 3}
- {from: "proposed", to: "active", at: "2026-11-28T20:37:10Z", actor: "human:operator", revision: 4, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-28T21:17:28Z", actor: "human:operator", revision: 5, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Found

While building `story:slot-node-single-rules`: no controller sends CompleteRolloutStep or
MarkReleaseLive, so no release goes live on its own; a second release of one environment is
refused ReleaseInProgress. That story implemented MarkReleaseLive from its contract
(`product/cloud/crates/weft-impl/src/behaviours/mark_release_live.rs`), and its acceptance test
sends both commands itself.

## Outcome

1. A release controller completes each rollout step once its instances are Ready and marks the
   release live after the last step, from the contract in `ess/` (rollout and release commands).

## Scope

`product/cloud/crates/weft-controllers/src/`, `product/cloud/crates/weft-controllers/tests/`,
`product/cloud/crates/weft-testkit/tests/`.

## Acceptance

1. A testkit test applies two releases of one environment one after another with no command sent
   by the test beyond the applies, and reads the first live, then the second live.
2. `slot --timeout 30m sh -c 'tools/test-setup.d/10-generated.sh && task check'` exits 0.
