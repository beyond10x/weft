---
format: aep.planning-md/3
id: story:test-control-host-start
kind: story
status: proposed
title: 'A test control host starts cheaply: summed test time at most 60 s at a width of 6'
relations:
- decomposes: epic:kpi-ratchet
- serves: vision:weft
- depends_on: story:test-step-timer-waits
scope:
- confidence: cited
  path: product/cloud/crates/weft-testkit/
revision: 3
transitions:
- {from: "draft", to: "proposed", at: "2026-11-30T05:07:18Z", actor: "human:operator", revision: 3}
---
## Found

2026-11-30, story test-step-timer-waits: after the harness timers were lowered the root
workspace's tests sum 85.8 to 94.6 s at a width of 6 (wall 14.6 to 16 s). About 31 s of that is
462 tests under 0.3 s each: each starts a control host of its own, sends its commands and waits
for ticks. The rest waits on values the tests need at their product value (substrate's 1 s
minimum lease, the workload grammar's whole seconds, the exec test's 1088 events) and on the
200 ms tick of six restart tests (a known race in substrate_restart).

## Outcome

1. The cost of one control host start in a test is measured (CPU and wall) and its parts named.
2. The largest part is cut: made once per test binary run where tests do not share state, or
   made cheaper in the harness.
3. The race that holds the restart tests at 200 ms is fixed with a test, and those tests run at
   the harness tick.

## Scope

`product/cloud/crates/weft-testkit/`, `product/cloud/crates/*/tests/`.

## Acceptance

1. The measured cost of one control host start, before and after.
2. The step's printed summed test time is at most 60 s at a width of 6.
3. `slot --tokens 7 --timeout 30m sh -c 'export TEST_STEP_THREADS=6; tools/test-setup.d/10-generated.sh && task check'` exits 0.
