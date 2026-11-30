---
format: aep.planning-md/3
id: story:container-image-on-node-spec
kind: story
status: active
title: 'Spec: an image present on a node by digest (weft.node.NodeImage), before any runtime code'
relations:
- decomposes: epic:container-runtime
- serves: vision:weft
scope:
- confidence: cited
  path: ess/5-runtime/node.yaml
- confidence: inferred
  path: ess/9-actors/actors.yaml
- confidence: inferred
  path: ess/components.yaml
- confidence: inferred
  path: product/cloud/crates/weft-impl/src/behaviours
- confidence: cited
  path: quality/spec-diff-acknowledgements.json
revision: 9
transitions:
- {from: "draft", to: "proposed", at: "2026-11-30T07:08:12Z", actor: "human:operator", revision: 8}
- {from: "proposed", to: "active", at: "2026-11-30T07:08:12Z", actor: "human:operator", revision: 9, decided_on: {"recorded":{"approval":1}}}
---
## Epic

Decomposes `epic:container-runtime`, Order 1 (spec first) for outcome item 1: the noun "an image
present on a node" is declared before any runtime code. It is weft's own (the node keeps it), so
it goes into `ess/5-runtime/node.yaml`, not into cloudspec. Waits on no runtime decision and on no
cloudspec change.

## Found

- weft records no image on a node. `weft.node` keeps only the processes of the instances assigned
  to the node and their endpoint sessions (`ess/5-runtime/node.yaml:1-3`, `:43`, `:124`).
- The node claims the artifact verified with the instance's own digest and checks nothing:
  "The skeleton fetches no artifact and checks no signature"
  (`product/cloud/crates/weft-agent/src/follow.rs:11-13`). `RecordArtifactVerified` has no outcome
  for an image that is not on the node (`ess/4-applications/workloads.yaml:847-893`).
- An image is an artifact of kind `Image` (`ess/cloud/4-resources/artifacts.yaml:19-24`); a
  workload names it by `artifact_digest` (`ess/cloud/5-workloads/workloads.yaml:754-757`).

## Outcome

1. `ess/5-runtime/node.yaml` declares `weft.node.NodeImage`: one image by digest on one node, with
   `node_id`, `artifact_digest`, a state (`Preparing`, `Present`, `Failed`) and the reason of a
   failure.
2. Three commands the node agent runs on its own node: `weft.node.PrepareImage` (a digest the
   node starts preparing; a second prepare of a digest the node holds `Present` answers it and
   changes nothing), `weft.node.RecordImagePresent` (`Preparing` -> `Present`) and
   `weft.node.RecordImageFailed` (`Preparing` -> `Failed`, with one of the refusals of the
   `images` port: `DigestMismatch`, `KindNotServed`, `NotFound`, `Unavailable`,
   `story:ports-node-images-local`). Each refuses a node other than the caller's own
   (`NotOwnNode`, as `ess/5-runtime/node.yaml:186`). No state or command releases an image: no
   outcome of the epic asks for one.
3. A view `ImagesOfNode` (the images of one node by state) for the node agent and the operator.
4. Each outcome of each command has a scenario, and the actors file grants the commands to the
   NodeAgent only.

## Domain relations

- `weft.node.NodeImage` -> `weft.artifacts.Artifact`, many-to-one, references; the artifact exists
  first and outlives the image on the node — inferable (inferred from
  `ess/4-applications/workloads.yaml`, entity `weft.workloads.Instance`, relation `artifact`, the
  same reference by `artifact_digest`; no ess/1 document declares this one yet: this story writes
  it).
- `weft.node.NodeImage` -> `weft.infrastructure.Node` (`ess/cloud/2-infrastructure/infrastructure.yaml:242`), many-to-one, the node keeps it and it does
  not outlive the node — inferable (inferred from `ess/5-runtime/node.yaml:1-3,24`, the domain of
  "the records weft-node keeps on its own node"; this story writes the relation).
- `weft.workloads.Instance` -> `weft.node.NodeImage`: not declared by this story. The layer rule
  lets layer 4 name no file of layer 5 (`AGENTS.md:63-65`), and the node reads the
  instance's `artifact_digest` instead.

## Scope

- `ess/5-runtime/node.yaml` (cited)
- `ess/9-actors/actors.yaml` (inferred: the grants)
- `ess/components.yaml` (inferred)
- `product/cloud/crates/weft-impl/src/behaviours/` (inferred: a behaviour per command if the
  generated code needs one)
- `quality/spec-diff-acknowledgements.json` (cited: every spec change acknowledges its diff, `tools/check.d/50-spec-diff`)

## Acceptance

1. `ess/5-runtime/node.yaml` declares `weft.node.NodeImage` with the fields `node_id`,
   `artifact_digest`, `state` and `reason`, the state enum with exactly `Preparing`, `Present`
   and `Failed`, the commands `weft.node.PrepareImage`, `weft.node.RecordImagePresent` and
   `weft.node.RecordImageFailed`, and the view `weft.node.ImagesOfNode` keyed by node and state:
   `grep -c -E 'name: weft\.node\.(NodeImage|PrepareImage|RecordImagePresent|RecordImageFailed|ImagesOfNode)$' ess/5-runtime/node.yaml`
   prints `5` (`0` before this story), and the test of item 2 reads each field and state name
   through the generated code, so a wrong name fails to compile.
2. `tools/synth-domain.sh node` exits 0 with no failed scenario, and
   `.check/synth-node/report.json` lists a passing scenario id for each outcome of the three
   commands: the success of each, `not-own-node` of each, a second `PrepareImage` of a `Present`
   digest that changes nothing, and `RecordImageFailed` with each of `DigestMismatch`,
   `KindNotServed`, `NotFound` and `Unavailable`.
3. The three commands appear in `ess/9-actors/actors.yaml` within the `may:` list of
   `weft.actors.NodeAgent` and of no other actor (`grep -n -E 'PrepareImage|RecordImagePresent|RecordImageFailed' ess/9-actors/actors.yaml`
   prints three lines, each inside that list), and `tools/check-overlay.sh` exits 0 (`weft.node`
   relates to `weft.nodes.Assignment`, so `tools/check-domain.sh node` does not apply).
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
