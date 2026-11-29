---
format: aep.planning-md/3
id: story:cloudspec-pin-6f71abf
kind: story
status: implemented
title: weft vendors cloudspec's blocks at 6f71abf and builds with ESS 0.99.21
relations:
- decomposes: epic:cloud-blocks
- serves: vision:weft
- depends_on: story:cloudspec-pin-3f39b49
scope:
- confidence: cited
  path: .github/workflows/
- confidence: cited
  path: Taskfile.yml
- confidence: cited
  path: docs/
- confidence: cited
  path: ess/
- confidence: cited
  path: product/cloud/crates/
- confidence: cited
  path: quality/spec-diff-acknowledgements.json
- confidence: cited
  path: tests/fixtures/
- confidence: cited
  path: tools/
- confidence: cited
  path: website/docs/
revision: 13
transitions:
- {from: "draft", to: "proposed", at: "2026-11-29T18:01:44Z", actor: "human:operator", revision: 11}
- {from: "proposed", to: "active", at: "2026-11-29T18:01:44Z", actor: "human:operator", revision: 12, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-29T18:53:41Z", actor: "human:operator", revision: 13, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Found

cloudspec main 6f71abf (cloudspec#62), 2026-11-29:
1. 13 commands lose their `no-such-X` (exists: false) outcome: ChangeConfig, ChangeConfigOverride,
   ChangeScale, RemoveComponent, RemoveConfig, RemoveConfigOverride, RemoveFromBorder, RemoveLink,
   RemoveRoute, RemoveScale, RemoveTier, UnmountConfig and cloud.edge.RemoveEndpoint. An unknown
   subject answers unknown-X (unknown_instance). A subject of another formation answers NoSuch<X>
   from its own row, even when the formation in the request is missing.
2. A new cloudspec gate step, check:outcomes, refuses a new dead pair.
3. cloudspec's ESS pin is now 0.99.21 (`requires: ess 0.99.21`).

weft builds with ESS 0.99.18.

## Outcome

1. weft's ESS toolchain moves to 0.99.21 everywhere it is named (the gate, CI, the tools that fetch
   it, docs); generated code, goldens and acknowledgements follow.
2. `task vendor-update REV=6f71abf1dbe69b8c13958359d25fc5728a8a5f4c` has run and the lock check
   passes.
3. The behaviours of the 13 commands follow the new outcomes: an unknown subject answers its
   unknown outcome; a subject of another formation answers NoSuch<X> before a missing formation.
4. The state of the local weft opens with the new build.

## Scope

`ess/`, `product/cloud/crates/`, `tests/fixtures/`, `quality/spec-diff-acknowledgements.json`,
`Taskfile.yml`, `tools/`, `.github/workflows/`, `rust-toolchain.toml`, `docs/`, `website/docs/`.

## Acceptance

1. The lock check exits 0; the gate and CI read ESS 0.99.21 from one place.
2. A test per changed outcome family: unknown subject; subject of another formation with the
   request's formation missing.
3. `slot --timeout 30m sh -c 'tools/test-setup.d/10-generated.sh && task check'` exits 0 with ESS
   0.99.21 on PATH.
