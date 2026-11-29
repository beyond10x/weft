---
format: aep.planning-md/3
id: story:failed-instance-releases-placement
kind: story
status: implemented
title: An instance that fails or ends unknown releases its placement, so the node's capacity comes back
relations:
- decomposes: epic:walking-skeleton
- serves: vision:weft
scope:
- confidence: cited
  path: product/cloud/crates/weft-agent/
- confidence: cited
  path: product/cloud/crates/weft-bin/
- confidence: cited
  path: product/cloud/crates/weft-impl/src/behaviours/
- confidence: cited
  path: product/cloud/crates/weft-impl/src/bindings/
- confidence: cited
  path: product/cloud/crates/weft-testkit/tests/
- confidence: cited
  path: tools/synth-input.sh
- confidence: cited
  path: tools/test-generated.sh
revision: 11
transitions:
- {from: "draft", to: "proposed", at: "2026-11-29T16:21:55Z", actor: "human:operator", revision: 6}
- {from: "proposed", to: "active", at: "2026-11-29T16:21:55Z", actor: "human:operator", revision: 7, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-29T17:12:11Z", actor: "human:operator", revision: 11, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Found

Redeploy of the local weft on main 35bc606, 2026-11-29: after apply, the new gateway, pool and
local-models instances stayed `Pending`. Every `PlaceInstance` answered 502 `no-capacity`: 20
placement decisions were `Bound` on the one node, 18 of them of instances in state `Failed`. Those
18 held the node's capacity. `ReleasePlacement` as Scheduler answered `released` for all 18, and
the three parts started within seconds.

The node agent had reported those instances `ended: unknown-workload` after the control host
restarted. cloudspec releases a placement on `weft.nodes.AssignmentEnded` and
`weft.nodes.AssignmentReleased` (components.yaml edges r2 and r3); a path that moves an instance
to `Failed` without one of those events leaves its decision `Bound`.

## Outcome

1. Find each path by which an instance reaches `Failed` or `Exited` while its decision stays
   `Bound`, starting with the agent's `unknown-workload` end.
2. On each such path the placement is released (through the existing edges, or a gap sent to
   cloudspec when the spec has no event for it).
3. A state that already holds such decisions recovers on start or on the next placement, without
   an operator's `ReleasePlacement`.

## Scope

`product/cloud/crates/weft-impl/src/behaviours/`, `product/cloud/crates/weft-bin/`,
`product/cloud/crates/weft-agent/`, `product/cloud/crates/weft-testkit/tests/`.

## Acceptance

1. A test, red first: an instance whose assignment ends as `unknown-workload` leaves no `Bound`
   decision, and a second instance with the same claims is placed on the same node.
2. A test: a state with a `Bound` decision of a `Failed` instance places a new instance after a
   restart.
3. `slot --timeout 30m sh -c 'tools/test-setup.d/10-generated.sh && task check'` exits 0.
