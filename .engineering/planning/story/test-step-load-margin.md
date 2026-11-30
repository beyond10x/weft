---
format: aep.planning-md/3
id: story:test-step-load-margin
kind: story
status: implemented
title: The gate's test step ends under 60 s at an effective parallelism of 2
relations:
- decomposes: epic:kpi-ratchet
- serves: vision:weft
scope:
- confidence: cited
  path: .config/nextest.toml
- confidence: cited
  path: Taskfile.yml
- confidence: cited
  path: product/cloud/crates/weft-testkit/
- confidence: cited
  path: tools/check.d/
revision: 8
transitions:
- {from: "draft", to: "proposed", at: "2026-11-30T02:06:41Z", actor: "human:operator", revision: 6}
- {from: "proposed", to: "active", at: "2026-11-30T02:06:41Z", actor: "human:operator", revision: 7, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-30T05:14:31Z", actor: "human:operator", revision: 8, decided_on: {"recorded":{"test_result":1,"approval":2}}}
---
## Found

2026-11-30: the test step of weft's gate (cargo nextest over the workspace, about 535 tests) took
11.8 s (batch 47), 37 s and 68 s (batch 48) and stopped at its 120 s limit after 502 of 537 tests
(story cloudspec-pin-8d47f02): its summed test times, 117.5 s, equalled the wall time, so the tests
ran at an effective parallelism of about 1 while build-1d was over slot's CPU pressure mark (24 %
against 20 %). No test failed on its own.

## Outcome

1. The ten tests with the most CPU time are named with their CPU time (not wall time), measured
   on a quiet and on a loaded node.
2. The test step's summed CPU time falls so that the step ends under 60 s at an effective
   parallelism of 2: each of those tests either makes its expensive product once per run (the
   rule "an expensive product is made once") or is split.
3. The step prints its summed test time beside its wall time, so a load-bound run is told from a
   slow test.

## Scope

`product/cloud/crates/weft-testkit/`, `product/cloud/crates/*/tests/`, `.config/nextest.toml`,
`tools/check.d/`, `Taskfile.yml`.

## Acceptance

1. The measured table of the ten largest tests by CPU time, before and after.
2. The summed test time of the step after the change is at most 120 s divided by 2.
3. `slot --tokens 7 --timeout 30m sh -c 'tools/test-setup.d/10-generated.sh && task check'` exits 0.
