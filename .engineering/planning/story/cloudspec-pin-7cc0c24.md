---
format: aep.planning-md/3
id: story:cloudspec-pin-7cc0c24
kind: story
status: implemented
title: 'weft vendors cloudspec''s blocks at 7cc0c24: platform scope, grants on parts, pool figures and KPIs'
relations:
- decomposes: epic:model-gateway
- serves: vision:weft
- depends_on: story:cloudspec-pin-a910c53
scope:
- confidence: cited
  path: Taskfile.yml
- confidence: cited
  path: deploy/local/
- confidence: cited
  path: docs/
- confidence: cited
  path: ess/
- confidence: cited
  path: product/cloud/crates/
- confidence: cited
  path: product/console/
- confidence: cited
  path: quality/spec-diff-acknowledgements.json
- confidence: cited
  path: tests/fixtures/cloudspec/
- confidence: cited
  path: tools/check.d/
- confidence: cited
  path: tools/local-weft.sh
- confidence: cited
  path: website/docs/
revision: 15
transitions:
- {from: "draft", to: "proposed", at: "2026-11-29T12:03:22Z", actor: "human:operator", revision: 13}
- {from: "proposed", to: "active", at: "2026-11-29T12:03:22Z", actor: "human:operator", revision: 14, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-29T16:26:59Z", actor: "human:operator", revision: 15, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Found

cloudspec main 7cc0c24 (cloudspec#56 and #57) changed the blocks weft vendors at a910c53:
- cloud.scope.Scope gains `platform` (Boolean, set at OpenScope; at most one open, else
  PlatformScopeTaken). A platform secret is one in the scope with that mark; no reserved name or
  prefix. A grant needs its workload defined in the platform scope first.
- generate weft writes a host process's variable from a secret as a grant on its part (golden
  fixtures/weft/model-gateway-host-secrets.submission.json); an EnvVar secret of a host program is
  delivered into an environment file of its own.
- cloud.credentials: limit windows, counted; LoginRequired with login_retry_at; sessions carry
  attempts, rebinds, queue_wait_ms and last_model; RecordRequest / RequestRecorded; Capacity has
  usable_now, usable_with_weekly_room, usable_in_use and weekly_room_percent.
- KPIs credential_pool.* and model_endpoint.*: requests, success, client_error, throttled,
  server_error, in_flight, queued, time_to_first_byte_p50/p95, duration_p50/p95.
- Observability: trace streams, metric kind and unit, alert rules; telemetry declarations of a part,
  a link, a scope and the document.
- cloud.builds: the build pool block, component build-pool.

## Outcome

1. `task vendor-update REV=7cc0c24ee651837f55ece28d00f5008389a5c071` has run and
   `tools/check-vendor-lock.sh` passes; weft's files, generated code and tests follow.
2. weft's control host marks the platform scope from OpenScope's `platform` field and refuses a
   second open one with PlatformScopeTaken; `--secret-scope` is gone, and secret behaviours read the
   mark.
3. tools/local-weft.sh reads the secret grants from the submission's parts instead of writing them
   itself.
4. The credential-pool program records requests (RecordRequest), counts limit windows, keeps the
   new session figures and serves the new Capacity fields.
5. The gateway's `/stats` names follow the model_endpoint KPI names; the console reads them.
6. A block weft does not run yet (cloud.builds, the observability block) is listed as not run, the
   same way the step-refusal record lists a refused step.

## Scope

`ess/`, `product/cloud/crates/`, `product/console/`, `tests/fixtures/cloudspec/`,
`quality/spec-diff-acknowledgements.json`, `Taskfile.yml`, `tools/local-weft.sh`,
`tools/check.d/`, `deploy/local/`, `website/docs/`, `docs/`.

## Acceptance

1. `tools/check-vendor-lock.sh` exits 0.
2. A test opens two scopes with `platform: true` and reads the second refused PlatformScopeTaken.
3. A test applies the model-gateway-host architecture and reads the gateway part's grants from the
   submission, not from tools/local-weft.sh.
4. A test reads `/stats` and finds every model_endpoint KPI name.
5. `slot --timeout 30m sh -c 'tools/test-setup.d/10-generated.sh && task check'` exits 0.
