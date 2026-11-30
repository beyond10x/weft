---
format: aep.planning-md/3
id: story:managed-catalog-ai
kind: story
status: implemented
title: The managed-service catalog has a category ai with model-endpoint, vector and knowledge (engine cortex)
relations:
- decomposes: epic:cloud-blocks
- serves: vision:weft
- depends_on: story:cloudspec-pin-5535eb3
scope:
- confidence: cited
  path: Taskfile.yml
- confidence: cited
  path: docs/domain-sketch.md
- confidence: cited
  path: ess/
- confidence: cited
  path: product/cloud/crates/
- confidence: cited
  path: quality/spec-diff-acknowledgements.json
- confidence: cited
  path: tests/fixtures/
- confidence: cited
  path: tools/local-weft.sh
- confidence: cited
  path: website/docs/
revision: 12
transitions:
- {from: "draft", to: "proposed", at: "2026-11-29T22:43:00Z", actor: "human:operator", revision: 10}
- {from: "proposed", to: "active", at: "2026-11-29T22:43:01Z", actor: "human:operator", revision: 11, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-30T01:36:32Z", actor: "human:operator", revision: 12, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Found

The owner, 2026-11-29, relayed by the operator: the managed-service catalog (docs/domain-sketch.md
section 13) gets a category `ai` with `model-endpoint`, `vector` and a new `knowledge` offering
whose engine is cortex (github.com/beyond10x/cortex: knowledge instances, each one EKR store in
SQLite or PostgreSQL, fed on a schedule by the sources its spec connects). A control plane will
use that offering for its knowledge store.

weft's offering kinds are cloudspec's: OfferingKind is declared in the vendored services block
(ess/cloud/8-services/services.yaml: queue, stream, cache, kv, sql, object-store, search, vector,
scheduler, model-endpoint, sso). It has no `knowledge` kind and offerings have no category. weft
asked cloudspec for both on 2026-11-29.

## Outcome

1. docs/domain-sketch.md section 13 groups the offerings by category; category `ai` holds
   `model-endpoint`, `vector` and `knowledge`; `knowledge` is described: a knowledge store whose
   instance is one EKR store, behind the engine cortex, with its own ESS system as every offering.
2. weft pins the cloudspec commit that adds the kind `knowledge` and the category; generated code,
   goldens and acknowledgements follow.
3. The engine cortex is registered for the kind `knowledge` and the offering `knowledge` is
   published in category `ai` where weft seeds its catalog (the local weft at least), so the
   Offerings view lists it under `ai`.
4. The website's catalog page (if one exists) shows the category.

## Scope

`docs/domain-sketch.md`, `ess/`, `tests/fixtures/`, `quality/spec-diff-acknowledgements.json`,
`Taskfile.yml`, `product/cloud/crates/`, `tools/local-weft.sh`, `website/docs/`.

## Acceptance

1. The lock check exits 0 at the new cloudspec pin.
2. A test: after the catalog seed, the Offerings view lists `knowledge` with category `ai` and
   engine cortex; `model-endpoint` and `vector` are in `ai` too.
3. `slot --tokens 4 --timeout 30m sh -c 'tools/test-setup.d/10-generated.sh && task check'` exits 0.
