---
format: aep.planning-md/3
id: story:test-step-under-load
kind: story
status: implemented
title: 'The test step stays within budget under load: the tests that slow down most are found and made event-driven'
relations:
- serves: vision:weft
scope:
- confidence: cited
  path: .config/nextest.toml
- confidence: cited
  path: product/cloud/crates/weft-platform/tests/
- confidence: cited
  path: product/cloud/crates/weft-testkit/tests/
revision: 6
transitions:
- {from: "draft", to: "proposed", at: "2026-11-28T18:57:04Z", actor: "human:operator", revision: 2, decided_on: {"recorded":{"approval":1}}}
- {from: "proposed", to: "active", at: "2026-11-28T18:57:04Z", actor: "human:operator", revision: 3, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-28T20:16:11Z", actor: "human:operator", revision: 6, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Found

The test step of `task check` ran between 13.5 s and 118.5 s on 2026-11-28 for the same ~270 tests
(build-1d: 14.6 s, 22.2 s, 24.3 s, 26.3 s, 52.9 s, 59.5 s, 81.2 s, 93.4 s; one run killed at the
120 s step limit at 274 of 276 tests). One existing test,
`weft-platform::main exec::a_process_runs_on_a_daemon_with_more_than_a_thousand_events`, took 23.8 s
in a local run and 1.9 s on build-1d. The slowest test in the killed run took 5.7 s, so the step's
time is spread over many tests that slow down together under CPU load, not one outlier. The budget
(`~/beyond10x/AGENTS.md` § Tests stay fast) is 120 s for the step under the load the gate actually
runs at; a step that crosses it under load is a defect.

## Outcome

1. The tests whose time grows most under load are named, with their time with the step's usual CPUs and
   with the step confined to 2 CPUs (`taskset -c 0,1`; no CPU hog is started on the shared machine).
2. Each of them waits on an event, not a fixed sleep or a poll interval that multiplies under load,
   or runs its expensive part once per run instead of once per test.
3. The step confined to 2 CPUs ends within 60 s, half the budget.

## Scope

`product/cloud/crates/weft-agent/tests/`, `product/cloud/crates/weft-platform/tests/`,
`product/cloud/crates/weft-testkit/`, `tools/test-step.sh` (only to print per-test times).

## Acceptance

1. A measurement table in the story's evidence: the ten tests with the largest growth, at usual CPUs and at 2 CPUs,
   before and after.
2. `slot --timeout 30m sh -c 'tools/test-setup.d/10-generated.sh && task test'` confined to 2
   CPUs: the step ends within 60 s, three runs in a row.
