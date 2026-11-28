---
title: Nodes and clusters
description: The machines of a weft cloud - clouds, zones, node pools and nodes - how a node agent talks to the control plane, and the clusters tenants deploy into.
status: decided
---

Domains:

- `weft.infrastructure`: the cloud itself;
- `weft.topology`: the structure of the cloud's nodes;
- `weft.nodes`: the control plane's record of each node's session;
- `weft.node`: the node agent's own records, which `weft-control` keeps;
- `weft.scheduling` and `weft.cluster`: tenant clusters.

`weft.topology` comes from cloudspec's blocks, vendored under
[`ess/cloud/`](https://github.com/beyond10x/weft/tree/main/ess/cloud). `weft.infrastructure`
and `weft.scheduling` are split over a vendored file and one of weft's own.

:::info[Specified, not built]
This page describes the specification. No release of a control host or node agent exists yet;
both build from source ([control host and node](../run/control-host-and-node.md)).
:::

## The cloud

| Entity | What |
|---|---|
| Cloud | The installation itself: where it is placed and its policy. Its access mode and the size of its control plane are set right after it is created (`ConfigureCloud`). |
| Zone | A failure domain. |
| Node pool | A template for nodes: machine type, image, minimum and maximum size, zone. |
| Node | One machine: role `control`, `worker` or both, its join, and what its node agent observed. |

A node's lifecycle:

| State | Meaning |
|---|---|
| `Provisioning` | created from a pool, not joined |
| `Joining` | presenting its join token |
| `Ready` | takes instances |
| `Cordoned` | takes no new instances |
| `Draining` | its instances move away |
| `Gone` | removed |

## Node agent and control plane

Each worker runs a node agent (`weft-agent`). It dials out to `weft-control` over mutual TLS and
keeps one long-lived session. A worker opens no inbound port. Exec, attach, logs and port
forwarding from the CLI run inside that session, never as a direct connection to the node. The
node agent is no component: it sends its records (`weft.node`) to `weft-control`.

```mermaid
flowchart TB
  user["weft CLI, CI"]
  public["public traffic"]
  subgraph host["control host: one process"]
    api["weft-api<br/>management plane"]
    control["weft-control<br/>control plane"]
    api -->|"forwards user commands"| control
  end
  edge["weft-edge<br/>data plane"]
  subgraph worker["worker node"]
    agent["node agent: weft-agent<br/>worker plane"]
    daemon["substrate-daemon"]
    instance["instance, confined"]
    agent -->|"Unix socket"| daemon
    daemon -->|"confines"| instance
  end
  user -->|HTTP| api
  agent -->|"node channel: the node dials out"| control
  api -.->|"exec channel, inside the node's session"| agent
  public --> edge
  edge -->|"ready instances of a route"| instance
```
*Planned: drawn from [ess/components.yaml](https://github.com/beyond10x/weft/blob/main/ess/components.yaml) and [docs/implementation.md](https://github.com/beyond10x/weft/blob/main/docs/implementation.md). The control host and the node agent build from source; `weft-edge` does not run.*

| Direction | Messages |
|---|---|
| control plane to agent | assign, stop, pause, snapshot, drain, attach, detach, issue identity, deliver secret |
| agent to control plane | heartbeat, instance observed, node observed, usage reported |

The agent reports what it observed, not what it was told. An assignment has a lease: when a node
stops sending heartbeats, its session is lost, the leases end and its instances are scheduled
elsewhere. The times the control plane decides on are stamped by the control plane on receipt,
never taken from the node's message.

The session is specified as a protocol in
[`protocols/node-channel.yaml`](https://github.com/beyond10x/weft/blob/main/protocols/node-channel.yaml),
the exec stream in
[`protocols/exec-channel.yaml`](https://github.com/beyond10x/weft/blob/main/protocols/exec-channel.yaml).

## Reconciliation

weft keeps desired state and observed state apart. Desired state is a live release, a scale
setting or a claim. Observed state is what node agents report. A controller, a system actor such as the `Scheduler` or the `ControlPlane`,
reacts to a difference with a command that moves the observed state toward the desired one. Each
reaction is an ESS binding in
[`ess/components.yaml`](https://github.com/beyond10x/weft/blob/main/ess/components.yaml). Examples:

| Loop | Reacts to | With |
|---|---|---|
| R1 | a rollout step started, a service below its scale | request replicas |
| R2 | an instance exited under a restart policy | a new instance, with backoff |
| R3 | a node session lost, a lease ended | evict and reschedule its instances |
| R4 | a placement bound | send the assignment to the node |
| R8 | a wake requested; a wake deadline missed | schedule an instance; a named failure |

cloudspec-sim drives these loops in its experiments ([run cloudspec-sim](../simulator/run.md)).

## Clusters

A **cluster** is where workloads deploy. The cloud has a default cluster, owned by no account. An
account can create clusters of its own, with dedicated node pools. A formation runs in a cluster
only after it is pinned to it (`weft.cluster.PinFormation`). Until then no instance of it is
placed.

The cloud's nodes have a **topology** (`weft.topology`): groups of the cloud's node pools, each
with its role, and the links between groups, including links workloads may not cross. The
scheduler refuses a placement on a node whose pool the named group does not list, and one that
crosses a closed link.
