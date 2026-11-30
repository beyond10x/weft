---
format: aep.planning-md/3
id: story:runpod-pod-entrypoint
kind: story
status: implemented
title: A Runpod pod runs vllm serve with the argv of the live-verified start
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
- {from: "draft", to: "proposed", at: "2026-11-29T22:41:17Z", actor: "human:operator", revision: 7}
- {from: "proposed", to: "active", at: "2026-11-29T22:41:18Z", actor: "human:operator", revision: 8, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-30T01:36:31Z", actor: "human:operator", revision: 9, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Found

2026-11-29, the first live pod test: `weft runpod start` created a secure NVIDIA L40S pod with
image vllm/vllm-openai:v0.27.1 and Qwen/Qwen3.8-27B-FP8. The container restart-looped for 10
minutes (uptime reset, GPU memory 0 %) and vLLM never served (proxy 502, then 404). weft passes
`<model> --port 8000 [--max-model-len n] [--gpu-memory-utilization s]` as dockerArgs and relies
on the image's entrypoint. llm-gateway's start of the same model and image, verified live, sets
the argv itself: `vllm serve <model> --host 0.0.0.0 --port 8000 --served-model-name <name>
--max-model-len n --max-num-seqs n --gpu-memory-utilization s --generation-config vllm`, with
PYTORCH_CUDA_ALLOC_CONF=expandable_segments:True and HF_HOME on the volume, through Runpod's REST
pod create (dockerEntrypoint, dockerStartCmd []). Runpod gives no container log through its API.

## Outcome

1. A pod `weft runpod start` creates runs `vllm serve` with the argv of llm-gateway's verified
   start: the model, host 0.0.0.0, port 8000, the served model name the gateway calls, the max
   model length and GPU memory share when given, `--generation-config vllm`; and the environment
   PYTORCH_CUDA_ALLOC_CONF=expandable_segments:True besides the model and the API key.
2. The argv reaches the container as its command whatever the image's entrypoint is: through a
   field of Runpod's API that sets the entrypoint or the command, the one Runpod's documentation
   names for that, cited in the code.
3. The gateway calls the pod with the served model name it started it with.

## Scope

`product/cloud/crates/weft-platform/src/providers/runpod.rs`, `product/cloud/crates/weft-testkit/`,
`product/cloud/crates/weft-bin/src/runpod.rs`, `website/docs/run/providers.md`, `docs/`.

## Acceptance

1. A test with the loopback Runpod stub: the deploy request carries the argv and the environment
   above, in the field the code cites; the gateway's call to the pod names the served model.
2. A second live pod test (on the operator's go) serves the first call.
3. `slot --tokens 4 --timeout 30m sh -c 'tools/test-setup.d/10-generated.sh && task check'` exits 0.
