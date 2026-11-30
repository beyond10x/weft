---
format: aep.planning-md/3
id: story:docs-site-ux-tokens
kind: story
status: implemented
title: task check gives the docs-site ux suite the slots its browser workers use
relations:
- decomposes: epic:docs-fidelity
- serves: vision:weft
scope:
- confidence: cited
  path: AGENTS.md
- confidence: cited
  path: Taskfile.yml
- confidence: cited
  path: docs/
- confidence: cited
  path: tools/check.d/
- confidence: cited
  path: website/ux/
revision: 9
transitions:
- {from: "draft", to: "proposed", at: "2026-11-29T22:35:35Z", actor: "human:operator", revision: 7}
- {from: "proposed", to: "active", at: "2026-11-29T22:35:35Z", actor: "human:operator", revision: 8, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-30T01:36:32Z", actor: "human:operator", revision: 9, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Found

2026-11-29: the docs-site ux suite runs two Playwright workers and Chromium inside a gate that
holds one build slot. The same tree took 58.6 to 104 s against the suite's 105 s limit,
depending on the machine's load; batch 46's gate passed in 75 s only when run as
`slot --tokens 4`. Nothing in the repository says a gate needs that.

## Outcome

1. `task check` claims the slots the docs-site ux suite uses (one per Playwright worker plus one
   for the build and Chromium) itself, so a plain `slot --timeout 30m sh -c '... task check'`
   gives the suite the same CPU as `--tokens 4` did. If slot cannot claim more slots for a step
   inside a running job, the gate's documented command carries `--tokens` and AGENTS.md says why.
2. The suite's time on a loaded machine stays under 75 s.

## Scope

`Taskfile.yml`, `tools/check.d/`, `website/ux/`, `website/playwright.config.*`, `AGENTS.md`,
`docs/`.

## Acceptance

1. Two gate runs with the documented command while other jobs run: the docs-site ux line reports
   under 75 s both times.
2. `slot --timeout 30m sh -c 'tools/test-setup.d/10-generated.sh && task check'` (or the documented
   command) exits 0.
