---
format: aep.planning-md/3
id: story:runpod-chunked-answers
kind: story
status: implemented
title: The provider HTTP client reads a chunked answer, so the runpod provider lists Runpod's GPU types
relations:
- decomposes: epic:model-gateway
- serves: vision:weft
scope:
- confidence: cited
  path: product/cloud/crates/weft-platform/src/providers/http.rs
- confidence: cited
  path: product/cloud/crates/weft-platform/tests/
revision: 6
transitions:
- {from: "draft", to: "proposed", at: "2026-11-29T16:21:54Z", actor: "human:operator", revision: 4}
- {from: "proposed", to: "active", at: "2026-11-29T16:21:54Z", actor: "human:operator", revision: 5, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-29T17:12:11Z", actor: "human:operator", revision: 6, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Found

With the key entered and main 35bc606 running, the runpod provider reads `Failing unexpected-answer`.
Runpod answers `query { gpuTypes { … } }` with `Transfer-Encoding: chunked`; the two other queries
carry `Content-Length` (read 2026-11-29 over HTTP/1.1 with `Connection: close`). The provider HTTP
client (`weft-platform/src/providers/http.rs`, `parse`) refuses any transfer encoding as
`Malformed`, which the adapter maps to `UnexpectedAnswer`.

## Outcome

1. The provider HTTP client reads a chunked body (chunk sizes in hex, optional extensions, the
   last chunk, trailers) and still refuses a malformed chunk, a body that ends early, and any
   transfer encoding other than `chunked`.
2. With the local weft's key, the runpod provider reads `Ready` and lists Runpod's GPU types and
   endpoints.

## Scope

`product/cloud/crates/weft-platform/src/providers/http.rs`, `product/cloud/crates/weft-platform/`
tests.

## Acceptance

1. A test with a loopback stub that answers chunked: the body arrives whole; a stub that answers a
   bad chunk size or ends inside a chunk is refused.
2. A runpod adapter test whose stub answers `gpuTypes` chunked lists the types.
3. `slot --timeout 30m sh -c 'tools/test-setup.d/10-generated.sh && task check'` exits 0.
