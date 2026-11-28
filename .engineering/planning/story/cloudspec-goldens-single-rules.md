---
format: aep.planning-md/3
id: story:cloudspec-goldens-single-rules
kind: story
status: implemented
title: The cloudspec goldens move to 0319367, where limits, priority, environment files, reload and checks reach weft
relations:
- decomposes: epic:cloudspec-submission
- serves: vision:weft
- depends_on: story:cloudspec-goldens-host-paths
scope:
- confidence: cited
  path: product/cloud/crates/weft-cloudspec/tests/
- confidence: cited
  path: product/cloud/crates/weft-testkit/tests/
- confidence: cited
  path: tests/fixtures/cloudspec/
revision: 5
transitions:
- {from: "draft", to: "proposed", at: "2026-11-28T21:36:09Z", actor: "human:operator", revision: 3}
- {from: "proposed", to: "active", at: "2026-11-28T21:36:09Z", actor: "human:operator", revision: 4, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-28T22:15:42Z", actor: "human:operator", revision: 5, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Epic

Decomposes `epic:cloudspec-submission`. cloudspec main 0319367 (its PR 35) generates its weft target
against weft main 53f0b29 (`story:slot-node-single-rules`): limits, priority, environment files,
upgrade restart and reload, exec checks and parity map. Still refused by name: `limits.open_files`
(`weft_open_files_unsupported`), a check the node does not run (`weft_check_unsupported`),
`upgrade.reload.new_pid: true` (whole part), an environment file path naming `${instance}`, and the
stop rule (`weft_stop_unsupported`).

## Outcome

1. `tests/fixtures/cloudspec/` holds the goldens of cloudspec 0319367 and `goldens.lock` names that
   commit: host-daemon sha256 1d4d7187594ceec9295915723853fca98080045380048c0cb512a87bdd6c7996,
   process c4151d81ac4979778db5c5b6f568d82c6983fe1afdc1509334eef9545bf65ac6; snippet,
   workload-config and workstation unchanged.
2. The pin exception names pin 59129eb with goldens 0319367; accept counts follow.
3. The host-daemon and process goldens apply with the limits, priority, environment files, reload
   and checks they now map, and nothing they refuse.

## Scope

`tests/fixtures/cloudspec/`, `product/cloud/crates/weft-cloudspec/tests/`,
`product/cloud/crates/weft-testkit/tests/cloudspec_goldens.rs`,
`product/cloud/crates/weft-testkit/tests/cloudspec_apply_args.rs`,
`product/cloud/crates/weft-testkit/tests/release_later_steps.rs`.

## Acceptance

1. `tools/slow.d/30-cloudspec-goldens.sh` exits 0 against cloudspec 0319367.
2. Testkit tests read the newly mapped fields on the applied workloads; red before the fixtures move.
3. `slot --timeout 30m sh -c 'tools/test-setup.d/10-generated.sh && task check'` exits 0.
