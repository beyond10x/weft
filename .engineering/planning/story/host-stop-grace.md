---
format: aep.planning-md/3
id: story:host-stop-grace
kind: story
status: implemented
title: A host process keeps its part's stop grace and kill rule beyond substrate's 10 s
relations:
- decomposes: epic:slot-node-daemon
- serves: vision:weft
- depends_on: story:ports-node-workloads-local
scope:
- confidence: cited
  path: product/cloud/crates/weft-agent/src/follow/supervise.rs
- confidence: cited
  path: product/cloud/crates/weft-agent/tests/
- confidence: cited
  path: product/cloud/crates/weft-platform/src/local/host_process.rs
- confidence: cited
  path: product/cloud/crates/weft-platform/src/local/workloads.rs
- confidence: cited
  path: product/cloud/crates/weft-platform/tests/
revision: 6
transitions:
- {from: "draft", to: "proposed", at: "2026-11-28T20:51:54Z", actor: "human:operator", revision: 3}
- {from: "proposed", to: "active", at: "2026-11-28T20:51:54Z", actor: "human:operator", revision: 4, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-28T22:04:45Z", actor: "human:operator", revision: 6, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Found

slot-daemon's process part stops with `grace: 2h` and `kill: mixed`: on stop it drains, removes its
socket and lets running jobs end before it exits. substrate's host-process stop is SIGTERM, a fixed
10 s grace, then cgroup.kill, so HostWorkloads (`story:ports-node-workloads-local`) refuses a grace
over 10 s and a kill other than `Group` at start (NotServed `stop.grace`, `stop.kill`), and cloudspec
refuses both (`weft_stop_unsupported`).

## Outcome

1. HostWorkloads serves a stop rule's grace itself: it sends the stop signal to the record's cgroup
   leader (kill `Mixed`) or to every process of the cgroup (kill `Group`), waits up to the part's
   grace for the record to end, then calls substrate's stop.
2. The refusals NotServed `stop.grace` and `stop.kill` for those values are removed; a kill rule
   HostWorkloads cannot keep stays refused by name.

## Scope

`product/cloud/crates/weft-platform/src/local/workloads.rs`,
`product/cloud/crates/weft-platform/src/local/host_process.rs`,
`product/cloud/crates/weft-platform/tests/`.

## Acceptance

1. Against the fake /v1/processes server: a process with `grace: 2s`, `kill: mixed` that exits on
   SIGTERM after 1 s ends without a substrate stop; one that ignores SIGTERM is stopped through
   substrate after 2 s; with `kill: mixed` only the leader got the signal.
2. The slow lane stops a `sleep` with a grace over 10 s against substrate-daemon 0.29.0.
3. `slot --timeout 30m sh -c 'tools/test-setup.d/10-generated.sh && task check'` exits 0.
