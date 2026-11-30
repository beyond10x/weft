---
format: aep.planning-md/3
id: epic:container-runtime
kind: epic
status: draft
title: 'weft runs service parts under container isolation: an OCI image by digest with its contract ports, links and secrets'
relations:
- serves: vision:weft
revision: 1
---
## Goal

weft runs `service` parts under container isolation: an OCI image by digest, started on a node
in its own root filesystem, namespaces and cgroup, with its contract ports, links and secrets. Then
the target variant of the model-gateway architecture runs on weft (epic model-gateway, outcome 2).

Decided 2026-11-30 (the operator's D4 = B): cloudspec keeps refusing `service` for weft, because
running a container part as a host process drops its isolation (cloudspec's isolation rule:
default deny, no silent fallback). weft gets a container runtime instead.

## Found

- A snippet under isolation Container is a bubblewrap-confined exec in an empty substrate
  workspace: no image, no root filesystem, no OCI runtime
  (`product/cloud/crates/weft-platform/src/local/substrate.rs:1-10,247-300`). The node reports
  `IsolationLevel::Container` as a fact when the daemon proves its namespaces (`:383-437`).
- The `workloads` port serves isolation None only (`weft-platform/src/local/workloads.rs:425`).
- weft calls substrate only through `b10x-substrate-sdk` at 1a10a30, which has no image, OCI or
  rootfs call. substrate has an in-process `oci` adapter (Docker or podman, image by digest) that
  is not on its wire.
- The vendored model has `ArtifactKind::Image`, `PackageKind::Image`, `Workload.artifact_digest`,
  `Runtime.minimum_isolation`, `ServedPort`, `Link` and `SecretGrant` (one value to one variable;
  `weft.secrets.SecretKey` is declared and unused). It has no Network entity and no per-instance
  network address. Those blocks live under `ess/cloud/` and change in cloudspec first.
- No container runtime is chosen or rejected anywhere in the repository.

## Outcome

`cloudspec generate weft --from architectures/model-gateway.yaml` (cloudspec 27da731) refuses 17
entries; each is served by a story of this epic:

1. `parts.gateway`, `parts.local-models` (`weft_service_unsupported`): a `service` part applies as
   a workload of package kind Image under isolation Container and runs from its image by digest.
2. `parts.pool` (`weft_ess_system_unsupported`): an `ess_system` part runs through the runtime
   bound to its `ess_runtime` need.
3. 7 contract ports (`weft_network_unsupported`): gateway.ports[0-3], local-models.ports[0],
   pool.ports[0-1]; a contract port of a container workload is reachable by the workloads linked
   to it and by nothing else.
4. gateway.secrets[0-2] (`weft_secret_keys_unsupported`): a secret with every key is delivered at
   start.
5. links[0-3] (`weft_link_port_not_served`): each link is carried by a served contract port.
6. With a binding, `generate weft` on the target variant exits 0 with no refusal, and the target
   variant runs on one host: the gateway reaches its provider through the pool.

## Order

1. Spec first: the nouns this epic introduces (an unpacked image on a node, a network between
   workloads, a secret's keys), drafted where they live, cloudspec's blocks through cloudspec.
2. The runtime choice (which runtime, rootless or not) is the operator's; no story builds a
   runtime before it is made.
3. One story per item of the outcome, in the order 1, 4, 3, 5, 2, 6.

## Stories kept from epic model-gateway

story:cloudspec-service-parts (item 1), story:node-endpoints-expose (item 3), story:ess-system-runtime (item 2).
