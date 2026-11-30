---
format: aep.planning-md/3
id: story:test-step-timer-waits
kind: story
status: implemented
title: 'The tests wait on lowered harness timers, not product timers: summed test time at most 60 s'
relations:
- decomposes: epic:kpi-ratchet
- serves: vision:weft
- depends_on: story:test-step-load-margin
scope:
- confidence: cited
  path: product/cloud/crates/weft-testkit/
revision: 5
transitions:
- {from: "draft", to: "proposed", at: "2026-11-30T03:45:10Z", actor: "human:operator", revision: 3}
- {from: "proposed", to: "active", at: "2026-11-30T04:10:10Z", actor: "human:operator", revision: 4, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-30T05:14:32Z", actor: "human:operator", revision: 5, decided_on: {"recorded":{"test_result":1,"approval":2}}}
---
## Found

2026-11-30, story test-step-load-margin: the root workspace's tests spend about 33 to 41 s of CPU
in 113 to 365 s of summed test time. The rest is waiting on product timers the tests run at their
product values: whole-second idle and resume settings, the 1 s provider reload, the 3000 ms
redial, a 3 s grace, substrate's 1 s minimum lease, and the 1088-event setup of
`exec::a_process_runs_on_a_daemon_with_more_than_a_thousand_events` (21 to 25 s under load).
test-step-load-margin cut the test control hosts' tick to 50 ms and fixed waits to 10 ticks; its
acceptance 2 (summed test time at most 60 s) was not met.

## Outcome

1. Each of those timers is a setting the test harness can lower, with the product default
   unchanged, or the test that waits on it is shown to need the product value and says so.
2. The exec test's event setup is made once per run or shrunk to the count its assertion needs.
3. The summed test time of the step is at most 60 s on the build node at the gate's width.

## Scope

`product/cloud/crates/weft-testkit/`, `product/cloud/crates/*/tests/`, the crates that own the
timers (control host, agent, substrate client, provider reload).

## Acceptance

1. The table of the ten largest tests by summed time, before and after.
2. The step's printed summed test time is at most 60 s.
3. `slot --tokens 7 --timeout 30m sh -c 'export TEST_STEP_THREADS=6; tools/test-setup.d/10-generated.sh && task check'` exits 0.
