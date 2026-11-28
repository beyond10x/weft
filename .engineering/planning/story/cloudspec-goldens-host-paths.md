---
format: aep.planning-md/3
id: story:cloudspec-goldens-host-paths
kind: story
status: active
title: The cloudspec goldens move to 90e1939, where host paths and data links reach weft
relations:
- decomposes: epic:cloudspec-submission
- serves: vision:weft
- depends_on: story:cloudspec-apply-args
scope:
- confidence: cited
  path: product/cloud/crates/weft-cloudspec/tests/
- confidence: cited
  path: product/cloud/crates/weft-testkit/tests/cloudspec_apply_args.rs
- confidence: cited
  path: product/cloud/crates/weft-testkit/tests/cloudspec_goldens.rs
- confidence: cited
  path: tests/fixtures/cloudspec/
revision: 4
transitions:
- {from: "draft", to: "proposed", at: "2026-11-28T20:12:58Z", actor: "human:operator", revision: 3}
- {from: "proposed", to: "active", at: "2026-11-28T20:12:58Z", actor: "human:operator", revision: 4, decided_on: {"recorded":{"approval":1}}}
---
## Epic

Decomposes `epic:cloudspec-submission`. cloudspec main 90e1939 (its PR 31) maps weft's host paths
(`story:slot-node-host-paths`, on weft main a8157dd): host-path volumes and data links of the
host-daemon example now reach weft, a data link maps with loss, and three refusals are new
(`weft_mount_not_same`, `weft_deployer_unresolved`, `weft_data_link_port`);
`weft_data_link_unsupported` is gone.

## Outcome

1. `tests/fixtures/cloudspec/` holds the goldens of cloudspec 90e1939 and `goldens.lock` names that
   commit: host-daemon sha256 0e883d34842037f29f99a666ad43234a9824dcf1125abe19ce3eb877d62f7adf,
   process 4c377003d8186d4dd9bee0664e9f982a50013af04bf391efcb82b945cc85192b; snippet, workload-config
   and workstation unchanged.
2. The named pin exception in weft-cloudspec's golden tests names pin 59129eb with goldens 90e1939
   (replacing 4510b4a); `story:cloudspec-pin-4510b4a` removes it.
3. weft-cloudspec accept tests follow the new mapped / mapped-with-loss / refused counts.
4. The host-daemon golden applied through the cloudspec route defines node-daemon's workload with
   the host-path volume the submission maps and records the data links it maps (with their port),
   and applies nothing it refuses.

## Scope

`tests/fixtures/cloudspec/`, `product/cloud/crates/weft-cloudspec/tests/`,
`product/cloud/crates/weft-testkit/tests/cloudspec_goldens.rs`,
`product/cloud/crates/weft-testkit/tests/cloudspec_apply_args.rs`.

## Acceptance

1. `tools/slow.d/30-cloudspec-goldens.sh` exits 0 against cloudspec 90e1939.
2. A testkit test applies the host-daemon golden and reads node-daemon's host-path volume and the
   mapped data links recorded; red before the fixtures move.
3. `slot --timeout 30m sh -c 'tools/test-setup.d/10-generated.sh && task check'` exits 0.
