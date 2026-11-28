---
format: aep.planning-md/3
id: story:ports-node-workloads-local
kind: story
status: implemented
title: The workloads port on substrate's host processes for isolation None
relations:
- decomposes: epic:platform-ports
- serves: vision:weft
- depends_on: story:ports-node-exec-facts
- depends_on: story:skeleton-node-run-assignment
- depends_on: story:ports-node-workloads-port
- depends_on: story:slot-node-network
- depends_on: story:slot-node-host-paths
scope:
- confidence: cited
  path: product/cloud/crates/weft-agent
- confidence: cited
  path: product/cloud/crates/weft-agent/src/agent.rs
- confidence: cited
  path: product/cloud/crates/weft-agent/src/main.rs
- confidence: cited
  path: product/cloud/crates/weft-platform/src/local.rs
- confidence: cited
  path: product/cloud/crates/weft-platform/src/local/host_process.rs
- confidence: cited
  path: product/cloud/crates/weft-platform/src/local/substrate.rs
- confidence: cited
  path: product/cloud/crates/weft-platform/src/local/workloads.rs
- confidence: cited
  path: product/cloud/crates/weft-platform/src/node.rs
- confidence: cited
  path: product/cloud/crates/weft-platform/tests/
- confidence: cited
  path: tools/slow.d/
revision: 9
transitions:
- {from: "draft", to: "proposed", at: "2026-11-28T19:17:57Z", actor: "human:operator", revision: 7}
- {from: "proposed", to: "active", at: "2026-11-28T19:17:57Z", actor: "human:operator", revision: 8, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-28T21:01:08Z", actor: "human:operator", revision: 9, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Epic

Decomposes `epic:platform-ports`, epic scope "other ports designed, not built". Design:
`cloudspec@2ed72c2:docs/platform-ports.md` § 5 N3 (`workloads`), § 8 (column `local`). Narrowed
by `decision-blocker:slot-node-isolation-none-family` (D-S1 = A): isolation `None` runs on
substrate's host-process family (ADR 0036, epic `host-process-supervision`, implemented on
substrate main), and gap 1 (`story:host-driver-supervised-workload`) serves the confined levels
only. This story builds the `workloads` port for isolation `None`; the confined levels stay
`NotServed` until gap 1. It is the real adapter that `epic:slot-node-daemon` needs to run a part
on a node: today the only `impl Workloads` is `StubWorkloads`
(`weft-platform/src/local.rs`), so a planned process runs nowhere but in tests, and a
port-planning instance (`story:slot-node-network`) never goes Ready outside the stub.

## What substrate serves (substrate main, bundle `substrate-wire/0.30.0`)

- `POST /v1/processes` (`process.start`): `argv`, `cwd`, `env`, `owner`, `reason`, `lease`
  (`ttl_ms`, 1 s to 24 h) or `timeout_ms`/`expires_at`, `profile` `host`. The answer carries the
  record's `id`, the leader `pid` and its `cgroup` (a name under the daemon's delegated root).
- `GET /v1/processes`, `GET /v1/processes/{id}` (state, exit, `running_at`, `ended_at`; an
  observation: `cpu_usec`, `memory_bytes`, `listening` TCP and UDP sockets of the cgroup's
  members), `GET /v1/processes/{id}/logs`, `GET /v1/processes/{id}/events`.
- `POST /v1/processes/{id}/stop`: `SIGTERM` to every member of the cgroup, a grace of 10 s
  (`PROCESS_STOP_GRACE_MS`), then `cgroup.kill`; no input.
- `POST /v1/processes/{id}/lease/renew` (`ttl_ms`); a record whose lease runs out is stopped by
  the daemon.
- Served only on the personal unix socket, to a peer of the daemon's own uid; the process runs
  as that uid. At most 64 live records per subject. substrate restarts nothing and has no route
  that sends another signal.
- The SDK (`b10x-substrate-sdk`, weft pins `1a10a30d`; substrate main the same) has no
  host-process client. weft asks substrate for one separately; this story does not wait for it.

## Dependencies

- `story:ports-node-exec-facts`, `story:skeleton-node-run-assignment`,
  `story:ports-node-workloads-port` (the port, `WorkloadSpec`, the stub): as before.
- `story:slot-node-process`, `story:slot-node-host-paths`, `story:slot-node-network` (merged or
  in integration `b0b7cff`): the process profile, `run_as`, host paths, served ports and
  `Workloads::processes`.

## Outcome

1. A host-process client in weft (`weft-platform/src/local/host_process.rs`): HTTP/1.1 over the
   substrate daemon's unix socket for the six routes above, typed requests and answers, every
   refusal of the bundle mapped to a `Refusal` by its code. It sits behind the `workloads` port,
   so an SDK client can replace it without a change to the port or the agent.
