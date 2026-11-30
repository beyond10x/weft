---
format: aep.planning-md/3
id: story:cloudspec-service-parts
kind: story
status: implemented
title: A cloudspec service part applies as a long-running workload
relations:
- decomposes: epic:model-gateway
- serves: vision:weft
- decomposes: epic:container-runtime
- depends_on: story:node-workloads-by-isolation
scope:
- confidence: cited
  path: product/cloud/crates/weft-bin/src/cloudspec_apply.rs
- confidence: cited
  path: product/cloud/crates/weft-testkit/tests/cloudspec_apply.rs
- confidence: cited
  path: product/cloud/crates/weft-testkit/tests/parts_by_kind.rs
- confidence: cited
  path: website/docs/run/cloudspec-submission.md
revision: 9
transitions:
- {from: "draft", to: "proposed", at: "2026-11-30T08:32:07Z", actor: "human:operator", revision: 7}
- {from: "proposed", to: "active", at: "2026-11-30T08:32:07Z", actor: "human:operator", revision: 8, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-30T10:26:57Z", actor: "human:operator", revision: 9, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Found

weft's apply takes only `snippet` and `process` parts: the profiles `SNIPPET` and `PROCESS` and the
list `PROFILES` (`product/cloud/crates/weft-bin/src/cloudspec_apply.rs:161-199`). cloudspec refuses
a `service` part for weft as `weft_service_unsupported`
(`tests/fixtures/cloudspec/workload-config.submission.json:107-110`,
`workstation.submission.json:1193,1199`).

A cloudspec `service` part carries `image`, `args`, `environment`, `ports`, `replicas`,
`isolation` (container or none), `claims`, `checks`, `egress`, `needs`, `secrets`,
`secret_files` (read from the goldens at 8d47f02: `workload-config.submission.json:6-35`,
`workstation.submission.json:124,167`). It has no `command`, `run_as`, `shape` or `restart`.

2026-11-30, the operator's D4 = B: a `service` part runs under container isolation and never as
a host process. cloudspec's isolation rule is default deny with no silent fallback, and cloudspec
keeps refusing `service` for weft until weft serves it (epic container-runtime).

## Outcome

1. A `service` part applies as a workload of package kind `Image`, isolation `Container`, with its
   image's digest as `artifact_digest`, its `args`, `environment`, `ports` and `claims`; it is
   never applied as a host process.
2. A `service` part weft cannot run is refused by name, and the unit writes no row: isolation
   `none`, `replicas` above 1, or an image that names no digest.
3. Once weft serves it, cloudspec stops refusing `service` for weft; the goldens show it (a
   cloudspec change, then a weft pin bump).

## Scope

`product/cloud/crates/weft-bin/src/cloudspec_apply.rs`,
`product/cloud/crates/weft-testkit/tests/cloudspec_apply.rs`,
`product/cloud/crates/weft-testkit/tests/parts_by_kind.rs`,
`website/docs/run/cloudspec-submission.md`.

## Acceptance

1. A test applies a submission with one mapped `service` part: the workload has package kind
   `Image`, isolation `Container`, the part's image digest, ports and environment.
2. A test applies a `service` part with isolation `none`, and one with `replicas: 2`: each is
   answered 422 naming the part and the field, and no row is written.
3. The goldens tests pass unchanged at the current pin: every golden still refuses its service
   parts, so no golden's apply changes.
4. `website/docs/run/cloudspec-submission.md` has a `service` row in its profile table.
5. `slot --tokens 7 --timeout 30m sh -c 'export TEST_STEP_THREADS=6; tools/test-setup.d/10-generated.sh && task check'` exits 0.
