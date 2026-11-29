---
format: aep.planning-md/3
id: story:provider-registry-runpod
kind: story
status: implemented
title: Providers are registered through config; Runpod is the first, refused while its secret is missing
relations:
- decomposes: epic:model-gateway
- serves: vision:weft
scope:
- confidence: cited
  path: docs/domain-sketch.md
- confidence: cited
  path: docs/provider-registry.md
- confidence: cited
  path: product/cloud/crates/weft-bin/
- confidence: cited
  path: product/cloud/crates/weft-platform/
- confidence: cited
  path: product/cloud/crates/weft-testkit/tests/
- confidence: cited
  path: website/docs/run/
revision: 10
transitions:
- {from: "draft", to: "proposed", at: "2026-11-29T04:16:38Z", actor: "human:operator", revision: 8}
- {from: "proposed", to: "active", at: "2026-11-29T04:16:38Z", actor: "human:operator", revision: 9, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-29T05:00:22Z", actor: "human:operator", revision: 10, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Found

The owner said yes to the architecture change on 2026-11-29 ("sure runpod!", typed in the host
operator's terminal): weft gets a provider registry, and Runpod is its first entry.
`docs/domain-sketch.md:17` says "GPU cloud: run open models on our own GPUs; no Runpod".
cloudspec's draft story providers-contribute (PR #49 line) models a provider in layer 2:
- a name;
- what it contributes (`machines`, `offerings` or both);
- a secret reference, never a value;
- a state: Registered, Ready, Failing or Retired.
weft serves no `machines` port today: ProvisionPoolNode only records a node. The `secret-store`
port is not served, and which secret store holds a provider key is still open with the owner.

## Outcome

1. A design file `docs/provider-registry.md` describes the registry, its states, the Runpod entry
   and how it maps onto cloudspec's layer-2 provider when that lands. It names
   `docs/domain-sketch.md:17` as the line it changes.
2. The control host reads providers from a config file it is given:
   - each entry has a name, `contributes: [machines | offerings]`, a secret name and its own
     settings;
   - each provider starts Registered;
   - it moves to Ready only when its secret resolves and the provider's check passes;
   - it moves to Failing when the check fails, and to Retired when it is removed from the config.
3. While no secret store is configured, or the named secret is missing, the provider stays
   Registered with the reason `secret-missing`. Nothing calls the provider.
4. Runpod is the first entry:
   - `contributes: [machines, offerings]`;
   - machines are GPU instance types (device kind, count, memory);
   - offerings are `model_endpoint`;
   - its check and listing calls are behind an HTTP client that tests replace with a recorded
     stub.
5. The control host lists the providers with their state and reason, in a route or view the
   console can read.
6. `docs/domain-sketch.md:17` changes in the same commit, and the change names the owner's yes.

## Scope

`docs/provider-registry.md`, `docs/domain-sketch.md`, `product/cloud/crates/weft-bin/`,
`product/cloud/crates/weft-platform/`, `product/cloud/crates/weft-testkit/tests/`,
`website/docs/run/`.

## Acceptance

1. A test starts the control host with a config that names Runpod and no secret store, and reads
   Runpod Registered with `secret-missing`; no request leaves the process.
2. A test with a recorded Runpod stub and a test secret source reads Runpod Ready and lists its GPU
   instance types and offerings. A stub answering 401 reads Failing.
3. The gate `slot --timeout 30m sh -c 'tools/test-setup.d/10-generated.sh && task check'` exits 0.
   No test makes a request outside loopback.
