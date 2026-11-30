---
format: aep.planning-md/3
id: story:cloudspec-pin-5535eb3
kind: story
status: implemented
title: 'weft vendors cloudspec''s blocks at 5535eb3: secrets name the provider that manages them'
relations:
- decomposes: epic:cloud-blocks
- serves: vision:weft
- depends_on: story:cloudspec-pin-6f71abf
- depends_on: story:claude-member-secrets
scope:
- confidence: cited
  path: console/
- confidence: cited
  path: docs/
- confidence: cited
  path: ess/
- confidence: cited
  path: product/
- confidence: cited
  path: quality/spec-diff-acknowledgements.json
- confidence: cited
  path: tests/fixtures/
- confidence: cited
  path: tools/
- confidence: cited
  path: vendor/
- confidence: cited
  path: website/docs/
revision: 13
transitions:
- {from: "draft", to: "proposed", at: "2026-11-29T22:12:08Z", actor: "human:operator", revision: 11}
- {from: "proposed", to: "active", at: "2026-11-29T22:12:09Z", actor: "human:operator", revision: 12, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-30T01:36:32Z", actor: "human:operator", revision: 13, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Found

cloudspec main 5535eb3 (cloudspec#68), 2026-11-29:
1. secrets.Secret has an Optional String `managed_by`; absent means not managed. CreateSecret takes
   it as an Optional input and is the only command that sets it. The Secrets view has a
   `managed_by` column. Scenarios: blocks/scenarios/secrets-create-managed-by.yaml and
   secrets-create-not-managed.yaml.
2. cloudspec#66 (812f2e8): an ess_system's trusted caller goes by two headers, the caller as JSON
   (contracts/core/ess_runtime.yaml, generate/ess.rs).
3. cloudspec#67: an ess_runtime reference page; the binding refuses unknown ess_runtime parts.

weft pins cloudspec 6f71abf. Story claude-member-secrets creates the managed secret
claude-<label> and derives "managed" from the providers file, storing it nowhere, because the
spec's Secret had no such field.

## Outcome

1. `task vendor-update REV=5535eb3c1e2d2a34639ea536678fa8cd98bd1e67` has run and the lock check
   passes; generated code, goldens and acknowledgements follow.
2. The control host's CreateSecret for a Claude account member sets `managed_by` to the provider's
   name; a secret the operator creates has none.
3. GET /weft/managed-secrets and the console's secrets page read `managed_by` from the Secrets view;
   the derivation from the providers file is removed.
4. Where weft generates or binds an ess_system or ess_runtime, it follows cloudspec#66 and #67, or
   the story records that weft uses neither.
5. The state of the local weft opens with the new build.

## Scope

`ess/`, `vendor/`, `product/`, `tests/fixtures/`, `quality/spec-diff-acknowledgements.json`,
`console/`, `tools/`, `docs/`, `website/docs/`.

## Acceptance

1. The lock check exits 0.
2. A test: an account member's secret has `managed_by` set to the provider in the Secrets view; an
   operator-made secret has none; the console hides only the first by default.
3. `slot --tokens 4 --timeout 30m sh -c 'tools/test-setup.d/10-generated.sh && task check'` exits 0
   with ESS 0.99.21 on PATH.
