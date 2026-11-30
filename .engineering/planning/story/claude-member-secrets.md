---
format: aep.planning-md/3
id: story:claude-member-secrets
kind: story
status: implemented
title: weft-control grants Claude member secrets to the gateway; members named by account get managed, hidden secrets
relations:
- decomposes: epic:model-gateway
- serves: vision:weft
- depends_on: story:claude-provider-via-cli
scope:
- confidence: cited
  path: deploy/local/providers.json
- confidence: cited
  path: docs/
- confidence: cited
  path: ess/
- confidence: cited
  path: product/cloud/crates/weft-bin/
- confidence: cited
  path: product/cloud/crates/weft-impl/
- confidence: cited
  path: product/cloud/crates/weft-platform/src/providers/claude.rs
- confidence: cited
  path: product/cloud/crates/weft-testkit/
- confidence: cited
  path: product/console/
- confidence: cited
  path: tools/check.d/47-local-weft-selftest.sh
- confidence: cited
  path: tools/local-weft.sh
- confidence: cited
  path: website/docs/
revision: 15
transitions:
- {from: "draft", to: "proposed", at: "2026-11-29T20:51:39Z", actor: "human:operator", revision: 13}
- {from: "proposed", to: "active", at: "2026-11-29T20:51:39Z", actor: "human:operator", revision: 14, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-29T22:46:06Z", actor: "human:operator", revision: 15, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Found

The owner, 2026-11-29, on adding more Claude tokens by account: a user adds several secrets (one per
account) and the claude provider config selects them; better, the claude side creates those
secrets as if made by hand, marks them managed and hides them by default. The operator confirmed
the owner of DeliverMemberSecret: weft-control (option A), since that is the design described.

Today the credential pool writes a `cloudspec-step-refusal/1` record for the two member-grant
steps (`weft.credentials.UngrantedDeliveries` -> `weft.secrets.GrantPlatformSecret`,
`weft.credentials.RetiredGrants` -> `weft.secrets.RevokePlatformGrant`, actor ControlPlane): nothing
in weft grants a new member secret to the gateway. The local weft keeps grants from an earlier
build; a new member secret gets none.

## Outcome

1. weft-control runs the two member-grant steps: a member secret the claude provider config names
   is granted to the gateway (its variable from the secret name), and a member removed from the
   config has its grant revoked. The credential pool no longer writes the step refusal for them.
2. The claude provider entry may name a member by account instead of by secret: `{account:
   "<label>", models: [...], cap: N}`. The provider creates a Platform secret `claude-<label>`
   marked managed by the claude provider when it does not exist, with no value; the operator enters
   the value with `weft secret set` as for any secret. A member that names `secret` keeps working.
3. Managed secrets are hidden from the default secret list of the console and of `weft secret
   list` (if it exists), and shown with a flag that includes them; each shows which provider
   manages it.
4. If the spec's Secret has no field for "managed by", the field is sent to cloudspec (or weft's
   own spec, where the entity is weft's) as an Optional field; it is not stored outside the
   spec's records.

## Scope

`ess/`, `product/cloud/crates/weft-bin/`, `product/cloud/crates/weft-impl/`,
`product/cloud/crates/weft-platform/src/providers/claude.rs`, `product/cloud/crates/weft-testkit/`,
`product/console/`, `tools/local-weft.sh`, `tools/check.d/47-local-weft-selftest.sh`,
`deploy/local/providers.json`, `docs/`, `website/docs/`.

## Acceptance

1. A test, red first: a claude member added to the providers file of a running control host is
   granted to the gateway part without a restart of the gateway's grants by hand; removing it
   revokes the grant.
2. A test: a member named by account creates one managed secret, once; a second load creates none.
3. A console test: the secret list hides managed secrets by default and shows them with the flag.
4. `slot --timeout 30m sh -c 'tools/test-setup.d/10-generated.sh && task check'` exits 0.
