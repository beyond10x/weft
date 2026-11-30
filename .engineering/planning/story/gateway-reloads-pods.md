---
format: aep.planning-md/3
id: story:gateway-reloads-pods
kind: story
status: implemented
title: The model gateway follows the providers file while it runs; a removed pod is never resumed
relations:
- decomposes: epic:model-gateway
- serves: vision:weft
- depends_on: story:runpod-model-presets
scope:
- confidence: cited
  path: docs/provider-registry.md
- confidence: cited
  path: product/cloud/crates/weft-bin/
- confidence: cited
  path: product/cloud/crates/weft-platform/src/providers/
- confidence: cited
  path: product/cloud/crates/weft-testkit/
- confidence: cited
  path: website/docs/run/providers.md
revision: 9
transitions:
- {from: "draft", to: "proposed", at: "2026-11-30T00:33:36Z", actor: "human:operator", revision: 7}
- {from: "proposed", to: "active", at: "2026-11-30T00:33:36Z", actor: "human:operator", revision: 8, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-30T02:09:03Z", actor: "human:operator", revision: 9, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Found

2026-11-30, pod test 3: the local weft's model gateway had run since 22:31 UTC with the providers
file of that time, naming pod oy0redeqfvxyer, which the operator had stopped after test 1. The
providers file then named only the new pod qlqocut3acfms7 and the apply did not resubmit (same
submission). A model call during the apply reached the old gateway, which resumed the stopped pod
(gateway log: pod_resumed pod=oy0redeqfvxyer reason=request idle_seconds=6272); it ran until the
operator found it RUNNING and stopped it. The gateway reads the providers file only at its start,
so a pod started from a preset (story runpod-model-presets) is not routed either until a restart.
A gateway process killed by hand was not started again by the node, and the control host still
recorded its instance Ready.

## Outcome

1. The model gateway follows the providers file while it runs: a change of the file (pods added,
   removed or changed; scale_down changed) takes effect for the next request without a restart.
   A pod no longer in the file is never called, resumed or stopped by the gateway.
2. A pod the gateway did not see running when it last read its state, and that the operator
   stopped (Runpod's lastStatusChange "Exited by user"), is resumed only when the providers file
   names it, as today; the gateway logs each resume with the providers file's digest.
3. The pod started from a preset is routed without a restart of the gateway.

## Scope

`product/cloud/crates/weft-platform/src/providers/`, `product/cloud/crates/weft-bin/`,
`product/cloud/crates/weft-testkit/`, `docs/provider-registry.md`, `website/docs/run/providers.md`.

## Acceptance

1. A test with the loopback Runpod stub: the gateway serving pod A; the providers file changes to
   name only pod B; the next request goes to B, and no call (resume included) goes to A.
2. A test: a preset start writes the pod into the providers file and the gateway routes the next
   request to it with no restart.
3. `slot --tokens 7 --timeout 30m sh -c 'tools/test-setup.d/10-generated.sh && task check'` exits 0.
