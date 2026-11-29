---
format: aep.planning-md/3
id: story:gateway-probe-and-counters
kind: story
status: implemented
title: The gateway answers a probe and counts its requests by route and status; the console shows both
relations:
- decomposes: epic:model-gateway
- serves: vision:weft
- depends_on: story:cloudspec-pin-a910c53
scope:
- confidence: cited
  path: product/cloud/crates/weft-testkit/src/model_gateway.rs
- confidence: cited
  path: product/cloud/crates/weft-testkit/tests/
- confidence: cited
  path: product/console/
- confidence: cited
  path: tools/check.d/47-local-weft-selftest.sh
- confidence: cited
  path: tools/local-weft.sh
- confidence: cited
  path: website/docs/run/
revision: 10
transitions:
- {from: "draft", to: "proposed", at: "2026-11-29T11:01:50Z", actor: "human:operator", revision: 8}
- {from: "proposed", to: "active", at: "2026-11-29T11:01:50Z", actor: "human:operator", revision: 9, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-29T14:02:12Z", actor: "human:operator", revision: 10, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Found

The owner asked (relayed by cloudspec, 2026-11-29) for two things on the console's model gateway
page: a way to test that the gateway works, and the number of requests with their status codes.
The gateway program (`weft-testkit/src/model_gateway.rs`) keeps no counters; the console's server
forwards only GET and HEAD to the gateway. cloudspec is adding credential_pool and model_endpoint
KPIs (unit pool-kpis); its field list follows when it merges.

## Outcome

1. The gateway answers `POST /probe` with `{"model", "version"}`: it sends one fixed short input
   through its route and answers the route taken (local or hosted), the status, the time to first
   byte, the member bound (hosted) and the duration.
2. The gateway answers `GET /stats`: per route and status class (2xx, 4xx, 429, 5xx) the count per
   minute over the last 15 minutes, requests in flight and queued, time to first byte p50 and p95,
   and the last 50 requests (time, route, member, model, status, attempts, duration). Counters live
   in memory.
3. The console page has a "Send test request" action per model, which posts to the gateway's
   `/probe` through the console's server (the only POST it forwards), and a Requests section
   from `/stats`.
4. The same probe runs from `tools/local-weft.sh probe [model]` as a smoke test, exit 0 when every
   probed model answers 2xx.

## Scope

`product/cloud/crates/weft-testkit/src/model_gateway.rs`, `product/cloud/crates/weft-testkit/tests/`,
`product/console/`, `tools/local-weft.sh`, `tools/check.d/47-local-weft-selftest.sh`,
`website/docs/run/`.

## Acceptance

1. A test probes a local and a hosted model through the gateway with the stub provider and reads
   the route, status 200 and the member; a probe of an unknown model answers 404 with the route
   absent.
2. After three invokes (two 200, one 429 from the stub), `/stats` counts 2 in 2xx and 1 in 429 for
   the hosted route in the current minute, and lists three recent requests.
3. Playwright: the action shows the probe's route, status and member from a recorded answer; the
   console's server refuses a POST to any other gateway path with 405.
4. `slot --timeout 30m sh -c 'tools/test-setup.d/10-generated.sh && task check'` exits 0.
