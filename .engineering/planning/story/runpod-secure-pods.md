---
format: aep.planning-md/3
id: story:runpod-secure-pods
kind: story
status: implemented
title: 'Runpod: GPU types with unknown counts read; weft starts and stops a secure-cloud pod for a model on a chosen GPU'
relations:
- decomposes: epic:model-gateway
- serves: vision:weft
scope:
- confidence: cited
  path: docs/provider-registry.md
- confidence: cited
  path: product/cloud/crates/weft-platform/src/providers/
- confidence: cited
  path: product/cloud/crates/weft-platform/tests/
- confidence: cited
  path: product/cloud/crates/weft-testkit/tests/
- confidence: cited
  path: website/docs/
revision: 9
transitions:
- {from: "draft", to: "proposed", at: "2026-11-29T15:05:59Z", actor: "human:operator", revision: 7}
- {from: "proposed", to: "active", at: "2026-11-29T15:06:00Z", actor: "human:operator", revision: 8, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-29T16:27:00Z", actor: "human:operator", revision: 9, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Found

With the owner's Runpod key entered (2026-11-29), weft's runpod provider reads Failing,
unexpected-answer. Runpod's API answers all three queries 200; the GPU types query returns 47 types
and 46 of them have `maxGpuCount: null`, which the adapter (weft-platform/src/providers/runpod.rs)
refuses. The account has no serverless endpoints. weft's adapter only reads today; it cannot start
anything on Runpod. The owner asked (2026-11-29): can weft set the GPU and the model when it creates
one, and never use community hosts.

## Outcome

1. The adapter reads a GPU type whose maxGpuCount or memoryInGb is null as unknown instead of
   failing, and the provider reads Ready with the account's GPU types.
2. The adapter can start a pod for a model on a chosen GPU type: Runpod's on-demand deploy with the
   GPU type id, a vLLM image serving the model, the model name, the GPU count and a volume size, and
   can stop and remove it. The cloud type is always SECURE: the adapter has no way to ask for
   COMMUNITY or ALL, and a request that names another cloud type is refused before any call.
3. Nothing in tests or the gate calls Runpod; a stub on loopback stands in. A live start costs money
   and needs the owner's word.

## Scope

`product/cloud/crates/weft-platform/src/providers/`, `product/cloud/crates/weft-platform/tests/`,
`product/cloud/crates/weft-testkit/tests/`, `docs/provider-registry.md`, `website/docs/`.

## Acceptance

1. A test has the stub answer GPU types with null maxGpuCount and reads the provider Ready with
   those types.
2. A test starts a pod through the stub and reads the request: cloudType SECURE, the GPU type id,
   the image and the model; a start that names COMMUNITY is refused and the stub sees no request.
3. A test stops the pod through the stub.
4. `slot --timeout 30m sh -c 'tools/test-setup.d/10-generated.sh && task check'` exits 0.
