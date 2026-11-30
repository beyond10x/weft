---
format: aep.planning-md/3
id: story:node-endpoints-expose
kind: story
status: archived
title: The node publishes and withdraws a workload's ports (the endpoints port)
relations:
- decomposes: epic:model-gateway
- serves: vision:weft
revision: 3
transitions:
- {from: "draft", to: "archived", at: "2026-11-30T07:06:02Z", actor: "human:operator", revision: 3}
---
## Superseded

Superseded by `story:ports-node-endpoints-local` (2026-11-30, the revision of epic
`container-runtime`): its outcome 1 (expose and withdraw a declared port on a host address) is the
`expose` and `withdraw` of that story, which also carries `tunnel`, `local_endpoint`,
`allow_egress` and the checks. The reach of a contract port between linked workloads, which this
story did not promise, is `story:container-contract-ports`. Kept for its history; it is no longer
an item of epic `container-runtime`.


## Found

weft serves the `endpoints` runtime port only in part: the node observes that a workload's ports
listen (`product/cloud/crates/weft-platform/src/ports.rs:1-7`); it has no expose, withdraw, tunnel
or allow_egress. The model-gateway architectures need `gateway.ports` and `pool.ports` (cloudspec
`ports`, both variants).

## Outcome

1. The node publishes a workload's declared port on the host address the placement names and
   withdraws it when the workload stops, through an `endpoints` adapter in weft-platform.
2. cloudspec's list of what weft serves moves `endpoints` from partial to served, with file:line.

## Scope

`product/cloud/crates/weft-platform/`, `product/cloud/crates/weft-agent/`.
