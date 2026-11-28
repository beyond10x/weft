---
format: aep.planning-md/3
id: story:platform-socket-path-short
kind: story
status: implemented
title: weft-platform tests bind their sockets under a short path, so the gate passes in a long worktree path
relations:
- serves: vision:weft
revision: 4
transitions:
- {from: "draft", to: "proposed", at: "2026-11-28T18:45:05Z", actor: "human:operator", revision: 2, decided_on: {"recorded":{"approval":1}}}
- {from: "proposed", to: "active", at: "2026-11-28T18:45:05Z", actor: "human:operator", revision: 3, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-28T19:14:20Z", actor: "human:operator", revision: 4, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Found

Two weft-platform tests bind a Unix socket under `CARGO_TARGET_TMPDIR`
(`product/cloud/crates/weft-platform/tests/main.rs:970`, `target/tmp/floor-each-<pid>.sock`). In a
worktree whose path is 84 bytes or longer the socket path passes the 108-byte SUN_LEN limit and the
bind fails ("path must be shorter than SUN_LEN"). Seen in three managed worktrees on 2026-11-28
(stories apply-workloads and release-assignment-closes-sessions); a red gate in a worktree that has
nothing to do with sockets.

## Outcome

The tests bind their sockets under a short directory that does not depend on the checkout path
(for example a directory under the runtime directory or `/tmp` with a short unique name, removed
after the test), so the gate passes in any worktree.

## Scope

`product/cloud/crates/weft-platform/tests/main.rs` and any helper it uses for socket paths.

## Acceptance

1. In a worktree whose path is at least 100 bytes, `slot --timeout 30m sh -c
   'tools/test-setup.d/10-generated.sh && task test'` exits 0.
2. No socket file is left behind after the run.
