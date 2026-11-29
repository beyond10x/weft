---
format: aep.planning-md/3
id: story:local-model-runtime
kind: story
status: draft
title: A local model runtime part on the host, routed by the gateway; the first real run that needs no credential
relations:
- decomposes: epic:model-gateway
- serves: vision:weft
- depends_on: story:model-gateway-host-programs
- depends_on: story:cloudspec-pin-2dd4ca8
scope:
- confidence: cited
  path: product/cloud/crates/weft-bin/src/cloudspec_apply.rs
- confidence: cited
  path: product/cloud/crates/weft-testkit/
- confidence: cited
  path: tests/fixtures/cloudspec/
- confidence: cited
  path: website/docs/run/
revision: 5
---
## Found

The owner asked on 2026-11-29, relayed by cloudspec, for a local model runtime on the host. cloudspec
adds a part `local-models` to `architectures/model-gateway-host.yaml`: a process daemon that
provides `model_endpoint` and may require a GPU device. It also adds a gateway route that sends local
model names to that part, beside the remote provider. cloudspec names no product. The deployment
binding gives the program (Ollama on this host) and its model store. A run that uses only local
models needs no credential.

## Outcome

1. The model-gateway program of weft's test kit routes a model by name: local model names go to the
   local runtime's address, every other name goes to the remote provider through the pool. A local
   call needs no credential and opens no pool session.
2. weft's real binding for model-gateway-host names Ollama as the `local-models` program, with its
   listen address on loopback and its model store directory on the host.
3. The first real run on this host is planned, submitted and applied through weft: `local-models`,
   the pool and the gateway start as host processes. A model request through the gateway to a
   local model returns an answer.

## Scope

`product/cloud/crates/weft-testkit/`, `product/cloud/crates/weft-bin/src/cloudspec_apply.rs`,
`tests/fixtures/cloudspec/`, `website/docs/run/`.

## Acceptance

1. A test routes a local model name to a stub local runtime on loopback (no credential, no pool
   session) and a remote name to the stub provider through the pool.
2. The goldens hold cloudspec's model-gateway-host submission with `local-models`, and weft plans it
   with three process workloads.
3. The run on the host is recorded as evidence: the submission, the apply result and one answer
   from a local model through the gateway. No test in the gate starts Ollama or needs a GPU.
