---
format: aep.planning-md/3
id: story:stop-grace-overflow
kind: story
status: implemented
title: A stop grace or restart delay near the u64 limit does not panic the agent
relations:
- serves: vision:weft
scope:
- confidence: cited
  path: product/cloud/crates/weft-agent/src/follow/checks.rs
- confidence: cited
  path: product/cloud/crates/weft-agent/src/follow/supervise.rs
- confidence: cited
  path: product/cloud/crates/weft-agent/tests/process.rs
- confidence: cited
  path: product/cloud/crates/weft-platform/src/local/workloads.rs
revision: 6
transitions:
- {from: "draft", to: "proposed", at: "2026-11-28T22:26:15Z", actor: "human:operator", revision: 3}
- {from: "proposed", to: "active", at: "2026-11-28T22:26:16Z", actor: "human:operator", revision: 4, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-28T23:41:55Z", actor: "human:operator", revision: 6, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Found

Reported by the cloudspec session, read in the source at b16de3c: `duration()` in
`product/cloud/crates/weft-agent/src/follow/supervise.rs` accepts any `<n>s|m|h` whose seconds fit
in a u64. `product/cloud/crates/weft-platform/src/local/workloads.rs` adds it to an `Instant`:
line 741 `Instant::now() + rule.grace` (stop grace) and line 182 `Instant::now() + delay`
(restart delay). `Instant + Duration` panics on overflow, so a workload stating
`stop.grace: 18446744073709551615s` panics the agent when the workload stops.

## Outcome

1. A stop grace or restart delay too large to add to the current instant does not panic: the agent
   refuses the workload's rule at parse time with a named reason, or bounds the deadline; the
   choice and its bound are written in the code beside the parser.
2. No other `Instant + <workload-stated duration>` in `weft-platform` or `weft-agent` can panic.

## Scope

`product/cloud/crates/weft-agent/src/follow/supervise.rs`,
`product/cloud/crates/weft-platform/src/local/workloads.rs`, their tests.

## Acceptance

1. A test with `stop.grace` of `18446744073709551615s` panics before the change and passes after.
2. The same for `restart.delay`.
3. `slot --timeout 30m sh -c 'tools/test-setup.d/10-generated.sh && task check'` exits 0.
