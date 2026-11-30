---
format: aep.planning-md/3
id: story:runpod-pod-grant-digest
kind: story
status: implemented
title: A pod grant of the local weft writes the architecture digest again
relations:
- decomposes: epic:model-gateway
- serves: vision:weft
scope:
- confidence: cited
  path: tools/check.d/47-local-weft-selftest.sh
- confidence: cited
  path: tools/local-weft.sh
revision: 6
transitions:
- {from: "draft", to: "proposed", at: "2026-11-29T22:35:31Z", actor: "human:operator", revision: 4}
- {from: "proposed", to: "active", at: "2026-11-29T22:35:32Z", actor: "human:operator", revision: 5, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-30T01:36:31Z", actor: "human:operator", revision: 6, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Found

2026-11-29, the first live apply of the local weft with a Runpod pod in the providers file: the
control host refused the submission, 422 DigestMismatch. tools/local-weft.sh (pod_grants, stories
runpod-key-to-gateway and runpod-pod-command) adds the grants of the Runpod key and the pod's
key_secret to the gateway part after cloudspec wrote the submission, and leaves
digests.architecture as cloudspec computed it before. The self-test's control host is a stub that
does not check digests.

## Outcome

1. After pod_grants adds a grant, digests.architecture is the SHA-256 of the architecture's
   canonical JSON (keys sorted, no white space), the value the control host checks.
2. The live apply with a pod naming key_secret is accepted.

## Scope

`tools/local-weft.sh`, `tools/check.d/47-local-weft-selftest.sh`.

## Acceptance

1. The self-test checks the digest after an apply with a pod naming key_secret; red before the
   change, green after.
2. `tools/local-weft.sh apply` on the local weft with a pod in the providers file is not refused.
3. `slot --tokens 4 --timeout 30m sh -c 'tools/test-setup.d/10-generated.sh && task check'` exits 0.
