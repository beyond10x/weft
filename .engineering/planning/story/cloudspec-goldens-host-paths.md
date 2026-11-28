---
format: aep.planning-md/3
id: story:cloudspec-goldens-host-paths
kind: story
status: implemented
title: The cloudspec goldens move to a76f807, where host paths, served ports and links on their carriers reach weft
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
revision: 7
transitions:
- {from: "draft", to: "proposed", at: "2026-11-28T20:12:58Z", actor: "human:operator", revision: 3}
- {from: "proposed", to: "active", at: "2026-11-28T20:12:58Z", actor: "human:operator", revision: 4, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-28T21:17:28Z", actor: "human:operator", revision: 7, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Epic

Decomposes `epic:cloudspec-submission`. cloudspec main 90e1939 (its PR 31), then a76f807 (its PR 33, data links only on a mapped carrier port) maps weft's host paths
(`story:slot-node-host-paths`, on weft main a8157dd): host-path volumes and data links of the
host-daemon example now reach weft, a data link maps with loss, and three refusals are new
(`weft_mount_not_same`, `weft_deployer_unresolved`, `weft_data_link_port`);
`weft_data_link_unsupported` is gone.

## Outcome

1. `tests/fixtures/cloudspec/` holds the goldens of cloudspec a76f807 and `goldens.lock` names that
   commit: host-daemon sha256 cf973f34bf5adc3ca2c5ced83934e62142313a9ad4a0da0ff353a0f8beecbca7,
   process f0b5c1149c175a8ba5d5b4508029382e7fe90d9385e59dd76ff1b13a65d51b1e, workload-config 898516f1d9dd3db718cc298557b0b39f745095a83e2c2e15eb5fadb21645ee6b, workstation 64385213c4fee2af137ba7da197d7a8a2cf18b5ca037f3d78ec8fe531ba40c85; snippet
   unchanged.
2. The named pin exception in weft-cloudspec's golden tests names pin 59129eb with goldens a76f807
   (replacing 4510b4a); `story:cloudspec-pin-4510b4a` removes it.
3. weft-cloudspec accept tests follow the new mapped / mapped-with-loss / refused counts.
4. The host-daemon golden applied through the cloudspec route defines the workloads of the parts it
   maps with their host-path volumes and served ports, records the links it maps on their carrier
   ports, and applies nothing it refuses (at a76f807 node-daemon is refused whole,
   `weft_run_as_not_deployer`, so pool-daemon carries the check).

## Scope

`tests/fixtures/cloudspec/`, `product/cloud/crates/weft-cloudspec/tests/`,
`product/cloud/crates/weft-testkit/tests/cloudspec_goldens.rs`,
`product/cloud/crates/weft-testkit/tests/cloudspec_apply_args.rs`.

## Acceptance

1. `tools/slow.d/30-cloudspec-goldens.sh` exits 0 against cloudspec a76f807.
2. A testkit test applies the host-daemon golden and reads pool-daemon's volumes, served ports and
   the links recorded on their carriers; red before the fixtures move.
3. `slot --timeout 30m sh -c 'tools/test-setup.d/10-generated.sh && task check'` exits 0.
