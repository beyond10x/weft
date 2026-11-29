---
format: aep.planning-md/3
id: story:docs-unslop
kind: story
status: implemented
title: The hand-written documentation pages read plainly; README states the current status
relations:
- serves: vision:weft
scope:
- confidence: cited
  path: README.md
- confidence: cited
  path: website/docs/
revision: 5
transitions:
- {from: "draft", to: "proposed", at: "2026-11-28T22:32:15Z", actor: "human:operator", revision: 3}
- {from: "proposed", to: "active", at: "2026-11-28T22:32:15Z", actor: "human:operator", revision: 4, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-28T23:31:21Z", actor: "human:operator", revision: 5, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Found

The owner asked for the unslop-docs pass over weft's documentation (2026-11-28). The census of the
skill over `website/docs` before the pass: 53 semicolons, 18 parenthetical asides, 21 paragraphs
over 80 words, 16 bold-label or bold-term bullets. README.md says "No code exists yet", while the
run pages describe a control host and node agent built from source.

## Outcome

1. The hand-written pages of `website/docs/` lose the markers the census counts, with no fact,
   command, number, link, admonition or Planned caption removed; generated pages are unchanged.
2. README.md states the current status.

## Scope

`website/docs/`, `README.md`.

## Acceptance

1. `facts.sh --diff` of the skill reports no fact removed on any page.
2. `task docs-check` and `task docs-site` exit 0; the five reader-scenario truth texts stay on
   their pages; the ux ratchet reports 0 violations.
