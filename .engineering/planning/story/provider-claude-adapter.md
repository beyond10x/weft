---
format: aep.planning-md/3
id: story:provider-claude-adapter
kind: story
status: implemented
title: A Claude adapter in the provider registry contributes credentials and offerings
relations:
- decomposes: epic:model-gateway
- serves: vision:weft
scope:
- confidence: cited
  path: docs/provider-registry.md
- confidence: cited
  path: product/cloud/crates/weft-bin/src/providers.rs
- confidence: cited
  path: product/cloud/crates/weft-platform/src/providers.rs
- confidence: cited
  path: product/cloud/crates/weft-platform/src/providers/
- confidence: cited
  path: product/cloud/crates/weft-testkit/tests/
- confidence: cited
  path: website/docs/run/
revision: 10
transitions:
- {from: "draft", to: "proposed", at: "2026-11-29T09:37:08Z", actor: "human:operator", revision: 8}
- {from: "proposed", to: "active", at: "2026-11-29T09:37:08Z", actor: "human:operator", revision: 9, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-29T10:45:42Z", actor: "human:operator", revision: 10, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Found

The provider registry (`story:provider-registry-runpod`, docs/provider-registry.md) registers
providers through `--providers <file>`, entries `{name, adapter, contributes, secret, settings}`,
with one adapter, runpod. The owner asked (relayed by cloudspec, 2026-11-29) for a Claude provider
that contributes to the credential pool: each token secret becomes a pool member, and/or the hosted
API becomes a model endpoint upstream of the gateway. cloudspec is adding providers with
contributes in {machines, offerings, credentials}; AddMember takes a provider_id.

## Outcome

1. A second adapter, `claude`, accepts `contributes: [credentials]`, `[offerings]` or both, and
   refuses any other contribution by name.
2. `credentials`: each secret named in its settings is a pool member of the provider, with the
   member's model and cap from settings. `offerings`: the hosted API endpoint is listed as a model
   endpoint the gateway may route to.
3. While a secret is missing from the secret source, the provider and each member stay
   `secret-missing`; no token is read, written or printed.
4. docs/provider-registry.md and the operator docs name the adapter, its settings and an example
   entry.

## Scope

`product/cloud/crates/weft-platform/src/providers.rs`, `product/cloud/crates/weft-platform/src/providers/`,
`product/cloud/crates/weft-bin/src/providers.rs`, `product/cloud/crates/weft-testkit/tests/`,
`docs/provider-registry.md`, `website/docs/run/`.

## Acceptance

1. A registry file with a claude entry contributing credentials, with no secret in the source,
   answers the provider and two members as `secret-missing` in `GET /weft/providers`.
2. A claude entry contributing machines is refused at start, naming the contribution.
3. `slot --timeout 30m sh -c 'tools/test-setup.d/10-generated.sh && task check'` exits 0.
