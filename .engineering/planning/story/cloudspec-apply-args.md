---
format: aep.planning-md/3
id: story:cloudspec-apply-args
kind: story
status: draft
title: The cloudspec apply route carries a part's args into its workload's command
relations:
- decomposes: epic:cloudspec-submission
- serves: vision:weft
revision: 1
---
## Found

While moving the goldens (`story:cloudspec-goldens-env-process`): the cloudspec apply route
(`product/cloud/crates/weft-bin/src/cloudspec_apply.rs`) reads a part's `command` and ignores its
`args`. No supported part kind (snippet, process) carries `args` in the goldens today, so nothing
fails yet; cloudspec maps `args` since 73bb2b4.

## Outcome

The apply route appends a part's `args` to its command words for snippet and process parts, so the
workload's command is exactly what the submission names.

## Scope

`product/cloud/crates/weft-bin/src/cloudspec_apply.rs`, `product/cloud/crates/weft-testkit/tests/`.

## Acceptance

1. A testkit test applies a submission whose process part has `command` and `args` and reads the
   workload's command as the command words followed by the args.
2. `slot --timeout 30m sh -c 'tools/test-setup.d/10-generated.sh && task check'` exits 0.
