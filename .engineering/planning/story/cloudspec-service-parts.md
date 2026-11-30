---
format: aep.planning-md/3
id: story:cloudspec-service-parts
kind: story
status: draft
title: A cloudspec service part applies as a long-running workload
relations:
- decomposes: epic:model-gateway
- serves: vision:weft
- decomposes: epic:container-runtime
revision: 1
---
## Found

weft's apply takes only `snippet` and `process` parts (`product/cloud/crates/weft-bin/src/cloudspec_apply.rs`
profiles at :144 and :166); a `service` part defines no workload, and cloudspec refuses it for weft
as `weft_service_unsupported` (model-gateway target architecture, gateway part).

## Outcome

1. A `service` part applies as a long-running workload with its own profile (shape, restart, ports,
   environment), placed and run as a host process like `process`, or under the isolation the
   profile names.
2. cloudspec stops refusing `service` for weft once weft serves it; the goldens show it.

## Scope

`product/cloud/crates/weft-bin/src/cloudspec_apply.rs`, `product/cloud/crates/weft-testkit/tests/`.
