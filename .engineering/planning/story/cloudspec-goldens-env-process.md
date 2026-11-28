---
format: aep.planning-md/3
id: story:cloudspec-goldens-env-process
kind: story
status: implemented
title: 'goldens.lock moves to cloudspec 73bb2b4: host-daemon changed, process and workload-config goldens added'
relations:
- decomposes: epic:cloudspec-submission
- serves: vision:weft
scope:
- confidence: cited
  path: product/cloud/crates/weft-cloudspec/tests/
- confidence: cited
  path: product/cloud/crates/weft-testkit/tests/cloudspec_goldens.rs
- confidence: cited
  path: tests/fixtures/cloudspec/
revision: 6
transitions:
- {from: "draft", to: "proposed", at: "2026-11-28T18:36:14Z", actor: "human:operator", revision: 2, decided_on: {"recorded":{"approval":1}}}
- {from: "proposed", to: "active", at: "2026-11-28T18:36:14Z", actor: "human:operator", revision: 3, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-28T20:16:11Z", actor: "human:operator", revision: 6, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Epic

Decomposes `epic:cloudspec-submission`. cloudspec main 4510b4a84028cf428b28ef1f9cd3c8deea9b3d8b
(after cloudspec#27, 73bb2b4, and its placement change) maps environment, arguments, process workloads, placement and `per` in its weft target, after weft main
gained `story:workload-environment-and-args` and `story:slot-node-process`. Its weft goldens changed:
`host-daemon.submission.json` (now sha256 dcc9094382e1632b6d4dea64977ae6a41907ab4f3d6cfb86a8c7223c3b6207de)
and two new ones, `process.submission.json` (f108204adff67e6842a2865659f49e9f0f02b4f7a52654eb8577abd9baa478f2)
and `workload-config.submission.json` (bb92833358e73bec3e12aea389c0e395f328c37d7f6e42bc42ec811397916a78);
`snippet` and `workstation` are unchanged. The vendored blocks pin (CLOUDSPEC_REV) is not part of
this story.

## Outcome

1. `tests/fixtures/cloudspec/` holds the five goldens at cloudspec 4510b4a, and `goldens.lock` names
   that commit and each file's sha256.
2. weft-cloudspec's golden tests read all five; the counts each test expects (refused constructs per
   golden, as in accept.rs) follow the new files.
3. A control-host test applies `process.submission.json`'s plan and reads one Daemon workload with
   the part's command, environment and run_as; `workload-config.submission.json` is submitted and
   planned, and what it maps reaches the workload.

## Scope

`tests/fixtures/cloudspec/`, `product/cloud/crates/weft-cloudspec/tests/`,
`product/cloud/crates/weft-testkit/tests/` (one test file and its mod line).

## Acceptance

1. `tools/slow.d/30-cloudspec-goldens.sh` exits 0 (fetches cloudspec at the locked commit; run it
   outside the test step).
2. `slot --timeout 30m sh -c 'tools/test-setup.d/10-generated.sh && task check'` exits 0.
