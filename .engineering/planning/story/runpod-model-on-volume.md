---
format: aep.planning-md/3
id: story:runpod-model-on-volume
kind: story
status: implemented
title: A Runpod pod keeps its model on its volume, so a resume does not download it again
relations:
- decomposes: epic:model-gateway
- serves: vision:weft
scope:
- confidence: cited
  path: docs/
- confidence: cited
  path: product/cloud/crates/weft-bin/src/runpod.rs
- confidence: cited
  path: product/cloud/crates/weft-platform/src/providers/runpod.rs
- confidence: cited
  path: product/cloud/crates/weft-testkit/
- confidence: cited
  path: website/docs/run/providers.md
revision: 9
transitions:
- {from: "draft", to: "proposed", at: "2026-11-29T22:35:33Z", actor: "human:operator", revision: 7}
- {from: "proposed", to: "active", at: "2026-11-29T22:35:33Z", actor: "human:operator", revision: 8, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-30T01:36:31Z", actor: "human:operator", revision: 9, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Found

2026-11-29, starting the first pod: a pod `weft runpod start` creates mounts its volume at
/workspace (default 50 GB) but sets no Hugging Face cache location, so vLLM downloads the model to
the container disk (default 20 GB). Qwen/Qwen3.8-27B-FP8 does not fit 20 GB; the test pod needed
`--container-disk-gb 60`. Runpod resets the container disk when a pod stops and keeps the volume,
so every resume after a scale-down stop downloads the model again.

## Outcome

1. A pod `weft runpod start` creates keeps the model on its volume: the pod's environment points
   the Hugging Face cache (HF_HOME) under /workspace.
2. The default container disk stays small; the default volume holds the model of the approved
   preset (Qwen/Qwen3.8-27B-FP8) with room for a second download.
3. The docs say where the model is kept and that a resume reads it from the volume.

## Scope

`product/cloud/crates/weft-platform/src/providers/runpod.rs`, `product/cloud/crates/weft-testkit/`,
`product/cloud/crates/weft-bin/src/runpod.rs`, `website/docs/run/providers.md`, `docs/`.

## Acceptance

1. A test with the loopback Runpod stub: the deploy carries HF_HOME under the volume mount in its
   env, and the volume and container disk defaults the story names.
2. `slot --tokens 4 --timeout 30m sh -c 'tools/test-setup.d/10-generated.sh && task check'` exits 0.
