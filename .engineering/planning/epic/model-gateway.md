---
format: aep.planning-md/3
id: epic:model-gateway
kind: epic
status: draft
title: 'The first real cloudspec run on weft: an LLM gateway with a credential pool on this host'
relations:
- serves: vision:weft
- depends_on: epic:container-runtime
revision: 1
---
## Goal

The owner's goal, relayed by the cloudspec session on 2026-11-29: the first real run of a cloudspec
architecture on weft is an LLM gateway with a credential pool, on this host. cloudspec PR #47 holds
two architectures: `architectures/model-gateway-host.yaml` (what should run on weft today: two
process parts, endpoints, egress) and `architectures/model-gateway.yaml` (the target: a `service`
gateway, an `ess_system` credential pool, an external hosted provider, secrets, border and links).

## Outcome

1. The host variant runs on weft on one host from a cloudspec submission: both parts start as host
   processes, listen on their ports and the gateway reaches its provider.
2. The target variant runs on weft: what `cloudspec generate weft` refuses today for weft
   (`weft_service_unsupported`, `weft_network_unsupported`, `weft_secret_unsupported`,
   `weft_ess_system_unsupported`, `weft_link_port_not_served`, `port_not_served secret-store`) is
   served, one story per runtime port or part kind.

## Order

Host variant first: it needs only a command per process part, which the deployment binding gives
(proposed to cloudspec: `cloudspec generate weft --binding` puts it in the parts). Then, for the
target: service parts, endpoint expose, local secret-store, the ess_system runtime, edge, network.
