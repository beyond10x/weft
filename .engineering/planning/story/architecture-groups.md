---
format: aep.planning-md/3
id: story:architecture-groups
kind: story
status: implemented
title: CreateGroup and RemoveGroup have behaviours
relations:
- decomposes: epic:cloud-blocks
- serves: vision:weft
scope:
- confidence: cited
  path: product/cloud/crates/weft-impl/src/behaviours/
- confidence: cited
  path: product/cloud/crates/weft-testkit/tests/
revision: 6
transitions:
- {from: "draft", to: "proposed", at: "2026-11-29T14:14:10Z", actor: "human:operator", revision: 4}
- {from: "proposed", to: "active", at: "2026-11-29T14:14:10Z", actor: "human:operator", revision: 5, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-29T15:02:04Z", actor: "human:operator", revision: 6, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Found

CreateGroup and RemoveGroup (ess/cloud/9-composition/architecture.yaml:2541-2626) answer 501: no
behaviour file. The generator skips CreateGroup because of its name-taken row selector and
RemoveGroup because it reads several related rows (ess#283). No hand-written behaviour deletes a row
yet; the storage port has a delete (weft-impl/build.rs:285).

## Outcome

1. CreateGroup creates a Group and emits GroupCreated, refused name-taken as the spec says.
2. RemoveGroup deletes the Group and emits GroupRemoved, with every refusal of the spec.
3. Both follow the guard order of add_component.rs.

## Scope

`product/cloud/crates/weft-impl/src/behaviours/`, `product/cloud/crates/weft-testkit/tests/`.

## Acceptance

1. A test creates a group, reads it, creates a second with the same name and reads name-taken.
2. A test removes the group and reads GroupRemoved and the row gone; each other refusal has a test.
3. `slot --timeout 30m sh -c 'tools/test-setup.d/10-generated.sh && task check'` exits 0.
