---
format: aep.planning-md/3
id: story:parity-refusals-in-spec
kind: story
status: draft
title: The parity refusals of an architecture run on the node are specification outcomes
relations:
- decomposes: epic:slot-node-daemon
- serves: vision:weft
- depends_on: story:slot-node-single-rules
revision: 1
---
## Found

`story:slot-node-single-rules` implemented the parity refusals of an architecture run on the node as
a table in code (`parity_refusals`), not as outcomes in the specification. The conformance suite
therefore does not oblige them.

## Outcome

1. Each parity refusal is a named outcome of the command that refuses it in `ess/`, and the code
   table is replaced by the generated contract.

## Scope

`ess/`, `product/cloud/crates/weft-impl/src/behaviours/`, `quality/spec-diff-acknowledgements.json`.

## Acceptance

1. `ess specify validate --path ess --strict-requires` exits 0; the synthesized scenarios include
   one per parity refusal.
2. `slot --timeout 30m sh -c 'tools/test-setup.d/10-generated.sh && task check'` exits 0.
