---
format: aep.planning-md/3
id: story:formation-edit-commands
kind: story
status: implemented
title: The account console removes a component and a link of a formation and reads its links, border and workloads
relations:
- decomposes: epic:consoles
- serves: vision:weft
scope:
- confidence: cited
  path: product/cloud/crates/weft-impl/src/behaviours/
- confidence: cited
  path: product/cloud/crates/weft-testkit/tests/
- confidence: cited
  path: product/console/
revision: 7
transitions:
- {from: "draft", to: "proposed", at: "2026-11-29T14:14:09Z", actor: "human:operator", revision: 5}
- {from: "proposed", to: "active", at: "2026-11-29T14:14:09Z", actor: "human:operator", revision: 6, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-29T15:25:35Z", actor: "human:operator", revision: 7, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Found

The account console (product/console/ui/account.ui.yaml) calls RemoveComponent (:294) and RemoveLink
(:341) and reads FormationLinks (:334), FormationBorder and FormationWorkloads. weft's control host
answers each with 501 (no behaviour file under weft-impl/src/behaviours/, so build.rs writes the
Unimplemented stub). The pairs add_component.rs, add_link.rs and add_to_border.rs exist.

## Outcome

1. RemoveComponent, RemoveLink and RemoveFromBorder have behaviours with the guards and effects of
   ess/cloud/9-composition/architecture.yaml, modelled on their add_* pairs.
2. The views FormationLinks, FormationBorder and FormationWorkloads answer 200 with their rows.
3. The account console's formation page removes a component and a link and shows the three views
   without an error.

## Scope

`product/cloud/crates/weft-impl/src/behaviours/`, `product/cloud/crates/weft-testkit/tests/`,
`product/console/`.

## Acceptance

1. A test adds a component and a link, removes each, and reads the removal events and the rows gone;
   each refusal of the spec has a test.
2. A test reads each of the three views with 200 and the rows of a formation.
3. A Playwright test removes a link on the account console's formation page.
4. `slot --timeout 30m sh -c 'tools/test-setup.d/10-generated.sh && task check'` exits 0.
