---
format: aep.planning-md/3
id: story:cloudspec-pin-a910c53
kind: story
status: implemented
title: 'weft vendors cloudspec''s blocks at a910c53: member states, Capacity, providers, step-refusal records'
relations:
- decomposes: epic:model-gateway
- serves: vision:weft
- depends_on: story:cloudspec-pin-74a1185
scope:
- confidence: cited
  path: Taskfile.yml
- confidence: cited
  path: deploy/local/
- confidence: cited
  path: ess/
- confidence: cited
  path: product/cloud/crates/
- confidence: cited
  path: product/console/
- confidence: cited
  path: quality/spec-diff-acknowledgements.json
- confidence: cited
  path: tests/fixtures/cloudspec/
- confidence: cited
  path: website/docs/
revision: 12
transitions:
- {from: "draft", to: "proposed", at: "2026-11-29T10:42:41Z", actor: "human:operator", revision: 10}
- {from: "proposed", to: "active", at: "2026-11-29T10:42:41Z", actor: "human:operator", revision: 11, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-29T12:01:32Z", actor: "human:operator", revision: 12, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Found

cloudspec main a910c53 (cloudspec#54 and #55) changed the blocks weft vendors at 74a1185:
- ScaleRequestsOfFailedPools lists only requests with direction Up.
- A level step a runtime does not run is reported as one JSON line at start, on stderr and in the
  runtime's status: `{"format":"cloudspec-step-refusal/1","component","view","command","actor",
  "every","reason"}`, every key required and no other; schema
  `crates/cloudspec/format/step-refusal.schema.json`, fixture `fixtures/step-refusal/every-step.jsonl`.
- Credential members are Active, Rejected or Retired (rejected_reason, rejected_at), with
  RecordCredentialRejected, ReinstateMember and RetireMember; Sessions gain state and ended_reason;
  a Capacity view per model.
- cloud.providers (blocks/6-platform/providers.yaml); AddMember takes provider_id; ProviderOffering.
- generate weft maps managed-services needs through the binding's `needs.<contract>.<name>.engine`,
  else contract_unbound; weft's engine names are in docs/built-in-services.md.

## Outcome

1. `task vendor-update REV=a910c53a616c022815abfec2ca0075406b4c43b7` has run and
   `tools/check-vendor-lock.sh` passes; weft's files, generated code and tests follow.
2. weft's scale refusal step refuses scale-ups only.
3. The credential-pool program writes the refused step as a `cloudspec-step-refusal/1` line that
   validates against the schema.
4. The credential-pool program serves member states, the three new commands, session state and
   ended_reason, and the Capacity view; the gateway records a provider 401 or 403 as
   RecordCredentialRejected.
5. The console's model gateway page shows member state and rejected_reason, session ended_reason,
   and reads Capacity from the view.
6. The goldens are at a910c53, and deploy/local's binding names the built-in engines where the
   architecture has a managed-services need.

## Scope

`ess/`, `product/cloud/crates/`, `product/console/`, `tests/fixtures/cloudspec/`,
`quality/spec-diff-acknowledgements.json`, `Taskfile.yml`, `deploy/local/`, `website/docs/`.

## Acceptance

1. `tools/check-vendor-lock.sh` exits 0.
2. A test reads the pool's refusal line and validates it against the vendored schema.
3. A test has the stub provider answer 401 for one member and reads that member Rejected with
   rejected_reason `unauthorized` and the next call bound to the other member.
4. A scale-down request of a pool with a machine failure is not refused.
5. `slot --timeout 30m sh -c 'tools/test-setup.d/10-generated.sh && task check'` exits 0.