2. `HostWorkloads` (`weft-platform/src/local/workloads.rs`) implements `Workloads` for isolation
   `None`:
   - `start(key, spec)`: runs the prestart steps, then the command, each as one host process
     (owner the node agent's session, reason the workload key, a lease); checks the host
     volumes first (`WorkloadSpec::prepare_volumes`); keeps the key → record id map; a second
     start of a live key answers its observation.
   - `observe(key)`: maps the record's state and exit to `WorkloadState` and `ProcessExit`.
   - `stop(key, rule)`: the record's stop; a waiting restart is dropped.
   - `restart(key)` and the restart rule (`policy`, `delay`, `keep_down_on_exit`): done by the
     adapter, since substrate restarts nothing; a restart is a new record under the same key,
     and `restarts` counts them.
   - `processes(key)`: the pids of the record's cgroup (`cgroup.procs` of
     `<delegated root>/<cgroup>`), the leader first; an ended record answers none.
   - Lease renewal: each live record is renewed at half its TTL from one place, and a record
     whose renewal is refused is observed and reported as the daemon ended it.
3. Named refusals at `start`, before anything runs (`WorkloadError::Shared(NotServed)` with the
   field):
   - `run_as` other than the substrate daemon's user (`run_as`);
   - a prestart step with `privileged: true` (`prestart.privileged`);
   - a stop rule substrate cannot keep: a `grace` over 10 s, or a `kill` other than `Group`
     (`stop.grace`, `stop.kill`);
   - an isolation level other than `None` (`isolation`), until gap 1.
4. The node agent uses `HostWorkloads` when the node's substrate daemon serves host processes
   (`weft-agent` start-up: the socket from the agent's configuration, the daemon's user read
   once); without it the agent keeps running exec-only, as now.

## Domain relations

- `weft.nodes.Assignment` -> `weft.workloads.Instance`, many-to-one, references — inferable:
  `ess/5-runtime/nodes.yaml`, entity `weft.nodes.Assignment`, relation `instance`.
- `weft.node.LocalProcess` -> `weft.nodes.Assignment` and -> `weft.workloads.Instance`, many-to-one,
  references — inferable: `ess/5-runtime/node.yaml`, entity `weft.node.LocalProcess`, relations
  `assignment` and `instance`.
- workload key -> substrate host-process record, one-to-many over time (one per start or
  restart), held by the adapter only: no entity; the record id is not a weft identifier.

## Scope

- `product/cloud/crates/weft-platform/src/local/host_process.rs` (new: the client),
  `src/local/workloads.rs` (new: `HostWorkloads`), `src/local.rs` (module wiring),
  `src/node.rs` (only if the port needs a field for the refusals)
- `product/cloud/crates/weft-agent/src/agent.rs`, `src/main.rs` (choosing `HostWorkloads`)
- `product/cloud/crates/weft-platform/tests/` (a fake `/v1/processes` server), `tools/slow.d/`
  (the lane against a real `substrate-daemon`)

## Acceptance

1. Test step, against a fake `/v1/processes` server on a unix socket in a temporary directory
   (answers taken from the bundle's vectors where it has them):
   - a planned process part with two prestart steps starts them in order, then the command, and
     reaches `Running`; `processes` answers the pids of the fake cgroup's `cgroup.procs` (a file
     the test writes), so a port-planning instance of `story:slot-node-network` goes Ready
     through `HostWorkloads`, not the stub;
   - an exit with restart policy `always` and `delay: 1s` makes a second record after the delay,
     `restarts` = 1; an exit code listed in `keep_down_on_exit` stays down (`Exited`);
   - `stop` sends the record's stop and answers `Stopped`;
   - a lease is renewed before it runs out; a refused renewal is reported as an end;
   - `run_as: someone-else`, `prestart.privileged`, `stop.grace: 2h` and `stop.kill: mixed` are
     each refused by name, and the fake server records no start.
2. Slow lane (`tools/slow.d/`, not in the test step): against a real `substrate-daemon` started
   by the lane with a host-process driver, a `sleep` process starts, is observed `Running` with
   its pid in `processes`, and ends `Stopped` after `stop`.

## Rules for this work

- Builds and tests run through `slot`: `cargo` is shimmed; anything else that compiles or tests
  carries the `slot` prefix (`slot task check`). A script that only measures, probes or waits runs
  without it.
- No test runs over 60 s (nextest kills it); the test step ends within 120 s. A test over 5 s is
  named with its time in the report.
- A pool job is killed after 10 minutes unless it names its time with `slot --timeout` (at most
  30m; `SLOT_TIMEOUT=30m cargo ...` for a shimmed call).
- No Python in anything committed: Rust or POSIX sh.
- The test step makes no request that leaves the host and starts no `substrate-daemon`; only the
  slow lane does (design § 12.6).
