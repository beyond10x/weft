---
format: aep.planning-md/3
id: story:terminal-instance-ends-assignment
kind: story
status: implemented
title: An instance that fails or exits ends its assignment without the node, so its placement is released
relations:
- decomposes: epic:walking-skeleton
- serves: vision:weft
- depends_on: story:failed-instance-releases-placement
scope:
- confidence: cited
  path: ess/5-runtime/
- confidence: cited
  path: ess/components.yaml
- confidence: cited
  path: product/cloud/crates/weft-agent/
- confidence: cited
  path: product/cloud/crates/weft-impl/src/behaviours/
- confidence: cited
  path: product/cloud/crates/weft-impl/src/bindings/
- confidence: cited
  path: product/cloud/crates/weft-testkit/tests/
- confidence: cited
  path: quality/spec-diff-acknowledgements.json
- confidence: cited
  path: tools/synth-input.sh
- confidence: cited
  path: tools/test-generated.sh
revision: 13
transitions:
- {from: "draft", to: "proposed", at: "2026-11-29T16:59:08Z", actor: "human:operator", revision: 11}
- {from: "proposed", to: "active", at: "2026-11-29T16:59:08Z", actor: "human:operator", revision: 12, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-29T18:17:41Z", actor: "human:operator", revision: 13, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Found

Story failed-instance-releases-placement releases a placement only through the node's
`InstanceObserved(Stopped)`: a node that records an instance's end (`RecordInstanceFailed`,
`RecordInstanceExited`) and never comes back keeps the decision `Bound` until its lease ends, and
weft runs no lease renewal or `ExpiredLeases` step.

cloudspec, 2026-11-29: PlacementDecision, EndAssignment, AssignmentEnded and ReleasePlacement are
weft's run-time records (D7 A; cloudspec blocks/6-platform/scheduling.yaml:13-15). cloud.workloads
publishes InstanceFailed and InstanceExited (also InstanceEvicted, InstanceWithdrawn) and binds
them to the service's live count (workloads.yaml:3150). Its suggestion: an edge in weft's spec
from InstanceFailed and InstanceExited to EndAssignment keyed by instance_id, refused harmlessly
when the assignment already ended; then a later Stopped of that instance is refused as already
ended.

## Outcome

1. weft's spec (`ess/components.yaml`, `ess/5-runtime/`) declares edges from
   `weft.workloads.InstanceFailed` and `weft.workloads.InstanceExited` to `EndAssignment` (or a
   command of weft's that ends the instance's Active assignment), keyed by `instance_id`, with the
   already-ended refusal dropped.
2. `InstanceObserved(Stopped)` of an instance whose assignment already ended is refused as
   already ended, not taken as a second end.
3. The agent's Stopped report from failed-instance-releases-placement stays as the repair for
   states recorded before the edge existed, or is removed when the edge covers them; the choice is
   written in the change.
4. If the edge needs a field cloudspec's events lack (node_id or an assignment id on
   InstanceFailed), the field is named to cloudspec, which adds it as Optional.

## Scope

`ess/components.yaml`, `ess/5-runtime/`, `product/cloud/crates/weft-impl/src/behaviours/`,
`product/cloud/crates/weft-impl/src/bindings/`, `product/cloud/crates/weft-agent/`,
`product/cloud/crates/weft-testkit/tests/`, `quality/spec-diff-acknowledgements.json`,
`tools/synth-input.sh`, `tools/test-generated.sh`.

## Acceptance

1. A test, red first: an instance recorded Failed on a node whose agent then disconnects leaves no
   `Bound` decision, and the next instance with the same claims is placed.
2. A test: a Stopped observation after the release is refused as already ended and changes nothing.
3. The spec validates; the spec diff check passes with its acknowledgements.
4. `slot --timeout 30m sh -c 'tools/test-setup.d/10-generated.sh && task check'` exits 0.
