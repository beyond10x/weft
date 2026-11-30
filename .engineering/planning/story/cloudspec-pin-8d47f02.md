---
format: aep.planning-md/3
id: story:cloudspec-pin-8d47f02
kind: story
status: implemented
title: 'weft vendors cloudspec''s blocks at 8d47f02: package registries and the development category'
relations:
- decomposes: epic:cloud-blocks
- serves: vision:weft
- depends_on: story:managed-catalog-ai
scope:
- confidence: cited
  path: console/
- confidence: cited
  path: docs/
- confidence: cited
  path: ess/
- confidence: cited
  path: product/
- confidence: cited
  path: quality/spec-diff-acknowledgements.json
- confidence: cited
  path: tests/fixtures/
- confidence: cited
  path: tools/
- confidence: cited
  path: vendor/
- confidence: cited
  path: website/docs/
revision: 13
transitions:
- {from: "draft", to: "proposed", at: "2026-11-30T01:48:39Z", actor: "human:operator", revision: 11}
- {from: "proposed", to: "active", at: "2026-11-30T01:48:40Z", actor: "human:operator", revision: 12, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-30T02:59:55Z", actor: "human:operator", revision: 13, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Found

cloudspec main 8d47f020bae584f446e989fba0661da7a2401ba7, 2026-11-30 (the owner's ask: self-developed
artifact registries as hosted or managed services in weft):
1. A layer-1 contract package_registry (contracts/core/package_registry.yaml): operations publish,
   fetch, list_versions, resolve, withdraw; refusals access_denied, version_exists,
   version_unknown, version_unresolved, upstream_digest_changed; guarantees format (go_module,
   maven, npm, helm, crate), upstream (none, mirror), durability; access default deny. A need names
   its format (rule need_format).
2. OfferingKind gains go-proxy, maven-repository, npm-registry, helm-repository, crate-registry and
   container-registry in a new OfferingCategory development, with Optional attributes contract and
   format.
3. A Namespace manifest file is now 00-namespace-<ns>.yaml; a binding's network.addresses
   {<host>: <IP/CIDR>} allows host-name egress; translate agenticspec lowers names to RFC 1123
   labels.

weft pins cloudspec 9b2cd64. weft's PublishOffering maps each kind to its category with an
exhaustive match, so the new kinds do not compile until mapped.

## Outcome

1. `task vendor-update REV=8d47f020bae584f446e989fba0661da7a2401ba7` has run; the lock check
   passes; generated code, goldens and acknowledgements follow.
2. PublishOffering maps the six new kinds to development and carries contract and format.
3. weft accepts a submission whose part needs package_registry with a format, and refuses one
   without a format as cloudspec's rule does, or the story records which layer checks it.
4. Where weft reads a Namespace manifest by file name or a binding's network section, it follows
   the new forms, or the story records that weft reads neither.
5. docs/domain-sketch.md section 13 and the catalog page list the development category. No engine
   is seeded for the new kinds: each will be built in-house, and none exists yet.

## Scope

`ess/`, `tests/fixtures/`, `quality/spec-diff-acknowledgements.json`, `Taskfile.yml`,
`product/cloud/crates/`, `tools/`, `docs/`, `website/docs/`.

## Acceptance

1. The lock check exits 0 at 8d47f02.
2. A test: every one of the six kinds publishes in category development; a need on
   package_registry without a format is refused where weft checks needs.
3. `slot --tokens 7 --timeout 30m sh -c 'tools/test-setup.d/10-generated.sh && task check'` exits 0.
