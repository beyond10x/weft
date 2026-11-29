---
format: aep.planning-md/3
id: story:state-upgrade-and-restart
kind: story
status: implemented
title: A state file survives an added optional field; instances leave Running after the substrate restarts
relations:
- decomposes: epic:model-gateway
- serves: vision:weft
scope:
- confidence: cited
  path: product/cloud/crates/weft-agent/
- confidence: cited
  path: product/cloud/crates/weft-bin/src/
- confidence: cited
  path: product/cloud/crates/weft-impl/src/behaviours/
- confidence: cited
  path: product/cloud/crates/weft-impl/src/storage/
- confidence: cited
  path: product/cloud/crates/weft-testkit/tests/
- confidence: cited
  path: tools/check.d/47-local-weft-selftest.sh
- confidence: cited
  path: tools/local-weft.sh
- confidence: cited
  path: website/docs/run/
revision: 12
transitions:
- {from: "draft", to: "proposed", at: "2026-11-29T11:18:49Z", actor: "human:operator", revision: 10}
- {from: "proposed", to: "active", at: "2026-11-29T11:18:49Z", actor: "human:operator", revision: 11, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-29T13:16:47Z", actor: "human:operator", revision: 12, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Found (local weft, 2026-11-29)

1. The control host built from main d47fa37 panicked at start on the state file of the previous
   build: `state file: a row of weft.infrastructure.NodePool does not decode: data: no member
   machine_failure` (weft-impl/src/storage/mod.rs:427). cloudspec 74a1185 added the optional field
   `NodePool.machine_failure`; a row written before it does not decode, so any pin that adds a field
   breaks every existing state file.
2. After `tools/local-weft.sh down` and `up`, the substrate daemon has ended every part, while the
   instances keep `Running` and their health `Ready`; `apply` then skips the release as applied
   and the gateway does not answer.
3. On a new state directory the first `up` starts the control host without `--secret-scope`, since
   the scope is made by the first `apply`; providers read no secret until a second `down` and `up`,
   which ends the parts (2).

## Outcome

1. A row written before an optional field existed decodes with that field absent; a required field
   missing still refuses with the field named.
2. When a node agent opens a new session after its substrate restarted, the instances it held and no
   longer runs leave Running (per the spec's node-report path); `apply` of the same source then starts
   them again.
3. `tools/local-weft.sh apply` restarts only the control host with `--secret-scope` once the scope
   exists, without ending the parts.

## Scope

`product/cloud/crates/weft-impl/src/storage/`, `product/cloud/crates/weft-agent/`,
`product/cloud/crates/weft-bin/src/`, `product/cloud/crates/weft-impl/src/behaviours/`,
`product/cloud/crates/weft-testkit/tests/`, `tools/local-weft.sh`,
`tools/check.d/47-local-weft-selftest.sh`, `website/docs/run/`.

## Acceptance

1. A test writes a NodePool row without `machine_failure` into a state file, starts the control host
   on it, and reads the pool with the field absent; a row missing a required field is refused naming
   it.
2. A test restarts a node's substrate under a running instance and reads the instance leave Running
   after the agent's next session; a following apply of the same source starts it again.
3. The local-weft self-test covers the control-host restart for the scope, and no part ends.
4. `slot --timeout 30m sh -c 'tools/test-setup.d/10-generated.sh && task check'` exits 0.
