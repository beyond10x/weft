---
format: aep.planning-md/3
id: story:provider-https-client
kind: story
status: implemented
title: The provider registry and the gateway reach providers over https
relations:
- decomposes: epic:model-gateway
- serves: vision:weft
scope:
- confidence: cited
  path: Cargo.lock
- confidence: cited
  path: docs/provider-registry.md
- confidence: cited
  path: product/cloud/crates/weft-platform/Cargo.toml
- confidence: cited
  path: product/cloud/crates/weft-platform/src/providers/
- confidence: cited
  path: product/cloud/crates/weft-testkit/Cargo.toml
- confidence: cited
  path: product/cloud/crates/weft-testkit/src/http_json.rs
- confidence: cited
  path: product/cloud/crates/weft-testkit/src/model_gateway.rs
- confidence: cited
  path: product/cloud/crates/weft-testkit/tests/
- confidence: cited
  path: website/docs/run/
revision: 13
transitions:
- {from: "draft", to: "proposed", at: "2026-11-29T10:58:02Z", actor: "human:operator", revision: 11}
- {from: "proposed", to: "active", at: "2026-11-29T10:58:03Z", actor: "human:operator", revision: 12, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-29T12:01:32Z", actor: "human:operator", revision: 13, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Found

The provider registry's client (`weft-platform/src/providers/http.rs`, `PlainHttp`) speaks
`http://` only and answers an `https://` address `TransportError::Unsupported`; on the local weft
Runpod shows `Failing, transport-unsupported`. The gateway program (`weft-testkit`'s
`model_gateway.rs` through `http_json.rs`) calls its provider over plain HTTP too, so it can reach
the stub provider and not a hosted API. The owner is about to enter the Runpod key and Claude
tokens into the local secret store. rustls 0.23 is already in Cargo.lock.

## Outcome

1. The provider registry's client speaks `https://` with rustls, verifying the server against the
   host's root certificates; a certificate that does not verify is refused with a reason naming the
   host, never a header or a body.
2. The gateway's client to its provider speaks `https://` the same way.
3. `http://` keeps working for stubs on loopback.
4. A secret in a request header appears in no error, log line or answer.

## Scope

`product/cloud/crates/weft-platform/src/providers/`, `product/cloud/crates/weft-platform/Cargo.toml`,
`product/cloud/crates/weft-testkit/src/http_json.rs`, `product/cloud/crates/weft-testkit/src/model_gateway.rs`,
`product/cloud/crates/weft-testkit/Cargo.toml`, `product/cloud/crates/weft-testkit/tests/`, `Cargo.lock`,
`docs/provider-registry.md`, `website/docs/run/`.

## Acceptance

1. A test runs a TLS stub on loopback with a certificate made in the test, trusted through a root
   given to the client, and reads a 200 through both clients.
2. The same stub with a root the client does not trust is refused, and the error names the host.
3. No test makes a request that leaves the host.
4. `slot --timeout 30m sh -c 'tools/test-setup.d/10-generated.sh && task check'` exits 0.
