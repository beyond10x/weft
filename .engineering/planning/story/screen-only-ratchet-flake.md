---
format: aep.planning-md/3
id: story:screen-only-ratchet-flake
kind: story
status: implemented
title: The screen-only user's counts are the same on every run of the same tree
relations:
- decomposes: epic:docs-fidelity
- serves: vision:weft
- depends_on: story:docs-site-ux-tokens
scope:
- confidence: cited
  path: tools/docs-site.sh
- confidence: cited
  path: website/playwright.config.ts
- confidence: cited
  path: website/ux/
revision: 7
transitions:
- {from: "draft", to: "proposed", at: "2026-11-30T01:35:12Z", actor: "human:operator", revision: 5}
- {from: "proposed", to: "active", at: "2026-11-30T01:35:12Z", actor: "human:operator", revision: 6, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-30T02:59:55Z", actor: "human:operator", revision: 7, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Found

2026-11-30, batch 48's gate: the docs-site ux ratchet failed with `worse validate
screen_only.actions: 5 > 3` and `screen_only.looks: 6 > 4`; the docs-site step alone on the same
tree right after: 0 violations. The only website change of the batch was text on
website/docs/run/providers.md, which the validate scenario does not visit. Story
docs-site-ux-tokens recorded one 6-worker run that passed all 117 tests and exited 1 with its log
lost. The suite has run 6 Playwright workers locally since that story.

## Outcome

1. The cause is named with evidence: the screen-only user's counts of the validate scenario (or
   any scenario) differ between runs of the same tree; which input differs (load timing, viewport,
   search index readiness, worker sharing, an element found before the page settled).
2. The screen-only user's counts are the same on every run of the same tree: 10 runs of the
   docs-site ux suite with 6 workers on the loaded host give identical screen_only values for
   every scenario.
3. A regression test pins the cause.

## Scope

`website/ux/`, `website/playwright.config.ts`, `tools/docs-site.sh`.

## Acceptance

1. 10 consecutive `slot --tokens 7 --timeout 15m task docs-site` runs: 0 ratchet violations, and the
   screen_only values of each scenario identical across the runs (printed side by side).
2. A test that fails with the cause put back.
3. `slot --tokens 7 --timeout 30m sh -c 'tools/test-setup.d/10-generated.sh && task check'` exits 0.
