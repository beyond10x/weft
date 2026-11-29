---
format: aep.planning-md/3
id: story:console-ux-loop
kind: story
status: implemented
title: 'The console gets the fast loop of the UI iteration loop: layout contract, screen-only user, ratchet'
relations:
- serves: vision:weft
scope:
- confidence: cited
  path: AGENTS.md
- confidence: cited
  path: Taskfile.yml
- confidence: cited
  path: product/console/package.json
- confidence: cited
  path: product/console/playwright.ux.config.ts
- confidence: cited
  path: product/console/ux/
revision: 5
transitions:
- {from: "draft", to: "proposed", at: "2026-11-28T22:23:53Z", actor: "human:operator", revision: 3}
- {from: "proposed", to: "active", at: "2026-11-28T22:23:53Z", actor: "human:operator", revision: 4, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-29T00:56:42Z", actor: "human:operator", revision: 5, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Found

The console (`product/console/`, the account and operator apps) has 12 Playwright tests in
`e2e/consoles.spec.ts`: axe (WCAG 2 A and AA) on each page at one size, dark theme on the home
pages, overflow at 390 px, keyboard paths for the drawer and dialogs. It has no layout contract
over every page, size and theme, no screen-only user, and no ratchet: a merge may make a measured
value worse and nothing fails. The documentation site has all three in `website/ux/`
(adapter, L2/L3 specs, `baseline.json`, `ratchet.ts`). Ordered by the owner as a UI iteration loop
on the console.

## Outcome

1. `product/console/ux/` holds the fast loop of the UI iteration loop for both apps, in
   TypeScript: one adapter file (pages from `ui/*.ui.yaml` and the fixtures, gating viewports
   1280x720 and 390x844, measured-only 1440x900 and 768x1024, themes light and dark, the
   always-visible elements: the app header, the navigation or its drawer button, the account
   menu), so the core imports nothing from the console's source.
2. L2 layout contract at every gating viewport and theme, on every page: no horizontal page scroll
   and no element running past its box (a table that scrolls inside its own region with a visible
   cue is allowed); the always-visible elements fully inside the viewport, not covered at their
   centre; axe-core with tags `wcag2a, wcag2aa, wcag21a, wcag21aa, wcag22aa` reports 0 serious or
   critical violations; text cut off only where its full value is available (title or tooltip).
3. L3 screen-only user: deterministic code, no model; it uses only controls fully in view and not
   covered, found by accessible role and name, one action per click or key press. Tasks over the
   fixture data, at least: open a named service from account home, find the alert rule that fired
   for a workload, run one row action and see its result, find a host on the operator app. Each
   task records `screen_only.actions`, `screen_only.looks` and `layout_shift`.
4. `product/console/ux/baseline.json` in the shape of `website/ux/baseline.json`; a ratchet command
   fails on a worse value beyond its tolerance, an improvement not written in, a missing value, and
   a baseline made worse without a decision id compared with the baseline on `origin/main`.
5. `task check` runs the loop (a task of its own named in the gate), and CI runs it the same way.

## Scope

`product/console/ux/`, `product/console/playwright.ux.config.ts`, `product/console/package.json`,
`Taskfile.yml`, `AGENTS.md`. Fixes of a page or style that a gate finds go in
`product/console/src/` and are listed in the report.

## Acceptance

1. `slot --timeout 30m sh -c 'tools/test-setup.d/10-generated.sh && task check'` exits 0 and runs
   the console ux task; each ux test ends within 60 s and the ux step within 120 s.
2. Each gate goes red on a planted defect on a scratch branch, then green without it: a fixed-width
   element wider than 390 px, the account menu covered, a colour pair failing contrast, a
   screen-only task whose control is moved out of view.
3. `node ux/ratchet.ts` exits 1 with one baseline value lowered by hand and 0 on the committed file.
