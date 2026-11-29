---
format: aep.planning-md/3
id: story:console-live-control-host
kind: story
status: implemented
title: The console reads its views from a running control host
relations:
- decomposes: epic:model-gateway
- serves: vision:weft
scope:
- confidence: cited
  path: product/console/
- confidence: cited
  path: website/docs/run/consoles.md
revision: 6
transitions:
- {from: "draft", to: "proposed", at: "2026-11-29T03:50:21Z", actor: "human:operator", revision: 4}
- {from: "proposed", to: "active", at: "2026-11-29T03:50:21Z", actor: "human:operator", revision: 5, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-29T04:39:17Z", actor: "human:operator", revision: 6, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Found

The consoles answer every read from fixture files and send no command
(`website/docs/run/consoles.md`, note "Fixture data"). The control host serves
`GET /weft/views/<View>` and `POST /weft/commands/<Command>`. In its test build, the caller is named
in the header `X-Weft-Caller`. On 2026-11-29 the owner asked, through cloudspec, for the console to
read from a running control host. The first pages are:
- the operator Overview;
- the operator Nodes, with the GPU devices once node-gpu-facts lands;
- the account Formations and Workloads.

## Outcome

1. The console takes a control host base URL from an environment variable at dev and preview time.
   With it set, the pages read their views from that control host. The dev server proxies the
   requests, so the browser makes no cross-origin call. Each request names the page's actor in
   `X-Weft-Caller`.
2. Without the variable, the console reads the fixtures as today. Its tests, ratchets and the
   console ux loop do not change.
3. A view the control host cannot answer shows an error state on its page. The page never falls back
   to fixture data without saying so.
4. Commands stay as they are in this story; sending them is a later story.
5. The docs page of the consoles says how to point the console at a control host.

## Scope

`product/console/`, `website/docs/run/consoles.md`.

## Acceptance

1. A test starts an in-process control host, or a recorded HTTP stub of one, on loopback. It points
   the console's data source at it and reads the Nodes view rows the control host returns, not the
   fixture rows.
2. A test with an unreachable base URL reads the error state.
3. The gate `slot --timeout 30m sh -c 'tools/test-setup.d/10-generated.sh && task check'` exits 0,
   and console ux shows 0 violations.
