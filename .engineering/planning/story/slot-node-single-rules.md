---
format: aep.planning-md/3
id: story:slot-node-single-rules
kind: story
status: implemented
title: Limits, priority, environment files, reload and the exec ready check of an architecture run on the node
relations:
- decomposes: epic:slot-node-daemon
- serves: vision:weft
- depends_on: story:slot-node-process
- depends_on: story:slot-node-pool-placement
- depends_on: story:ports-node-workloads-local
scope:
- confidence: inferred
  path: product/cloud/crates/weft-agent/src
- confidence: inferred
  path: product/cloud/crates/weft-cloudspec/src
- confidence: inferred
  path: product/cloud/crates/weft-controllers/src
- confidence: inferred
  path: product/cloud/crates/weft-impl/src/behaviours
revision: 8
transitions:
- {from: "draft", to: "proposed", at: "2026-11-28T19:17:58Z", actor: "human:operator", revision: 6}
- {from: "proposed", to: "active", at: "2026-11-28T19:51:49Z", actor: "human:operator", revision: 7, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-28T21:01:08Z", actor: "human:operator", revision: 8, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Epic

Decomposes `epic:slot-node-daemon`, outcome 3 and the last step of its Order (the remaining
single rules). cloudspec rules this lets cloudspec map in `generate weft` (cloudspec `4510b4a`,
`crates/cloudspec/src/generate/weft/runs.rs`), with the items of slot's architecture
(`beyond10x/slot` `docs/design/cloudspec/slot.architecture.yaml`, run 2026-11-28):

- `weft_limits_unsupported`, 1: `node-daemon.limits` (`open_files: 65536`).
- `weft_process_field_unsupported`, 1: `node-daemon`, refused whole because of `limits`.
- `weft_priority_unsupported`, 1: `slot-daemon.priority` (`cpu: background`).
- `weft_environment_files_unsupported`, 1: `toolchain-refresh.environment_files[0]`
  (`${home}/.config/slot/node/toolchains-refresh.env`, `optional: true`); its path is resolved by
  `story:slot-node-host-paths`.
- `weft_parity_unsupported`, 1: `parity` (scopes `workstation`, `build-node`; facts
  `rustc_commit`, `rust_targets`, `rust_components`, `go_version`, `node_version`).

5 of 33. Not refused by any rule, yet needed to run the parts as written (cloudspec maps them
without a coverage refusal):

- `upgrade: {reload: {signal: HUP}}` on `slot-daemon` and `node-daemon`;
- `checks.ready` of kind exec (command) on `slot-daemon` (`slot status`), `node-daemon`
  (`slot status`) and `sccache` (`sccache --show-stats`). No node-side check runner exists at
  `b0b7cff` (`CheckKind::Command` is only validated in `define_workload.rs`), and
  `RecordInstanceRunning` leaves an instance with a ready check short of Ready, so such an
  instance never goes Ready.

What the systemd units do today, for the same parts (`beyond10x/slot` `contrib/slot.service`,
`contrib/node/provision.sh`): `CPUWeight=20`, `ExecReload=/bin/kill -HUP $MAINPID`,
`LimitNOFILE=65536`, `EnvironmentFile=-…/toolchains-refresh.env`.

## Dependencies

- `story:slot-node-process`, `story:slot-node-pool-placement`, `story:slot-node-host-paths`
  (merged): the process profile, placement, `${home}` in an environment-file path.
- `story:ports-node-workloads-local` (body written beside this one): the real adapter on
  substrate's host processes. Outcomes 1 and 4 change both the stub and that adapter; whichever
  lands second carries the other's half.
- Substrate: `process.start` takes no limits and no priority (bundle `substrate-wire/0.30.0`,
  `schemas/inputs/process-start.json`: `argv`, `cwd`, `env`, lease, owner, profile, reason,
  timeouts). `open_files` must be set before the program runs, so it needs a substrate story
  (a start input for the open-file limit); the CPU and memory ceilings and the CPU share can be
  written into the record's cgroup, which is delegated to the daemon's uid (Decision below).

## Outcome

1. `limits` (`cpu_millis`, `memory_mib`, `open_files`) and `process_priority.cpu` are planned on
   the workload and reach the port on `WorkloadSpec` (`limits`, `priority`). The stub records
   them. `HostWorkloads` writes `cpu.max` (from `cpu_millis`), `memory.max` (from `memory_mib`)
   and `cpu.weight` (`Background` 20, `Normal` 100, `Interactive` 200) into the record's cgroup
   right after the start, and answers `NotServed` for `open_files` (`limits.open_files`) until
   substrate's start takes it.
2. Each `environment_files` entry is read by the node agent before each start, in list order,
   as `NAME=value` lines (blank lines and `#` comments skipped, no shell expansion); a later file
   and the workload's own `environment` win over an earlier file. A missing file with
   `optional: true` is skipped; without it the start fails as a prestart failure does, naming the
   path. The values reach the port in `WorkloadSpec.env` and are not recorded on the control
   host.
3. `parity`: a node reports named facts beside its capacity (a fact file the node agent reads at
   hello and on each observation: `name=value` lines, path from the agent's configuration; slot's
   toolchain refresh writes it). The control host keeps them on the node's session. An instance
   of a workload in a scope named by a parity is placed on a node only when each named fact
   equals the value of the nodes of every other scope of the parity; otherwise it gets no node,
   with a named refusal `ParityMismatch` (the fact, both values). A node that reports none of a
   named fact does not match.
4. `upgrade: Reload` with `signal`: a new version of a running workload sends the signal to the
   process instead of restarting it (`Workloads::signal(key, name)`; the stub records it,
   `HostWorkloads` signals the leader pid from `processes`, the same uid). `new_pid: true` stays
   refused by name.
5. A `Ready` check of kind `Command` runs on the node through the exec port, after
   `initial_delay_seconds`, every `period_seconds`, each run ending after `timeout_seconds`, and
   moves the instance's health by the check's thresholds; the instance goes Ready when the check
   passes.

## Decision

The CPU and memory ceilings and the CPU share on the real adapter:

- A (default): `HostWorkloads` writes them into the record's cgroup after the start (Outcome 1);
  the process runs a few milliseconds without them. Only `open_files` waits for substrate.
- B: all four wait for a substrate start input; the real adapter refuses each by name until then.

## Domain relations

- `weft.workloads.Limits`, `weft.workloads.ProcessPriority`, `weft.workloads.EnvironmentFile`,
  `weft.workloads.Upgrade` → `weft.workloads.Workload`: present in the vendored
  `ess/cloud/5-workloads/workloads.yaml` (`limits`, `process_priority`, `environment_files`,
  `upgrade`).
- `weft.architecture.Parity` → `weft.architecture.Formation` (`parity`): present in the vendored
  `ess/cloud/9-composition/architecture.yaml`.
- node fact (name, value) → node session, many-to-one: inferable in weft's own
  `ess/5-runtime/nodes.yaml`, beside the deployer fact of `story:slot-node-host-paths`.
- check result → `weft.workloads.Instance` health: inferable from the vendored `Check`
  (thresholds) and the instance's health; the record that carries a result is the scoper's to
  name.

## Scope

`product/cloud/crates/weft-bin/src/cloudspec_apply.rs` (limits, priority, environment files,
upgrade, parity onto the profile and the formation), `product/cloud/crates/weft-platform/src/node.rs`
(`WorkloadSpec.limits`, `priority`; `Workloads::signal`; node facts), `src/local.rs` (the stub),
`src/local/workloads.rs` (the real adapter, once it exists), `product/cloud/crates/weft-agent/src/follow/`
(environment files, the check runner, the fact file), `product/cloud/crates/weft-impl/src/placement.rs`
and `product/cloud/crates/weft-controllers/src/placement.rs` (parity), `ess/5-runtime/nodes.yaml`,
`product/cloud/crates/weft-testkit/`.

## Acceptance

1. A planned process part with `limits: {cpu_millis: 500, memory_mib: 256, open_files: 4096}`,
   `priority: {cpu: background}`, two environment files (one present, one missing and optional)
   and `upgrade: {reload: {signal: HUP}}` starts through the stub with those limits and priority
   on its spec and the merged environment; a second release of it sends `HUP` and does not
   restart (`restarts` stays 0). A missing environment file without `optional` fails the start
   naming the path.
2. With slot's parity, a `build-node` instance is placed on a node whose five facts equal the
   `workstation` node's, and gets no node, refused `ParityMismatch` naming `rustc_commit`, on a
   node whose `rustc_commit` differs.
3. A part with a `Ready` check of kind `Command` (`true`, period 1 s, success threshold 1) goes
   Ready after one run; with `false` and failure threshold 2 it stays short of Ready.
4. `HostWorkloads` against the fake `/v1/processes` server of `story:ports-node-workloads-local`:
   `cpu.max`, `memory.max` and `cpu.weight` are written into the fake cgroup directory, and
   `open_files` is refused by name.

## Rules for this work

- Builds and tests through slot (`cargo` through its shim). One integration-test binary per crate.
  No test over 60 s (the runner kills it); the test step within 120 s; a test over 5 s is named
  with its time. A pool job ends within 10 minutes unless it names its time with `slot --timeout`
  (at most 30m).
- The test step makes no network request, makes no machine and starts no `substrate-daemon`:
  fact files, environment files and cgroup files live in a temporary directory.
- No Python in anything committed.
