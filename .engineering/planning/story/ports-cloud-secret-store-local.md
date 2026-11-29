---
format: aep.planning-md/3
id: story:ports-cloud-secret-store-local
kind: story
status: implemented
title: 'The `secret-store` port: `ClusterStore` and signing keys'
relations:
- decomposes: epic:platform-ports
- serves: vision:weft
- depends_on: story:ports-spec-port-names
- decomposes: epic:model-gateway
- depends_on: story:provider-claude-adapter
scope:
- confidence: cited
  path: deploy/local/
- confidence: cited
  path: product/cloud/crates/weft-bin/src/
- confidence: cited
  path: product/cloud/crates/weft-impl/src/behaviours/
- confidence: cited
  path: product/cloud/crates/weft-platform/src/cloud.rs
- confidence: cited
  path: product/cloud/crates/weft-platform/src/local
- confidence: cited
  path: product/cloud/crates/weft-platform/src/providers.rs
- confidence: cited
  path: product/cloud/crates/weft-testkit/
- confidence: cited
  path: tools/local-weft.sh
- confidence: cited
  path: website/docs/run/
revision: 14
transitions:
- {from: "draft", to: "proposed", at: "2026-11-29T09:37:08Z", actor: "human:operator", revision: 12}
- {from: "proposed", to: "active", at: "2026-11-29T09:37:08Z", actor: "human:operator", revision: 13, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-29T10:45:43Z", actor: "human:operator", revision: 14, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Epic

Decomposes `epic:platform-ports`, epic scope "other ports designed, not built", and
`epic:model-gateway`. Design: `cloudspec@2ed72c2:docs/platform-ports.md` § 6 C6 (`secret-store`),
§ 8 (`local`: `ClusterStore`, an encrypted file in the state directory of the control host).

## Found (2026-11-29)

The owner chose the local secret store weft builds to hold the Runpod and Claude tokens (relayed by
cloudspec, 2026-11-29). cloudspec's rule: a value reaches a process only through the store or an
environment file, never as a literal. The owner enters each token himself; no session reads, writes
or prints a value. This story is narrowed to that path; signing keys (`create_key`, `sign`,
`public_key`) move to a later story.

## Context

- Operations built here: `probe(backend)`, `put(value) -> value_ref` (written once),
  `get(value_ref)` (only for a delivery), `disable(value_ref)`.
- Backend `ClusterStore` (`SecretBackendKind`, `ess/5-runtime/secrets.yaml`). The model holds
  references only; a value is written once, never returned by the API, never in logs or events
  (`docs/domain-sketch.md:421-427`).
- Refusals: `BackendUnavailable`, `ValueDisabled`, `NotServed`.

## Outcome

1. `ClusterStore`: an encrypted file in the control host's state directory, its key in a file of
   mode 0600 beside it; values keyed by `(secret_id, version_id)`.
2. An operator enters a value with one command of the weft CLI that reads it from standard input
   (no echo on a terminal) and sends `AddSecretVersion`; the command prints the secret's name and
   version only.
3. The provider registry's secret source reads from the store: a provider whose secret has an
   `Enabled` version is no longer `secret-missing`.
4. The credential pool's members get their token values at the pool's start through the store, by
   an environment file of mode 0600 that weft writes for that start and removes after, or by
   `DeliverSecret`; one `SecretDelivery` is recorded per start.
5. No value appears in a log line, an event, a view, an API answer or a test's output.

## Scope

`product/cloud/crates/weft-platform/src/cloud.rs`, `product/cloud/crates/weft-platform/src/local/`,
`product/cloud/crates/weft-platform/src/providers.rs`, `product/cloud/crates/weft-bin/src/`,
`product/cloud/crates/weft-impl/src/behaviours/`, `product/cloud/crates/weft-testkit/`,
`tools/local-weft.sh`, `deploy/local/`, `website/docs/run/`.

## Acceptance

1. A value added with `AddSecretVersion` (version `Enabled`) is delivered once at start, one
   `SecretDelivery` being recorded, and appears in no log line (a test greps every log and answer
   for a marker value).
2. The store file on disk does not contain the value in clear.
3. A provider with a stored secret leaves `secret-missing`; without one it stays there.
4. `slot --timeout 30m sh -c 'tools/test-setup.d/10-generated.sh && task check'` exits 0.
