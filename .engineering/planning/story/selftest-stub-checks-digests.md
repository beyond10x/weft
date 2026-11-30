---
format: aep.planning-md/3
id: story:selftest-stub-checks-digests
kind: story
status: implemented
title: The local-weft self-test's control host refuses a submission with stale digests
relations:
- decomposes: epic:model-gateway
- serves: vision:weft
- depends_on: story:runpod-pod-grant-digest
scope:
- confidence: cited
  path: tools/check.d/
revision: 5
transitions:
- {from: "draft", to: "proposed", at: "2026-11-29T22:35:33Z", actor: "human:operator", revision: 3}
- {from: "proposed", to: "active", at: "2026-11-29T22:35:34Z", actor: "human:operator", revision: 4, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-30T01:36:32Z", actor: "human:operator", revision: 5, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Found

2026-11-29: tools/local-weft.sh changed the submission after cloudspec wrote it and left its
digests stale; the control host refused it (DigestMismatch). The local-weft self-test passed
(45, then 47 cases) because its control host is a stub that accepts any submission.

## Outcome

1. The self-test's stub of POST /cloudspec/submissions answers 422 {"refusal":"DigestMismatch"}
   when digests.architecture or digests.binding is not the SHA-256 of that member's canonical JSON
   (keys sorted, no white space), as the control host does.
2. Every self-test fixture submission carries correct digests, so a case that changes a
   submission without writing its digest fails.

## Scope

`tools/check.d/47-local-weft-selftest.sh`, `tools/check.d/` fixtures of that self-test.

## Acceptance

1. A self-test case: a submission with a stale architecture digest is refused by the stub and the
   apply exits non-zero; red if the stub accepts it.
2. With the digest write of story runpod-pod-grant-digest removed, the self-test fails.
3. `slot --tokens 4 --timeout 30m sh -c 'tools/test-setup.d/10-generated.sh && task check'` exits 0.
