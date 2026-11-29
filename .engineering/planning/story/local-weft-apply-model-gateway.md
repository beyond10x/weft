---
format: aep.planning-md/3
id: story:local-weft-apply-model-gateway
kind: story
status: implemented
title: tools/local-weft.sh applies an architecture with weft's binding on the local weft
relations:
- decomposes: epic:model-gateway
- serves: vision:weft
scope:
- confidence: cited
  path: deploy/local/
- confidence: cited
  path: tools/check.d/47-local-weft-selftest.sh
- confidence: cited
  path: tools/local-weft.sh
- confidence: cited
  path: website/docs/run/
revision: 8
transitions:
- {from: "draft", to: "proposed", at: "2026-11-29T04:16:38Z", actor: "human:operator", revision: 6}
- {from: "proposed", to: "active", at: "2026-11-29T04:16:39Z", actor: "human:operator", revision: 7, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-29T05:34:43Z", actor: "human:operator", revision: 8, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Found

The owner ordered on 2026-11-29, relayed by cloudspec: run cloudspec's gateway architecture on the
local weft. The pieces exist on separate story branches: `tools/local-weft.sh` (local-weft-on-host),
the programs (model-gateway-host-programs) and the golden at 2dd4ca8 (cloudspec-pin-2dd4ca8).
`up` stops after the node joins. These steps are missing, as the test kit's run path sends them
(`product/cloud/crates/weft-testkit/src/steps.rs`):
- the tenant, account, scope and quota steps;
- the formation, its pin and its environment;
- the submit, plan and apply sequence.
weft has no binding of its own that names real programs: cloudspec's golden binding names
`/usr/bin/true`.

## Outcome

1. weft holds a binding for model-gateway-host that names its own programs by path in the local
   state directory. The provider is the stub provider on loopback.
2. `tools/local-weft.sh apply <architecture> <binding>`:
   - generates the submission with `cloudspec generate weft --binding` at weft's pinned cloudspec rev;
   - sends the tenant and formation steps once;
   - submits, plans and applies it on the local weft;
   - prints each part as started or refused, by name.
3. On this host, gateway and pool start as host processes on node local-1. They listen on 8400 and
   8401, and one invoke through the gateway returns the stub provider's answer.

## Scope

`tools/local-weft.sh`, `tools/check.d/47-local-weft-selftest.sh`, `deploy/local/`,
`website/docs/run/`.

## Acceptance

1. The self-test covers the `apply` arguments. The gate exits 0.
2. The run on this host is recorded: each part by name and outcome, and the answer of one invoke
   through the gateway.
