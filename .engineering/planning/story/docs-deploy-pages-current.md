---
format: aep.planning-md/3
id: story:docs-deploy-pages-current
kind: story
status: implemented
title: The run pages of the documentation site say what builds and runs today
relations:
- decomposes: epic:docs-fidelity
- serves: vision:weft
scope:
- confidence: cited
  path: AGENTS.md
- confidence: cited
  path: docs/
- confidence: cited
  path: website/docs/
revision: 5
transitions:
- {from: "draft", to: "proposed", at: "2026-11-28T21:21:05Z", actor: "human:operator", revision: 3}
- {from: "proposed", to: "active", at: "2026-11-28T21:21:06Z", actor: "human:operator", revision: 4, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-28T22:04:45Z", actor: "human:operator", revision: 5, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Found

The deployment pages of the documentation site describe an older weft:
`website/docs/run/control-host-and-node.md` is marked Planned and says no node agent exists, while
weft main builds a control host (`weft`) and a node agent (`weft-agent`) that runs workloads as
substrate host processes (`--host-processes`), observes served ports and applies cloudspec
submissions; components.md and other prose still name weft-node as a component.

## Outcome

1. The run pages (`website/docs/run/`) say what can be built and run from source today, with the
   exact commands and flags read from the code: the control host, the node agent and its join, the
   substrate daemon it needs (release 0.29.0) and its limits (run_as only the daemon's user, no
   privileged prestart, stop grace kept by weft), applying a cloudspec submission, and the consoles.
2. What has no release yet stays marked Planned, with its banner; the docs claims checks stay at 0.
3. Prose that names weft-node as a component is corrected (weft.node belongs to weft-control).

## Scope

`website/docs/`, `docs/`, `AGENTS.md` (only the weft-node line).

## Acceptance

1. `task docs-check` exits 0 (docs claims KPIs at 0).
2. Every command and flag on the run pages is found in the code (`grep` in `product/`), listed in
   the report.
3. `slot --timeout 30m sh -c 'tools/test-setup.d/10-generated.sh && task check'` exits 0.
