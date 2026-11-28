---
format: aep.planning-md/3
id: story:released-assignment-start-race
kind: story
status: implemented
title: 'A released assignment''s process is not started: the 409 assignment-not-held race in the process test is named and fixed'
relations:
- decomposes: epic:slot-node-daemon
- serves: vision:weft
revision: 4
transitions:
- {from: "draft", to: "proposed", at: "2026-11-28T18:32:26Z", actor: "human:operator", revision: 2, decided_on: {"recorded":{"approval":1}}}
- {from: "proposed", to: "active", at: "2026-11-28T18:32:26Z", actor: "human:operator", revision: 3, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-28T19:14:20Z", actor: "human:operator", revision: 4, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Found

While building `story:slot-node-host-paths`, the test
`process::a_released_assignment_stops_its_process_with_the_workloads_grace_and_kill_scope`
(`product/cloud/crates/weft-agent/tests/process.rs`) failed 2 times in about 16 runs:
`StartProcess` answered 409 `assignment-not-held`. The release of the assignment and the agent's
start of the process race. Not yet known whether the test orders its steps wrongly or the agent
starts a process of an assignment it is about to lose.

## Outcome

1. The cause is named: a test ordering fault or a product race, with the log lines that show it.
2. A product race is fixed in the agent (a released assignment's process is never started, or its
   refused start is reported once and not retried); a test fault is fixed in the test.
3. The test passes 50 runs in a row.

## Scope

`product/cloud/crates/weft-agent/tests/process.rs`, `product/cloud/crates/weft-agent/src/follow.rs`,
`product/cloud/crates/weft-agent/src/follow/supervise.rs`.

## Acceptance

1. `slot --timeout 30m sh -c 'tools/test-setup.d/10-generated.sh && cargo nextest run -p weft-agent
   --no-fail-fast -E "test(a_released_assignment_stops)" --retries 0'` run 50 times: 0 failures.
2. `slot --timeout 30m sh -c 'tools/test-setup.d/10-generated.sh && task check'` exits 0.
