---
format: aep.planning-md/3
id: architecture-decision-record:host-process-privilege
kind: architecture-decision-record
status: proposed
title: How a workload that runs as another user or has a privileged step runs on a real node (open)
relations:
- serves: vision:weft
revision: 1
---
## Context

weft's real node adapter (`story:ports-node-workloads-local`) runs a workload of isolation None as a
host process of the node's substrate daemon. That daemon runs as one unprivileged user and serves
host processes only to a peer of its own uid, running them as that uid; it has no privileged
prestart. The node-daemon part of the host-daemon architecture runs as user `build` and has a
privileged prestart step.

## Options

- A (recommended): keep both refused; the architecture adapts (the workload runs as the daemon's
  user, privileged setup is done once by the host's installer). Cost: none now; node-daemon stays
  off real nodes until its architecture changes.
- B: substrate gains a privileged helper (run_as another user, privileged prestart): a change of
  substrate's privilege model and a root component on every node.
- C: one substrate daemon per user on a node, privileged steps still refused.

## Decision

Open: the owner has not decided. Until then weft refuses by name at start a `run_as` other than the
substrate daemon's user and a prestart step with `privileged: true`, which is what the adapter does
today.
