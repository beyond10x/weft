---
format: aep.planning-md/3
id: decision-blocker:container-runtime-choice
kind: decision-blocker
status: cleared
title: Nobody has chosen the OCI runtime a weft node runs container workloads with, rootless or not
relations:
- blocks: story:container-runtime-adapter
revision: 2
transitions:
- {from: "open", to: "cleared", at: "2026-11-30T07:07:01Z", actor: "human:operator", revision: 2, decided_on: {"recorded":{"approval":1}}}
---
# Nobody has chosen the container runtime a weft node runs container workloads with

## The question

Which OCI runtime runs a workload of isolation `Container` on a weft node, and does it run
rootless (as the node agent's own user, in a user namespace) or as root.

## Found

- No container runtime is chosen or rejected anywhere in the repository (epic
  `container-runtime`, Found).
- Today isolation `Container` means a bubblewrap-confined exec in an empty substrate workspace,
  with no image and no root filesystem
  (`product/cloud/crates/weft-platform/src/local/substrate.rs:1-10`, `:247-300`). The node reports
  `Container` when the daemon proves its namespaces, cgroup limits and no egress (`:383-437`).
- weft reaches substrate only through `b10x-substrate-sdk`, which has no image, OCI or root
  filesystem call. substrate has an in-process `oci` adapter (Docker or podman, image by digest)
  that is not on its wire; its gap 5 (images without a Docker daemon) is open
  (`story:ports-substrate-gaps`).

## What the answer has to say

1. The runtime: an OCI runtime that takes a runtime-spec bundle (a root filesystem and a
   `config.json`), a runtime that keeps its own image store, or substrate's `oci` adapter once
   it is on substrate's wire.
2. Rootless or not, and what the node needs for it (user namespaces, a delegated cgroup, a network
   helper for a rootless network namespace).
3. Whether the node reaches it directly or through substrate.

## What it stops

`story:container-runtime-adapter`. Every other story of epic `container-runtime` is written so
that it holds whatever the answer is.

## Cleared when

The operator's answer is recorded in an architecture decision record of this store, and
`story:container-runtime-adapter` cites it.
