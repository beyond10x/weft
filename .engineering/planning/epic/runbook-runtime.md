---
format: aep.planning-md/3
id: epic:runbook-runtime
kind: epic
status: draft
title: 'runbook as a workload runtime: a runbook daemon placed by weft, serving canon protocol bundles checked and named by digest'
relations:
- serves: vision:weft
revision: 2
---
## Goal

runbook is a workload runtime of weft beside process and container: a runbook daemon, or a
runbook program run by one, is a placed workload. The placed unit is a canon protocol bundle,
named by digest like an image: weft checks it before placing it, knows which bundle each node
runs, and refuses a bundle that does not check.

Asked 2026-11-30 by the operator: "runbook can be just another runtime for weft in the future
too", and "canon/runbook specs a deployment artifact, which is checkable, validateable, etc - a
canon protocol bundle deployable, diffable, etc". A draft, spec first, not in the current wave.

## Found

- `weft.workloads.PackageKind` has no runbook or canon kind (`ess/cloud/5-workloads/workloads.yaml:27-48`:
  Snippet, Bundle, Wasm, Image, Process, Machine, Model, Browser, Build, EssSystem, Agent,
  Training, Graph, WebBundle, BuildContext). The block is vendored: a new kind changes in
  cloudspec first.
- A `Runtime` is registered with `package_kinds` and `minimum_isolation`
  (`ess/cloud/5-workloads/workloads.yaml`, `RegisterRuntime`), so a runbook runtime is one more
  registration once its package kind exists.
- A runbook daemon on this host today runs outside weft; a second one now runs on this host (port
  7432), the first candidate to place through weft.

## Outcome

1. A canon protocol bundle is an artifact of weft by digest: registered, checked against the
   canon checker before it is placed, and refused by name when it does not check (no workload is
   defined from a bundle that failed its check).
2. A runbook daemon runs as a placed workload on a node, of the package kind cloudspec names for
   it, under the runtime registered for runbook; it serves the bundles placed on it.
3. weft records which bundle digest each node's runbook daemon runs, and shows the difference
   between the bundle a node runs and the bundle requested (a diff of two bundles, from canon's
   tool).
4. A new bundle digest for a placed workload rolls out like a new image: the node takes the new
   bundle only after it checks, and the old one keeps running until then.
5. The runbook daemon of this host (port 7432) runs placed through weft.

## Order

1. Spec first: the bundle as an artifact kind, the runbook package kind and runtime, the record of
   a node's running bundle; vendored nouns through cloudspec.
2. What canon/runbook must provide is asked of them before any weft code (below).
3. Then the daemon as a workload, then bundles on it, then the diff and the rollout.

## Needed from canon and runbook

1. The bundle's format: its file layout, what its digest covers, and a stable version marker.
2. A checker weft can run on a bundle without network access, with an exit code and
   machine-readable refusals (which rule, which file).
3. A diff of two bundles, machine-readable, that names what changed (protocols, steps, versions).
4. How a runbook daemon is started on a bundle: argv or config, the port or socket it serves,
   its readiness signal and its health check.
5. How a running daemon reports which bundle digest it runs, and whether it takes a new bundle
   live or needs a restart.
6. What the daemon needs from its host: files, secrets, egress, the user it runs as and the
   isolation it requires (process, or container once epic container-runtime lands).

## From cloudspec

cloudspec answered 2026-11-30 (its draft story protocol-bundle-workload, built when weft is ready to serve it, after the container wave): model it like `ess_system`. A new workload kind (proposal `protocol`, shape daemon) with package `{kind: protocol_bundle, digest: sha256:...}`, a new `PackageKind` variant `ProtocolBundle` (not `Bundle`, a plain kind of the original sketch), and a layer-1 contract the part needs (proposal `protocol_runtime/1`: checks the bundle before running, refuses one that does not check, runs it as a daemon, reports state); the binding maps the need to the runtime. `generate weft` maps it to a weft package kind once weft serves it and refuses it by name until then. The format names no runtime or bundle product.
