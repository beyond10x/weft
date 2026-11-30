---
format: aep.planning-md/3
id: story:secret-set-key
kind: story
status: implemented
title: weft secret set takes the key a grant names
relations:
- decomposes: epic:container-runtime
- serves: vision:weft
- depends_on: story:cloudspec-pin-48a2311
scope:
- confidence: cited
  path: product/cloud/crates/weft-bin/src/secrets.rs
- confidence: cited
  path: product/cloud/crates/weft-bin/tests/
- confidence: cited
  path: product/cloud/crates/weft-testkit/tests/
- confidence: cited
  path: tools/local-weft.sh
- confidence: cited
  path: website/docs/run/cloudspec-submission.md
- confidence: cited
  path: website/docs/run/control-host-and-node.md
revision: 5
transitions:
- {from: "draft", to: "proposed", at: "2026-11-30T10:35:39Z", actor: "human:operator", revision: 3}
- {from: "proposed", to: "active", at: "2026-11-30T10:35:39Z", actor: "human:operator", revision: 4, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-30T11:51:30Z", actor: "human:operator", revision: 5, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Found

From cloudspec 48a2311 (story:cloudspec-pin-48a2311) a submission's grant names the key its
variable names, e.g. `MODEL_CREDENTIAL_A` in the golden `model-gateway-host-secrets`.
`weft secret set` writes one version with key `value` only (`weft-bin/src/secrets.rs:470`). So
the local operator flow of that golden breaks: with the grant first,
`weft secret set model-credential-a` is refused `GrantedKeyMissing`; with the value first, the
apply is refused `KeyNotInVersion`.

## Outcome

1. `weft secret set <name> --key <key> --control <url> --scope <scope_id>` writes a version whose
   one key is `<key>`; without `--key` the key is `value`, as today.
2. `tools/local-weft.sh secret <name> [<key>]` passes the key; its hint after an apply names the
   key each grant asks for.
3. website/docs/run/control-host-and-node.md and the cloudspec submission page show the key.

## Scope

`product/cloud/crates/weft-bin/src/secrets.rs`, `product/cloud/crates/weft-bin/tests/`,
`product/cloud/crates/weft-testkit/tests/`, `tools/local-weft.sh`, `tools/local-weft.d/` (its
self-test, if any), `website/docs/run/control-host-and-node.md`,
`website/docs/run/cloudspec-submission.md`.

## Acceptance

1. A test runs `weft secret set model-credential-a --key MODEL_CREDENTIAL_A` against a control
   host after applying `model-gateway-host-secrets`; the grant reads key `MODEL_CREDENTIAL_A` and
   the secret's latest version holds that key (red before: unknown argument `--key`).
2. A test runs `weft secret set` without `--key`; the version's key is `value`.
3. The local-weft self-test has a case for `secret <name> <key>` passing `--key`.
4. The gate exits 0 with items 1 to 3 in the run.
