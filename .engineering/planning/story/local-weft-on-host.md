---
format: aep.planning-md/3
id: story:local-weft-on-host
kind: story
status: implemented
title: One local weft (control host, node agent, substrate) runs on the host as user units
relations:
- decomposes: epic:model-gateway
- serves: vision:weft
scope:
- confidence: cited
  path: tools/check.d/
- confidence: cited
  path: tools/local-weft.sh
- confidence: cited
  path: website/docs/run/control-host-and-node.md
revision: 7
transitions:
- {from: "draft", to: "proposed", at: "2026-11-29T03:50:21Z", actor: "human:operator", revision: 5}
- {from: "proposed", to: "active", at: "2026-11-29T03:50:21Z", actor: "human:operator", revision: 6, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-29T04:39:17Z", actor: "human:operator", revision: 7, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Found

On 2026-11-29 the owner, through cloudspec, asked to see the weft that is running, not fixture data.
No weft control host or weft-agent runs on this host. `website/docs/run/control-host-and-node.md`
describes the bring-up as manual steps:
- build;
- start the control host;
- send the operator commands from CreateCloud to ProvisionPoolNode;
- start a substrate daemon as a delegated user unit;
- start the node agent.

No script does all of these, and nothing keeps them running after a session ends.

## Outcome

1. `tools/local-weft.sh up|down|status` (POSIX sh) brings up one local weft on one machine:
   - builds the test build of the control host and the node agent;
   - copies both binaries to a state directory outside the repository;
   - starts the substrate daemon, the control host and the node agent as transient units of the
     user's systemd manager, so they outlive the shell that started them;
   - sends the operator steps up to a joined node.
   `down` stops the units and keeps the state. `status` prints the units, the control host's
   address and the node's state.
2. The control host listens on loopback on a fixed port that the script names.
3. Once story model-gateway-host-programs lands, `up` can apply the model-gateway-host submission
   with weft's stub binding.
4. The run page of the docs describes the script.

## Scope

`tools/local-weft.sh`, `tools/check.d/` (a self-test of its argument handling),
`website/docs/run/control-host-and-node.md`.

## Acceptance

1. On this host, `tools/local-weft.sh up` exits 0. `status` names three running units and one node
   in state Ready, or the state the agent reaches today.
2. `GET /weft/views/Nodes` on the control host lists that node.
3. A self-test in the gate checks the script's argument handling without starting anything. The gate
   exits 0.
