---
format: aep.planning-md/3
id: story:docs-site-ux-budget
kind: story
status: implemented
title: 'The docs-site ux suite ends under 75 s: the provider sections get a page of their own'
relations:
- decomposes: epic:docs-fidelity
- serves: vision:weft
scope:
- confidence: cited
  path: docs/
- confidence: cited
  path: website/data/
- confidence: cited
  path: website/docs/run/
- confidence: cited
  path: website/ux/
revision: 8
transitions:
- {from: "draft", to: "proposed", at: "2026-11-29T21:27:08Z", actor: "human:operator", revision: 6}
- {from: "proposed", to: "active", at: "2026-11-29T21:27:08Z", actor: "human:operator", revision: 7, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-29T22:46:06Z", actor: "human:operator", revision: 8, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Found

Batch 46's gate, 2026-11-29: the docs-site ux suite stopped at its 105 s limit (111 passed, 5 did
not run, ratchet not run). The slowest page test was docs-run-control-host-and-node at 14.1 s; the
page has 896 lines and 19 headings, and every Runpod and gateway story of the day added a section to
it. The same suite took 60 to 88 s on the gates before (batches 42 to 45) and stopped at 105 s once
before (story cloudspec-pin-3f39b49 under load).

## Outcome

1. The provider sections of website/docs/run/control-host-and-node.md (the providers file, Claude
   members, Runpod pods, scale_down, the Runpod command, keys) move to a page of their own under
   website/docs/run/, linked from the original page; no fact, command or link is lost.
2. No single page test of the docs-site ux suite takes over 8 s on the local gate, and the suite
   ends under 75 s, so a loaded machine keeps it under the 105 s limit.
3. The suite prints its ten slowest tests as today; the new page is in the screen-only user's page
   list and the baseline gets its values in the same change.

## Scope

`website/docs/run/`, `website/sidebars.*`, `website/ux/`, `website/data/`, `docs/`.

## Acceptance

1. `slot --timeout 15m task docs-site` exits 0; the ux line reports under 75 s and no page test over
   8 s.
2. The docs checks (dead links, claims) pass.
3. `slot --timeout 30m sh -c 'tools/test-setup.d/10-generated.sh && task check'` exits 0.
