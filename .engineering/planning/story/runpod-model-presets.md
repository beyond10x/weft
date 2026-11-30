---
format: aep.planning-md/3
id: story:runpod-model-presets
kind: story
status: implemented
title: Runpod offers approved model presets with a minimum GPU, settings and live cost; picking one starts a secure pod
relations:
- decomposes: epic:model-gateway
- serves: vision:weft
- depends_on: story:runpod-pod-command
scope:
- confidence: cited
  path: deploy/
- confidence: cited
  path: docs/
- confidence: cited
  path: product/cloud/crates/weft-bin/
- confidence: cited
  path: product/cloud/crates/weft-platform/src/providers/
- confidence: cited
  path: product/cloud/crates/weft-testkit/
- confidence: cited
  path: product/console/
- confidence: cited
  path: website/docs/
revision: 11
transitions:
- {from: "draft", to: "proposed", at: "2026-11-29T21:16:53Z", actor: "human:operator", revision: 9}
- {from: "proposed", to: "active", at: "2026-11-29T21:16:53Z", actor: "human:operator", revision: 10, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-30T01:36:31Z", actor: "human:operator", revision: 11, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Found

The owner, 2026-11-29: "runpod integration would come with a certain set of presets where you simply
select the model (one we used before and approved) - and it will name a minimum GPU for the job +
settings. so a user could simply pick runpod -> model (show costs) -> ok | in this case runpod is used
as model_request contributor, but we could also use it to just bring in the GPU in general".

Story runpod-pod-command starts a pod from free flags (GPU type, model, vLLM settings).

## Outcome

1. A committed preset catalogue for the runpod provider: each preset names an approved model (an id,
   the Hugging Face model, the served name `<name>@<version>`), its GPU types in order of preference
   with the minimum memory, the image, the vLLM settings (max model length, GPU memory use, other
   arguments), the disk sizes, and a price ceiling per hour. The first preset is the one the owner
   approved on 2026-11-29: Qwen/Qwen3.8-27B-FP8, max model length 65536, NVIDIA L40S then NVIDIA A40,
   48 GB, under 2 EUR per hour.
2. The runpod provider lists each preset as an offering (contract model_endpoint) with its live
   secure price per hour for the first GPU type in stock, and keeps listing GPU types as machines,
   so Runpod can contribute a model or a plain GPU.
3. Selecting a preset (`weft runpod start --preset <id>`, and the same in the console: runpod, then
   the model with its cost, then OK) starts one secure pod from the preset: the first GPU type in
   stock under the price ceiling; none under the ceiling refuses with the prices read.
4. The started pod becomes a `pods` entry of the provider (model, pod id, key secret), so the
   gateway routes it and scale_down applies when enabled.
5. A preset outside the catalogue cannot be started from the console; the free-flag form of
   `weft runpod start` stays for the operator.

## Scope

`product/cloud/crates/weft-platform/src/providers/runpod.rs`, `product/cloud/crates/weft-platform/src/providers/`,
`product/cloud/crates/weft-bin/`, `product/cloud/crates/weft-testkit/`, `product/console/`,
`deploy/`, `docs/`, `website/docs/`.

## Acceptance

1. Tests with a loopback Runpod stub: the provider lists the preset as an offering with the price of
   the first GPU type in stock; `start --preset` sends one secure deploy with the preset's GPU,
   model and settings; with every GPU type over the ceiling or out of stock it refuses and sends no
   deploy.
2. A console test: runpod, the preset with its cost, OK, sends the start; the ux ratchet does not
   get worse.
3. `slot --timeout 30m sh -c 'tools/test-setup.d/10-generated.sh && task check'` exits 0.
