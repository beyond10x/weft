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
- depends_on: story:container-runtime-adapter
scope:
- confidence: inferred
  path: product/cloud/crates/weft-agent/src/follow.rs
- confidence: cited
  path: product/cloud/crates/weft-bin/src/cloudspec_apply.rs
- confidence: inferred
  path: product/cloud/crates/weft-testkit/tests/cloudspec_apply.rs
revision: 4
---
## Epic

Decomposes `epic:model-gateway` (the credential pool of the target variant) and
`epic:container-runtime`, outcome item 2: `parts.pool` (`weft_ess_system_unsupported`); an
`ess_system` part runs through the runtime bound to its `ess_runtime` need.

Holds whatever container runtime is chosen; it runs on the adapter of
`story:container-runtime-adapter` (through `depends_on`), so it waits on that decision too.

## Found

- weft runs no `ess_system` part; the apply route has profiles for `snippet` and `process` only
  (`product/cloud/crates/weft-bin/src/cloudspec_apply.rs:161-199`), though weft knows the kind
  (`product/cloud/crates/weft-cloudspec/src/lib.rs:23-31`). cloudspec refuses it for weft as
  `weft_ess_system_unsupported` (cloudspec 27da731, `crates/cloudspec/src/generate/weft/runs.rs:416-419`).
- cloudspec runs an `ess_system` part "in the runtime the binding gives its need on
  `ess_runtime`" and names no runtime of its own; the binding's `ess_runtime.<part>` gives the
  runtime `image` by digest, the `port` that serves the system's in ports and the probes, the
  system's `files` and its `configuration` (cloudspec 27da731, `docs/layers/runtimes.md:76-100`);
  no entry is `ess_runtime_unbound` (`:170`).
- weft names Spindle as the runtime of an `ess-system` package (`docs/implementation.md:29-31`):
  with the binding above, Spindle is the image the binding names, not a runtime weft picks.
- The pool (cloudspec 27da731, `architectures/model-gateway.yaml:41-54`) has two contract ports:
  `sessions` (in, `command`, `credential_pool/1`) and `runtime` (out, `need`, `ess_runtime/1`).

## Outcome

1. The apply route reads `ess_runtime.<part>` of the binding and applies an `ess_system` part as a
   workload of package kind `Image` (the runtime image by its digest), isolation `Container`, with
   the system's files and configuration as the runtime takes them; a part with no entry, or with
   an image that names no digest, is refused by name and no row is written.
2. Its `sessions` port is served on the entry's `port`; its reach from linked workloads is
   `story:container-contract-ports` (outcome 4). Its `runtime` port is met by the runtime it runs
   in and gets no address.
3. The node starts it through the `Container` adapter like any `Image` workload and observes its
   `port` and the probes the `ess_runtime` contract states.
4. Once weft serves it, cloudspec stops refusing `ess_system` for weft; the goldens show it (a
   cloudspec change, then a weft pin bump).

## Domain relations

- `weft.workloads.Workload` -> `weft.workloads.Runtime`, many-to-one, references — inferable:
  `ess/cloud/5-workloads/workloads.yaml`, entity `weft.workloads.Workload`, relation `runtime`.
- `weft.workloads.Instance` -> `weft.artifacts.Artifact`, many-to-one, references — inferable:
  `ess/4-applications/workloads.yaml`, entity `weft.workloads.Instance`, relation `artifact`.

## Scope

- `product/cloud/crates/weft-bin/src/cloudspec_apply.rs` (cited: the `ess_system` profile)
- `product/cloud/crates/weft-testkit/tests/cloudspec_apply.rs` (inferred)
- `product/cloud/crates/weft-agent/src/follow.rs` (inferred: the probes of the runtime)

## Acceptance

1. A test applies a submission with one `ess_system` part and its `ess_runtime` entry: the
   workload has package kind `Image`, isolation `Container`, the entry's image digest and the
   `sessions` port on the entry's `port`.
2. A test applies the same part with no `ess_runtime` entry, and one whose image names no digest:
   each is answered `422` naming the part and the field, and no row is written.
3. A test runs the applied pool on the stub runtime of `story:container-runtime-adapter` and reads
   its instance `Running` once the stub answers the contract's readiness probe.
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
