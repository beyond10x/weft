---
format: aep.planning-md/3
id: story:cloudspec-pin-4510b4a
kind: story
status: archived
title: CLOUDSPEC_REV moves to the cloudspec commit the goldens are locked at, and the pin exception goes
relations:
- decomposes: epic:cloudspec-submission
- serves: vision:weft
- depends_on: story:cloudspec-goldens-env-process
revision: 3
transitions:
- {from: "draft", to: "archived", at: "2026-11-29T02:21:14Z", actor: "human:operator", revision: 3}
---
## Epic

Decomposes `epic:cloudspec-submission`. `goldens.lock` moves to cloudspec 4510b4a in
`story:cloudspec-goldens-env-process` while `CLOUDSPEC_REV` (the vendored blocks under `ess/cloud/`)
stays at 59129eb, allowed by one named exception in weft-cloudspec's golden tests. The blocks
differ between the two commits (between 59129eb and 73bb2b4 alone: 5 files under cloudspec
`blocks/`, +498/-31).

## Outcome

1. `CLOUDSPEC_REV` names 4d32491 or a later cloudspec main commit, through `task vendor-update`;
   `ess/cloud/` and `ess/cloud/cloud.lock` follow; weft's own files follow every changed block
   field and command.
2. The pin exception in weft-cloudspec's golden tests is removed; `goldens.lock` names the same
   commit as `CLOUDSPEC_REV`, with the goldens at that commit.
4. The block changes of cloudspec 4d32491 are followed (as cloudspec listed them): SubmitDeploymentSource
   takes a required `scopes` list for Cloudspec sources and none for other kinds
   (`ScopesOnlyForCloudspec`); ProvisionNode and ProvisionPoolNode take a `name` unique per cloud
   (`name-taken`), and weft's node name stops being the node id; plans refuse an unknown placement
   pool or host and an unplaced per scope (the apply-time refusals of slot-node-pool-placement move
   there); a Link names exactly one of `port` and `to_port` (`port-form`), and the hand-written
   `to_port` column of slot-node-network moves onto the vendored Link.
3. The cloudspec-sim experiments pass at the new pin.

## Scope

`Taskfile.yml` (CLOUDSPEC_REV), `ess/cloud/`, `ess/` weft files that follow block changes,
`product/cloud/crates/` where generated types change, `product/cloud/crates/weft-cloudspec/tests/`,
`quality/spec-diff-acknowledgements.json`.

## Acceptance

1. `ess specify validate --path ess --strict-requires` exits 0; `tools/check-spec-diff.sh
   --acknowledge` re-run after the last ess change.
2. `slot --timeout 30m sh -c 'tools/test-setup.d/10-generated.sh && task check'` exits 0 with no pin
   exception in the golden tests.
3. The simulator experiments pass (`task sim-install` then the sim lane).
