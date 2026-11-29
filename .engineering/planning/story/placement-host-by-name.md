---
format: aep.planning-md/3
id: story:placement-host-by-name
kind: story
status: draft
title: The apply route matches a host placement by node name, as PlanFromSource does
relations:
- decomposes: epic:model-gateway
- serves: vision:weft
scope:
- confidence: cited
  path: product/cloud/crates/weft-bin/src/cloudspec_apply.rs
- confidence: cited
  path: product/cloud/crates/weft-testkit/tests/
- confidence: cited
  path: tools/local-weft.sh
revision: 4
---
## Found

The local run of model-gateway-host on 2026-11-29 found two placement defects. cloudspec's
architecture places a scope with `placement: {host: workstation}`, and cloudspec's specification
says a host placement names the node.
- PlanFromSource checks the host against the node's name.
- The apply route matches it against the node's id
  (`product/cloud/crates/weft-bin/src/cloudspec_apply.rs:1149`) and refuses a name as
  `UnknownPlacementHost`.

`tools/local-weft.sh apply` works around this by writing a copy of the architecture placed on the
node's id.

## Outcome

1. The apply route matches a host placement against the node name, as PlanFromSource does.
2. `tools/local-weft.sh apply` no longer rewrites the architecture.

## Scope

`product/cloud/crates/weft-bin/src/cloudspec_apply.rs`, `product/cloud/crates/weft-testkit/tests/`,
`tools/local-weft.sh`.

## Acceptance

1. A test applies a submission whose scope is placed on a node's name and reads its parts placed on
   that node. A name no node has is refused `UnknownPlacementHost`.
2. The gate exits 0.
