---
format: aep.planning-md/3
id: story:node-endpoints-expose
kind: story
status: draft
title: The node publishes and withdraws a workload's ports (the endpoints port)
relations:
- decomposes: epic:model-gateway
- serves: vision:weft
- decomposes: epic:container-runtime
revision: 1
---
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
