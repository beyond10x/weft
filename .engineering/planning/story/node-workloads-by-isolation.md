---
format: aep.planning-md/3
id: story:node-workloads-by-isolation
kind: story
status: implemented
title: The node agent starts each instance through the workloads adapter of its isolation level, and a workload spec names its image
relations:
- decomposes: epic:container-runtime
- serves: vision:weft
scope:
- confidence: cited
  path: product/cloud/crates/weft-agent/src
- confidence: cited
  path: product/cloud/crates/weft-platform/src/node.rs
- confidence: inferred
  path: product/cloud/crates/weft-testkit/tests
revision: 6
transitions:
- {from: "draft", to: "proposed", at: "2026-11-30T07:08:11Z", actor: "human:operator", revision: 4}
- {from: "proposed", to: "active", at: "2026-11-30T07:08:12Z", actor: "human:operator", revision: 5, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-30T08:41:12Z", actor: "human:operator", revision: 6, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Epic

Decomposes `epic:container-runtime`, outcome item 1 (a `service` part runs from its image by digest
under isolation `Container`). The prefactoring the runtime work needs: the node agent can hold more
than one `workloads` adapter, and a workload spec names its image. Holds whatever runtime is
chosen; waits on no cloudspec change.

## Found

- The agent holds one `workloads` adapter, the host-process one, and only when a daemon serves host
  processes (`product/cloud/crates/weft-agent/src/main.rs:30-47`, `:82-86`).
- A `Service` replica or a `Process` workload goes through that adapter; any other instance runs
  as an exec through the `exec` port (`product/cloud/crates/weft-agent/src/follow.rs:400-420`), and
  that exec is the bubblewrap-confined run in an empty workspace
  (`product/cloud/crates/weft-platform/src/local/substrate.rs:1-10`). A `Container` service would
  run there with no image.
- The host-process adapter refuses every isolation but `None`
  (`product/cloud/crates/weft-platform/src/local/workloads.rs:425-428`).
- `WorkloadSpec` carries a command, an environment and an isolation, and no image
  (`product/cloud/crates/weft-platform/src/node.rs:643-665`); the agent builds it from the
  instance row without its `artifact_digest` (`product/cloud/crates/weft-agent/src/follow.rs:1003-1029`).

## Outcome

1. `WorkloadSpec` names the image of a workload of package kind `Image` by its artifact digest;
   the agent sets it from the instance's `artifact_digest`.
2. The agent holds one `workloads` adapter per isolation level it serves, and starts each instance
   through the adapter of its `minimum_isolation`. An instance of a level with no adapter is
   refused `not-served` with the field `isolation` and is never run through another adapter or
   through the `exec` port (cloudspec's isolation rule: default deny, no silent fallback).
3. The host-process adapter stays the adapter of `None`; nothing else changes for `Process` and
   snippet instances.

## Domain relations

- `weft.workloads.Instance` -> `weft.artifacts.Artifact`, many-to-one, references — inferable:
  `ess/4-applications/workloads.yaml`, entity `weft.workloads.Instance`, relation `artifact`.

## Scope

- `product/cloud/crates/weft-agent/src/` (cited: `main.rs`, `follow.rs`, `agent.rs`)
- `product/cloud/crates/weft-platform/src/node.rs` (cited)
- `product/cloud/crates/weft-testkit/tests/` (inferred: a test with a fake adapter)

## Acceptance

1. A test in `weft-testkit` gives the agent a fake `workloads` adapter for `Container` beside the
   host-process one, assigns an instance of a `Container` workload of package kind `Image`, and
   reads that the fake adapter got one start whose spec names the instance's digest.
2. The same test without the `Container` adapter reads one report line `not-served` with the field
   `isolation`, no exec through the `exec` port and no start in the host-process adapter.
3. The existing tests of `Process` workloads and snippets pass:
   `cargo nextest run -p weft-testkit -E 'test(process) | test(snippet)'` exits 0.
4. The gate: `slot --tokens 7 --timeout 30m sh -c 'export TEST_STEP_THREADS=6; tools/test-setup.d/10-generated.sh && task check'` exits 0.

## Rules for this work

- Builds and tests run through `slot`: `cargo` is shimmed; anything else that compiles or tests
  carries the `slot` prefix. A script that only measures, probes or waits runs without it.
- No test runs over 60 s (nextest kills it); the test step ends within 120 s. A test over 5 s is
  named with its time in the report.
- A pool job is killed after 10 minutes unless it names its time with `slot --timeout` (at most
  30m; `SLOT_TIMEOUT=30m cargo ...` for a shimmed call).
- No Python in anything committed: Rust or POSIX sh.
- The test step makes no request that leaves the host.
