---
format: aep.planning-md/3
id: story:provider-members-in-pool
kind: story
status: implemented
title: A provider's credentials members join the pool, and the gateway calls that provider for them
relations:
- decomposes: epic:model-gateway
- serves: vision:weft
- depends_on: story:cloudspec-pin-a910c53
scope:
- confidence: cited
  path: deploy/local/
- confidence: cited
  path: product/cloud/crates/weft-testkit/src/credential_pool.rs
- confidence: cited
  path: product/cloud/crates/weft-testkit/src/model_gateway.rs
- confidence: cited
  path: product/cloud/crates/weft-testkit/tests/
- confidence: cited
  path: product/console/
- confidence: cited
  path: tools/check.d/47-local-weft-selftest.sh
- confidence: cited
  path: tools/local-weft.sh
- confidence: cited
  path: website/docs/run/
revision: 12
transitions:
- {from: "draft", to: "proposed", at: "2026-11-29T11:33:24Z", actor: "human:operator", revision: 10}
- {from: "proposed", to: "active", at: "2026-11-29T11:33:24Z", actor: "human:operator", revision: 11, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-29T13:16:47Z", actor: "human:operator", revision: 12, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Found (2026-11-29)

On the local weft the provider registry holds the claude provider (contributes credentials) with
members claude-token-a and claude-token-b, both Ready: their tokens were entered into the local
secret store on the owner's order (the operator). The credential pool still reads only its members
file (model-credential-a/b, the stub provider), and it refuses AddMember with a provider_id
(`no_such_provider`), since it holds no providers. The gateway calls one provider URL (`--provider`),
the stub. cloudspec at a910c53 has cloud.providers and AddMember.provider_id. The operator
ordered: wire the provider members into the pool.

## Outcome

1. The pool knows the providers it serves (by id, adapter and endpoint), so AddMember with a
   provider_id is accepted for a known provider and refused for an unknown one.
2. On `tools/local-weft.sh apply`, each credentials member of a registered provider is added to the
   pool with its provider_id, model and cap, and its secret is granted to the gateway as its
   variable, like the members file's secrets.
3. The gateway routes a session bound to a provider's member to that provider's endpoint (claude:
   the Anthropic Messages API over https, Bearer token with the oauth beta header), and a member
   without provider to `--provider` as today.
4. `GET /models` lists the provider's model; the console page shows the members with their provider.
5. No test calls a real API: tests use the stub as the provider's endpoint.

## Scope

`product/cloud/crates/weft-testkit/src/credential_pool.rs`, `product/cloud/crates/weft-testkit/src/model_gateway.rs`,
`product/cloud/crates/weft-testkit/tests/`, `tools/local-weft.sh`, `tools/check.d/47-local-weft-selftest.sh`,
`deploy/local/`, `product/console/`, `website/docs/run/`.

## Acceptance

1. A test registers a provider whose endpoint is the stub, adds a member with its provider_id, binds a
   session and reads the call reach that endpoint with the member's token from its variable.
2. AddMember with an unknown provider_id is refused `no_such_provider`.
3. The local-weft self-test covers adding the registry's credentials members and their grants once.
4. `slot --timeout 30m sh -c 'tools/test-setup.d/10-generated.sh && task check'` exits 0.
