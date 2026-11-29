---
format: aep.planning-md/3
id: story:runpod-idle-scale-down
kind: story
status: implemented
title: The gateway routes a model to a Runpod pod and, when enabled, stops the pod after idle time and resumes it on a request
relations:
- decomposes: epic:model-gateway
- serves: vision:weft
- depends_on: story:runpod-chunked-answers
scope:
- confidence: cited
  path: deploy/local/providers.json
- confidence: cited
  path: docs/
- confidence: cited
  path: product/cloud/crates/weft-platform/src/providers.rs
- confidence: cited
  path: product/cloud/crates/weft-platform/src/providers/runpod.rs
- confidence: cited
  path: product/cloud/crates/weft-testkit/src/model_gateway.rs
- confidence: cited
  path: product/cloud/crates/weft-testkit/tests/
- confidence: cited
  path: tools/local-weft.sh
- confidence: cited
  path: website/docs/
revision: 12
transitions:
- {from: "draft", to: "proposed", at: "2026-11-29T16:49:31Z", actor: "human:operator", revision: 10}
- {from: "proposed", to: "active", at: "2026-11-29T16:49:31Z", actor: "human:operator", revision: 11, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-29T18:17:41Z", actor: "human:operator", revision: 12, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Found

The owner, 2026-11-29: "runpod should scale down without activity (if enabled and configured)".

weft's runpod adapter can start, stop and remove a secure-cloud pod (story runpod-secure-pods), but
nothing calls it, and the gateway routes no model to a pod, so nothing knows whether a pod is in use.

## Outcome

1. The runpod provider entry takes a setting `pods`: each a pod id and the model it serves
   (`<name>@<version>`). The gateway routes that model to the pod's OpenAI-compatible endpoint
   (`https://<pod id>-8000.proxy.runpod.net/v1`; a `base_url` per pod overrides it, which tests point
   at a loopback stub). Its answers count in /stats like any other route.
2. The runpod provider entry takes a setting `scale_down`: `enabled` (default false) and
   `idle_seconds` (a positive number, required when enabled). With it enabled, the gateway stops a
   pod (podStop) when its route had no request for `idle_seconds`. A pod is stopped, not
   terminated: its volume stays.
3. With `scale_down` enabled, a request for the model of a stopped pod resumes it (podResume) and
   waits until the pod answers, at most `resume_seconds` (default 300); past that, the request
   answers 503 with error `pod_starting`. Concurrent requests share one resume.
4. Without `scale_down`, or with `enabled: false`, the gateway never stops or resumes a pod.
5. Every stop and resume is one log line (pod id, model, reason, idle time). No pod is created by
   this story; the pods are named by the operator.

## Scope

`product/cloud/crates/weft-platform/src/providers/runpod.rs`, `product/cloud/crates/weft-platform/src/providers.rs`,
`product/cloud/crates/weft-testkit/src/model_gateway.rs`, `product/cloud/crates/weft-testkit/tests/`,
`tools/local-weft.sh`, `deploy/local/providers.json`, `docs/`, `website/docs/`.

## Acceptance

1. With a loopback Runpod stub and a loopback pod stub: a request is answered through the pod; after
   `idle_seconds` (1 s in the test) without a request the stub records one podStop.
2. A request to a stopped pod records one podResume, waits for the pod stub, and is answered; two
   concurrent requests record one podResume.
3. A pod that does not answer within `resume_seconds` gives 503 `pod_starting`.
4. `scale_down` absent or disabled: no podStop after the idle time.
5. A config with `enabled: true` and no `idle_seconds` is refused at load.
6. `slot --timeout 30m sh -c 'tools/test-setup.d/10-generated.sh && task check'` exits 0.

Unverified against Runpod (docs only): podResume's input and the proxy URL form.
