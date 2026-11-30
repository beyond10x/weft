---
format: aep.planning-md/3
id: story:local-weft-providers-source
kind: story
status: implemented
title: local-weft apply keeps the state's providers file instead of copying the example over it
relations:
- serves: vision:weft
scope:
- confidence: cited
  path: tools/check.d/47-local-weft-selftest.sh
- confidence: cited
  path: tools/local-weft.sh
revision: 5
transitions:
- {from: "draft", to: "proposed", at: "2026-11-30T13:25:51Z", actor: "human:operator", revision: 3}
- {from: "proposed", to: "active", at: "2026-11-30T13:25:51Z", actor: "human:operator", revision: 4, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-30T13:54:21Z", actor: "human:operator", revision: 5, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Found

2026-11-30: `tools/local-weft.sh apply`, run from a tree with no `deploy/local/providers.local.json`
(git-ignored), copied the committed example `deploy/local/providers.json` over the state
directory's `providers.json` and the running local weft lost its registered pod. The apply
printed the source path, but nothing refused it. Passing `WEFT_LOCAL_PROVIDERS=<file>` worked.
`worktree discard-cache` also deletes the git-ignored file (seen earlier the same day).

## Outcome

1. `apply` keeps the state directory's `providers.json` when neither `WEFT_LOCAL_PROVIDERS` nor
   `deploy/local/providers.local.json` is given, instead of copying the committed example over it;
   the example is copied only when the state directory has no providers file yet.
2. The output says which file it took and why.

## Acceptance

1. A local-weft self-test case: with a state `providers.json` naming a pod and no local file in
   the tree, `apply` leaves the pod in place (red today: the example replaces it).
2. A case: with `WEFT_LOCAL_PROVIDERS` set, that file is taken.
3. The gate exits 0 with both cases in the run.
