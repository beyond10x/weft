---
format: aep.planning-md/3
id: story:cloudspec-apply-args
kind: story
status: implemented
title: The cloudspec apply route carries a part's args into its workload's command
relations:
- decomposes: epic:cloudspec-submission
- serves: vision:weft
scope:
- confidence: cited
  path: product/cloud/crates/weft-bin/src/cloudspec_apply.rs
- confidence: cited
  path: product/cloud/crates/weft-testkit/tests/
revision: 6
transitions:
- {from: "draft", to: "proposed", at: "2026-11-28T19:04:30Z", actor: "human:operator", revision: 3, decided_on: {"recorded":{"approval":1}}}
- {from: "proposed", to: "active", at: "2026-11-28T19:04:30Z", actor: "human:operator", revision: 4, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-28T20:16:11Z", actor: "human:operator", revision: 6, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Found

While moving the goldens (`story:cloudspec-goldens-env-process`): the cloudspec apply route
(`product/cloud/crates/weft-bin/src/cloudspec_apply.rs`) reads a part's `command` and ignores its
`args`. No supported part kind (snippet, process) carries `args` in the goldens today, so nothing
fails yet; cloudspec maps `args` since 73bb2b4.

## Outcome

1. The apply route appends a part's `args` to its command words for snippet and process parts, so
   the workload's command is exactly what the submission names.
2. The apply route applies nothing the submission's coverage refuses inside a mapped part: a refused
   volume (`weft_host_path_unsupported`) is not passed to DefineWorkload and a refused link
   (`weft_data_link_unsupported`) is not recorded (found with the host-daemon golden at cloudspec
   4510b4a: node-daemon volumes[0], links[4] and links[5]).

## Scope

`product/cloud/crates/weft-bin/src/cloudspec_apply.rs`, `product/cloud/crates/weft-testkit/tests/`.

## Acceptance

0. A testkit test applies the host-daemon golden and reads no volume on node-daemon's workload and
   no recorded data link.
1. A testkit test applies a submission whose process part has `command` and `args` and reads the
   workload's command as the command words followed by the args.
2. `slot --timeout 30m sh -c 'tools/test-setup.d/10-generated.sh && task check'` exits 0.
