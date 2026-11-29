---
format: aep.planning-md/3
id: story:runpod-key-to-gateway
kind: story
status: implemented
title: The local weft grants the Runpod key to the gateway when the providers file names pods
relations:
- decomposes: epic:model-gateway
- serves: vision:weft
- depends_on: story:runpod-idle-scale-down
scope:
- confidence: cited
  path: architectures/
- confidence: cited
  path: deploy/local/
- confidence: cited
  path: product/cloud/crates/weft-testkit/
- confidence: cited
  path: tools/check.d/47-local-weft-selftest.sh
- confidence: cited
  path: tools/local-weft.sh
- confidence: cited
  path: website/docs/run/
revision: 10
transitions:
- {from: "draft", to: "proposed", at: "2026-11-29T18:54:02Z", actor: "human:operator", revision: 8}
- {from: "proposed", to: "active", at: "2026-11-29T18:54:03Z", actor: "human:operator", revision: 9, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-29T19:45:14Z", actor: "human:operator", revision: 10, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Found

Story runpod-idle-scale-down: the gateway stops and resumes a named Runpod pod with the Runpod key
in `RUNPOD_API_KEY`, which it gets only where the submission grants it. The local weft's
model-gateway-host submission grants the Claude member secrets and the stub member secrets to the
gateway, not `runpod-api-key`; with pods named and scale_down enabled, a stop or resume logs
`pod_stop_failed` or `pod_resume_failed` naming the variable.

## Outcome

1. When the providers file names Runpod pods, the local weft grants `runpod-api-key` to the
   gateway part as `RUNPOD_API_KEY`, the way it grants member secrets (from the submission's
   parts; a grant kept from an earlier build counts), and the gateway reads it at the next apply.
2. With no pods named, nothing changes: no grant, no variable.
3. The value never appears in a log, a file of the repository or the state directory outside the
   secret store.

## Scope

`tools/local-weft.sh`, `tools/check.d/47-local-weft-selftest.sh`, `deploy/local/`,
`architectures/`, `product/cloud/crates/weft-testkit/`, `website/docs/run/`.

## Acceptance

1. A local-weft self-test case: a providers file naming one pod gives the gateway a
   `RUNPOD_API_KEY` grant; one with no pods gives none.
2. A gateway test: with `RUNPOD_API_KEY` set and a loopback Runpod stub, an idle stop sends the
   key; without it, the stop logs pod_stop_failed naming the variable.
3. `slot --timeout 30m sh -c 'tools/test-setup.d/10-generated.sh && task check'` exits 0.
