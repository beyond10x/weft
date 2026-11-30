---
format: aep.planning-md/3
id: story:runpod-pod-command
kind: story
status: implemented
title: An operator starts, lists, stops and removes a secure Runpod pod with weft; the pod's vLLM takes an API key the gateway sends
relations:
- decomposes: epic:model-gateway
- serves: vision:weft
- depends_on: story:runpod-key-to-gateway
scope:
- confidence: cited
  path: docs/
- confidence: cited
  path: product/cloud/crates/weft-bin/
- confidence: cited
  path: product/cloud/crates/weft-platform/src/providers/runpod.rs
- confidence: cited
  path: product/cloud/crates/weft-testkit/src/model_gateway.rs
- confidence: cited
  path: product/cloud/crates/weft-testkit/src/providers_file.rs
- confidence: cited
  path: product/cloud/crates/weft-testkit/tests/
- confidence: cited
  path: tools/check.d/47-local-weft-selftest.sh
- confidence: cited
  path: tools/local-weft.sh
- confidence: cited
  path: website/docs/run/
revision: 13
transitions:
- {from: "draft", to: "proposed", at: "2026-11-29T20:50:41Z", actor: "human:operator", revision: 11}
- {from: "proposed", to: "active", at: "2026-11-29T20:50:41Z", actor: "human:operator", revision: 12, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-29T22:46:06Z", actor: "human:operator", revision: 13, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Found

The owner, 2026-11-29: "do runpod, pick what is currently already running via this other thing ...
qwen something, with enough headroom for kv cache, i think <2€/hr is fine".

weft's runpod adapter can start, stop and remove a secure-cloud pod (story runpod-secure-pods), and
the gateway routes a model to a named pod and scales it down when idle (runpod-idle-scale-down), but
nothing lets an operator start a pod: no command calls `start_pod`. A pod's proxy URL
(`https://<pod id>-8000.proxy.runpod.net`) is reachable by anyone who knows it, and the pod's vLLM
server runs without an API key.

## Outcome

1. A `weft runpod` command of the weft binary: `pods` (list the account's pods: id, name, GPU,
   status, cost per hour, secure or not), `start --gpu <type id> --model <hf model> [--name]
   [--max-model-len N] [--gpu-memory-utilization F] [--volume-gb N] [--container-disk-gb N]
   [--image I]`, `stop <pod id>`, `terminate <pod id>`. It reads the Runpod key from a file named by
   `--key-file` (or standard input), never from an argument, and prints no value.
2. `start` goes through the adapter's `start_pod`, so the secure-cloud guards hold: no flag or
   setting chooses another cloud.
3. The pod's vLLM server takes extra arguments (`--max-model-len`, `--gpu-memory-utilization`) and
   an API key: `start` takes the key from `--vllm-key-file` and passes it as the pod's
   `VLLM_API_KEY` environment variable and `--api-key` argument form vLLM documents; the key is
   never printed.
4. The gateway sends `Authorization: Bearer <key>` to a pod whose `pods` entry names a secret
   (`key_secret`), read from an environment variable the local weft grants like the Runpod key.
5. `start` prints the pod id, the GPU, the hourly cost Runpod answered and the pod's proxy URL;
   nothing else.

## Scope

`product/cloud/crates/weft-bin/`, `product/cloud/crates/weft-platform/src/providers/runpod.rs`,
`product/cloud/crates/weft-testkit/src/model_gateway.rs`, `product/cloud/crates/weft-testkit/src/providers_file.rs`,
`product/cloud/crates/weft-testkit/tests/`, `tools/local-weft.sh`, `tools/check.d/47-local-weft-selftest.sh`,
`docs/`, `website/docs/run/`.

## Acceptance

1. Tests with a loopback Runpod stub: `start` sends one podFindAndDeployOnDemand with cloudType
   SECURE, the GPU, the model, the vLLM arguments and the key in env, and prints the pod id and URL
   without the key; `pods`, `stop` and `terminate` send their query or mutation.
2. A gateway test: a pod entry with `key_secret` sends the bearer key to the pod stub; without it,
   none.
3. A local-weft self-test case: a pod naming `key_secret` grants that secret to the gateway.
4. `slot --timeout 30m sh -c 'tools/test-setup.d/10-generated.sh && task check'` exits 0.
