---
format: aep.planning-md/3
id: story:cloudspec-goldens-stop-rule
kind: story
status: implemented
title: 'cloudspec goldens at 5aa070f: the stop rule reaches weft'
relations:
- serves: vision:weft
scope:
- confidence: cited
  path: product/cloud/crates/weft-cloudspec/tests/
- confidence: cited
  path: product/cloud/crates/weft-testkit/tests/
- confidence: cited
  path: tests/fixtures/cloudspec/
revision: 5
transitions:
- {from: "draft", to: "proposed", at: "2026-11-28T22:31:16Z", actor: "human:operator", revision: 3}
- {from: "proposed", to: "active", at: "2026-11-28T22:31:16Z", actor: "human:operator", revision: 4, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-28T23:41:55Z", actor: "human:operator", revision: 5, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Found

cloudspec main 5aa070f (cloudspec#38) maps a workload's stop rule to weft: a grace over 10 s and
kill mixed now reach the submission; kill main stays refused as `weft_stop_unsupported`.
`fixtures/weft/process.submission.json` changed to sha256 d68fdb46c768975cd89967016f1e98093b9aec94df0f435bfccddcd6400349a7
(45 mapped paths to 46); host-daemon, snippet, workload-config and workstation are unchanged from
0319367. weft serves the stop grace since story host-stop-grace.

## Outcome

1. `tests/fixtures/cloudspec/goldens.lock` names cloudspec 5aa070f and the new process digest; the
   process golden is the file of that commit.
2. The process golden applies on weft with its stop rule: the workload's stop grace and kill scope
   in the applied record equal the golden's; nothing cloudspec still refuses reaches a workload.
3. `tools/slow.d/30-cloudspec-goldens.sh` exits 0 against 5aa070f.

## Scope

`tests/fixtures/cloudspec/`, `product/cloud/crates/weft-testkit/tests/`,
`product/cloud/crates/weft-cloudspec/tests/`.

## Acceptance

1. The golden tests fail against the 0319367 process file with the new lock, and pass with the
   5aa070f file.
2. `slot --timeout 30m sh -c 'tools/test-setup.d/10-generated.sh && task check'` exits 0.
