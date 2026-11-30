---
format: aep.planning-md/3
id: story:console-ux-timer-waits
kind: story
status: implemented
title: 'Console ux: the screen-only user waits for the page''s state, not a timer'
relations:
- decomposes: epic:kpi-ratchet
- serves: vision:weft
scope:
- confidence: cited
  path: product/console/ux/
revision: 5
transitions:
- {from: "draft", to: "proposed", at: "2026-11-30T05:15:25Z", actor: "human:operator", revision: 3}
- {from: "proposed", to: "active", at: "2026-11-30T05:15:26Z", actor: "human:operator", revision: 4, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-30T06:22:59Z", actor: "human:operator", revision: 5, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Found

2026-11-30, after story screen-only-ratchet-flake fixed the docs site's harness: the console's ux
harness (`product/console/ux/`) has the same two waits that end on a timer instead of the page's
state.

- `page.ts` settle: the wait for the page's ready mark and the absence of its not-ready mark
  ignores its 10 s timeout (`.catch(() => undefined)`), so a page whose reads did not answer is
  measured as settled.
- `bot.ts`: after a click on the task's route, the screen-only user waits at most 1 s for the
  result's text (a toast) and then reads the page once; a toast drawn later is recorded as a
  different glance or as "not on the route", and the counts the ratchet holds change.

No console ratchet failure is recorded yet; the docs site's failed batch 48's gate under load with
the same pattern.

## Outcome

1. settle throws, naming the marks, when the ready wait times out.
2. The screen-only user waits for the result's text or for a state that shows the click failed,
   and throws after 10 s; a failed wait is a red test with its reason, not a changed count.
3. Harness tests prove both: the page's reads held back and the toast drawn late.

## Scope

`product/console/ux/`.

## Acceptance

1. Each new harness test fails with the old waits and passes with the new ones.
2. 10 consecutive console ux runs give the same screen-only values for every scenario.
3. `slot --tokens 7 --timeout 30m sh -c 'export TEST_STEP_THREADS=6; tools/test-setup.d/10-generated.sh && task check'` exits 0.
