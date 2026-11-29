---
format: aep.planning-md/3
id: story:local-weft-secret-delivery
kind: story
status: implemented
title: On the local weft, a token entered by the operator reaches the credential pool at its start
relations:
- decomposes: epic:model-gateway
- serves: vision:weft
- depends_on: story:ports-cloud-secret-store-local
scope:
- confidence: cited
  path: deploy/local/
- confidence: cited
  path: ess/
- confidence: cited
  path: product/cloud/crates/weft-bin/src/
- confidence: cited
  path: product/cloud/crates/weft-testkit/
- confidence: cited
  path: quality/spec-diff-acknowledgements.json
- confidence: cited
  path: tools/check.d/47-local-weft-selftest.sh
- confidence: cited
  path: tools/local-weft.sh
- confidence: cited
  path: website/docs/run/
revision: 12
transitions:
- {from: "draft", to: "proposed", at: "2026-11-29T10:27:07Z", actor: "human:operator", revision: 9}
- {from: "proposed", to: "active", at: "2026-11-29T10:27:07Z", actor: "human:operator", revision: 10, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-29T11:20:47Z", actor: "human:operator", revision: 12, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Found

weft#63 adds the local secret store, `weft secret set` and delivery at Starting through a 0600
environment file. On the local weft, delivery does not happen yet: `tools/local-weft.sh` sends no
`CreateTrustDomain` and no `GrantSecret`, and the members file
`deploy/local/model-gateway-host.members.json` names its secrets `MODEL_CREDENTIAL_A` and
`MODEL_CREDENTIAL_B`, which are not secret names (a secret name is a lowercase DNS label;
cloudspec types `AddMember.secret` as `cloud.secrets.SecretName`). weft's own ess warns on
DeliverSecret `not-the-pinned-version`, whose guard reads the optional `pinned_version_id` without
`defined()` (cloudspec, 2026-11-29).

## Outcome

1. `tools/local-weft.sh up` starts the control host with the secret store; `apply` creates the
   trust domain once and grants each secret the binding's pool part reads to that part as an
   EnvVar with the variable name the pool program reads, before the part starts.
2. The members file names the secrets `model-credential-a` and `model-credential-b`; the pool
   program reads each member's value from the variable its grant names.
3. With a value entered by `weft secret set` for a member's secret, the next start of the pool
   part receives it, one `SecretDelivery` is recorded, and the member answers through the gateway
   with the stub provider; with no value, the part starts and the member stays without a token.
4. DeliverSecret's `not-the-pinned-version` guard reads `defined(pinned_version_id)`, and ess
   reports no warning there.
5. website/docs/run names the steps an operator takes to enter a token on the local weft.

## Scope

`tools/local-weft.sh`, `tools/check.d/47-local-weft-selftest.sh`, `deploy/local/`, `ess/`,
`product/cloud/crates/weft-testkit/`, `product/cloud/crates/weft-bin/src/`, `website/docs/run/`.

## Acceptance

1. A test starts the pool part with a granted secret holding a marker value and reads that the
   pool program got it, one SecretDelivery, and the marker in no log, answer or row.
2. The local-weft self-test covers the trust domain and grant steps, run once each.
3. `slot --timeout 30m sh -c 'tools/test-setup.d/10-generated.sh && task check'` exits 0.
