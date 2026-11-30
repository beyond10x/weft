---
format: aep.planning-md/3
id: story:ess-system-runtime
kind: story
status: draft
title: A node runs an ess_system part through Spindle under substrate
relations:
- decomposes: epic:model-gateway
- serves: vision:weft
- decomposes: epic:container-runtime
revision: 1
---
## Found

weft runs no `ess_system` part; cloudspec refuses it for weft as `weft_ess_system_unsupported`
(model-gateway target, the credential pool). `docs/implementation.md` names Spindle as the runtime
for workloads whose package is an `ess-system`: a node starts `b10x-spindle` under substrate.

## Outcome

1. A node runs an `ess_system` part through Spindle under substrate: the workload's package names
   the ESS system, the node starts Spindle for it and observes its ports.
2. cloudspec stops refusing `ess_system` for weft; the goldens show it.

## Scope

`product/cloud/crates/weft-bin/src/cloudspec_apply.rs`, `product/cloud/crates/weft-platform/`,
`product/cloud/crates/weft-agent/`.
