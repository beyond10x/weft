---
format: aep.planning-md/3
id: story:console-ux-forge-parity
kind: story
status: implemented
title: The console's test browsers render with committed fonts; a bar value fits its column
relations:
- serves: vision:weft
scope:
- confidence: cited
  path: AGENTS.md
- confidence: cited
  path: product/console/playwright.config.ts
- confidence: cited
  path: product/console/playwright.ux.config.ts
- confidence: cited
  path: product/console/src/styles/app.css
- confidence: cited
  path: product/console/ux/
revision: 5
transitions:
- {from: "draft", to: "proposed", at: "2026-11-29T00:23:07Z", actor: "human:operator", revision: 3}
- {from: "proposed", to: "active", at: "2026-11-29T00:23:07Z", actor: "human:operator", revision: 4, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-29T00:56:42Z", actor: "human:operator", revision: 5, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Found

weft#50 (story console-ux-loop) went red in the forge's Gate (run 46204173168): L2 account-home and
account-usage, a bar value "1,088.64" 4 px past its box at 390x844, after a green local gate. The
build machine has the font Inter installed and the forge's runner does not.

## Outcome

1. A bar value fits its column at 390x844 whatever the font metrics.
2. The browsers of the console's ux and e2e runs render with committed fonts only, so the local
   gate renders text as the forge does.

## Scope

`product/console/src/styles/app.css`, `product/console/ux/`, `product/console/playwright.config.ts`,
`product/console/playwright.ux.config.ts`, `AGENTS.md`.

## Acceptance

1. With the layout fix reverted, the local ux run fails with the forge's findings; with it, it
   passes.
2. `slot --timeout 30m sh -c 'tools/test-setup.d/10-generated.sh && task check'` exits 0.
