---
format: aep.planning-md/3
id: story:cloudspec-parts-by-kind
kind: story
status: implemented
title: weft tells workload and scope parts by kind as well as by block
relations:
- serves: vision:weft
scope:
- confidence: cited
  path: product/cloud/crates/weft-bin/src/cloudspec_apply.rs
- confidence: cited
  path: product/cloud/crates/weft-bin/tests/
- confidence: cited
  path: product/cloud/crates/weft-cloudspec/src/lib.rs
- confidence: cited
  path: product/cloud/crates/weft-cloudspec/tests/
- confidence: cited
  path: product/cloud/crates/weft-testkit/src/cloudspec.rs
- confidence: cited
  path: product/cloud/crates/weft-testkit/tests/
revision: 5
transitions:
- {from: "draft", to: "proposed", at: "2026-11-28T23:49:05Z", actor: "human:operator", revision: 3}
- {from: "proposed", to: "active", at: "2026-11-28T23:49:05Z", actor: "human:operator", revision: 4, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-29T00:56:43Z", actor: "human:operator", revision: 5, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Found

cloudspec is moving to `cloudspec-architecture/2` (an owner decision on the cloudspec side): every
part names one `kind:` and `block:` is refused. weft reads `block` from the architecture embedded
in a submission (weft main 0c9e03b):

- `product/cloud/crates/weft-bin/src/cloudspec_apply.rs:455` and `:1018`: only parts with
  `block: workloads` become workloads;
- `product/cloud/crates/weft-cloudspec/src/lib.rs:346`: the scope part must have `block: scope`.

With `block` gone, weft would apply no workload and find no scope placement. cloudspec's mapping
(sent by the cloudspec session): block workloads = kinds service, process, agent, frontend,
snippet, ess_system; block scope = kind scope; kind names are unique across blocks, and
`format.json` carries the kind -> block map.

## Outcome

1. weft takes a part as a workload when `block == "workloads"` or its `kind` is one of service,
   process, agent, frontend, snippet, ess_system; and as the scope part when `block == "scope"`
   or `kind == "scope"`. weft main works on submissions of cloudspec before and after the change.
2. The workload kinds are one list in one place in weft, named by the tests.
3. No other read of `block` remains in weft product code.

The `block` branch is dropped with the golden update to cloudspec-architecture/2, in a later story.

## Scope

`product/cloud/crates/weft-bin/src/cloudspec_apply.rs`,
`product/cloud/crates/weft-cloudspec/src/lib.rs`, `product/cloud/crates/weft-testkit/src/cloudspec.rs`,
tests of weft-bin, weft-cloudspec and weft-testkit.

## Acceptance

1. A submission whose parts carry only `kind:` (each of the six workload kinds, and `scope`)
   applies the same workloads and scope placement as the same submission with `block:`; the test
   fails before the change.
2. The current goldens still apply unchanged.
3. `slot --timeout 30m sh -c 'tools/test-setup.d/10-generated.sh && task check'` exits 0.
