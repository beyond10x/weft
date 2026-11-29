---
format: aep.planning-md/3
id: story:cloudspec-pin-2dd4ca8
kind: story
status: implemented
title: weft vendors cloudspec's blocks at 2dd4ca8 and takes the model-gateway-host golden
relations:
- decomposes: epic:model-gateway
- serves: vision:weft
- depends_on: story:cloudspec-pin-00cddb2
scope:
- confidence: cited
  path: ess/
- confidence: cited
  path: product/cloud/crates/
- confidence: cited
  path: quality/spec-diff-acknowledgements.json
- confidence: cited
  path: tests/fixtures/cloudspec/
- confidence: cited
  path: website/docs/
revision: 9
transitions:
- {from: "draft", to: "proposed", at: "2026-11-29T03:37:21Z", actor: "human:operator", revision: 7}
- {from: "proposed", to: "active", at: "2026-11-29T03:37:21Z", actor: "human:operator", revision: 8, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-29T04:39:17Z", actor: "human:operator", revision: 9, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Found

cloudspec main 2dd4ca8 (cloudspec#48, binding-programs) holds the golden
`fixtures/weft/model-gateway-host.submission.json`, generated with
`cloudspec generate weft --from architectures/model-gateway-host.yaml --binding fixtures/weft/model-gateway-host.binding.yaml`
(exit 0, 17 mapped, 0 refused). Its gateway and pool are process daemons, and their command and
environment_files come from the binding. weft vendors cloudspec's blocks at 00cddb2. Between 00cddb2
and 2dd4ca8, cloudspec changed these blocks:
- added blocks/8-services/credentials.yaml (domain cloud.credentials);
- changed blocks/6-platform/secrets.yaml (delete and destroy, rotation deadlines, MoveSecret,
  retiring a backend);
- added CredentialMemberId and CredentialSessionId to blocks/0-protocols/shared.yaml;
- changed blocks/13-actors/actors.yaml;
- listed the new domain in blocks/ess-inputs.yaml and blocks/system.yaml;
- added 49 scenarios.

cloudspec asks weft to vendor blocks at 2dd4ca8 together with the golden.

## Outcome

1. `task vendor-update REV=2dd4ca8c4a59fbb6a54395442654db6f5735ec90` has run and
   `tools/check-vendor-lock.sh` passes. weft's own files, its generated code and its tests follow
   the vendored members.
2. `tests/fixtures/cloudspec/goldens.lock` names 2dd4ca8 and holds
   `model-gateway-host.submission.json`. The goldens test reads that file. weft applies both process
   parts, using the commands from the binding.
3. The new members of the secrets domain that weft does not serve are generated stubs that answer
   501, and the story lists them.

## Scope

`ess/`, `product/cloud/crates/`, `tests/fixtures/cloudspec/`, `quality/spec-diff-acknowledgements.json`,
`website/docs/`.

## Acceptance

1. `tools/check-vendor-lock.sh` exits 0.
2. `slot --timeout 30m sh -c 'tools/test-setup.d/10-generated.sh && task check'` exits 0.
3. A test plans the golden `model-gateway-host` submission. It reads two process workloads, gateway
   and pool, each with the command the binding names.
