---
format: aep.planning-md/3
id: dependency-blocker:substrate-host-process-release
kind: dependency-blocker
status: cleared
title: No substrate release serves host processes, so the slow lane of ports-node-workloads-local cannot run
relations:
- blocks: story:ports-node-workloads-local
withholds: test_result
revision: 2
transitions:
- {from: "open", to: "cleared", at: "2026-11-28T19:56:34Z", actor: "human:operator", revision: 2}
---
# No substrate release serves host processes, so the slow lane of ports-node-workloads-local cannot run
