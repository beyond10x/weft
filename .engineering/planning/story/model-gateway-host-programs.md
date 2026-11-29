---
format: aep.planning-md/3
id: story:model-gateway-host-programs
kind: story
status: implemented
title: weft's test kit supplies minimal gateway and credential-pool programs for model-gateway-host
relations:
- decomposes: epic:model-gateway
- serves: vision:weft
scope:
- confidence: cited
  path: product/cloud/crates/weft-testkit/
revision: 5
transitions:
- {from: "draft", to: "proposed", at: "2026-11-29T03:30:54Z", actor: "human:operator", revision: 2}
- {from: "proposed", to: "active", at: "2026-11-29T03:30:54Z", actor: "human:operator", revision: 3, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-29T04:21:44Z", actor: "human:operator", revision: 5, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Found

cloudspec main 837af3a (cloudspec#47) holds `architectures/model-gateway-host.yaml`: two `process`
parts of shape daemon, `gateway` (port `models`, tcp 8400, loopback, http; provides
`model_endpoint/1`; reads `${home}/.config/model-gateway/credentials.env`; egress to the hosted
provider) and `pool` (port `sessions`, tcp 8401, loopback, http; provides `credential_pool/1`, the
domain `cloud.credentials` of `blocks/8-services/credentials.yaml`). The architecture names no
program: a deployment binding gives each process its command. No program exists for either part.
The operator decided on 2026-11-29: weft's test kit supplies minimal ones.

## Outcome

1. weft-testkit builds two programs, `credential-pool` and `model-gateway`, written in Rust.
2. `credential-pool` serves the commands and views of `cloud.credentials` over HTTP on a given
   loopback address: members name their secret by name, never a value; a session binds to the
   member of its model with room and quota (fewest live sessions, then most remaining quota, then
   member id), or is held until the earliest reset.
3. `model-gateway` serves `model_endpoint/1` (list_models, invoke) over HTTP on a given loopback
   address: for each invocation it opens and binds a session at the pool, reads the bound member's
   credential from its environment by the secret's name, calls the provider address it was given,
   releases the session and records token counts, never the input or the output. It answers the
   contract's refusals `model_unknown`, `limit_exceeded`, `input_too_large`, `timeout`.
4. A deployment binding for `model-gateway-host` can name both programs as commands.

## Scope

`product/cloud/crates/weft-testkit/` (new `src/bin/` programs, tests under `tests/`).

## Acceptance

1. A test starts both programs on free loopback ports with a stub provider on loopback, invokes a
   model through the gateway and reads the provider's answer, the token counts, and the pool's
   session bound to the expected member.
2. A test fills every member of a model and reads `limit_exceeded` from the gateway and the session
   held until the earliest reset in the pool's `Sessions` view.
3. The gate `slot --timeout 30m sh -c 'tools/test-setup.d/10-generated.sh && task check'` exits 0;
   no test makes a request outside loopback.
