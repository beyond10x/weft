---
format: aep.planning-md/3
id: dependency-blocker:ess-witness-row-guard
kind: dependency-blocker
status: open
title: ess generates no witness for a guard over a stored field when the creating command refuses a duplicate across rows
relations:
- blocks: story:container-image-on-node-spec
withholds: test_result
revision: 1
---
## The dependency

Acceptance 2 of story:container-image-on-node-spec needs a passing scenario for `not-own-node` of
`weft.node.RecordImagePresent` and `weft.node.RecordImageFailed`. ess 0.99.21 to 0.99.25 generate
none (ESS-SYNTH-001, no witness): the creating command's duplicate check across rows
(`PrepareImage`, refusal `ImageAlreadyPresent`) is read as changing every row, so no witness
reaches the later `node_id` guard. ess confirmed the cause on 2026-11-30 and tracks it in its
story `a-caller-guard-over-a-stored-field-is-witnessed-where-the-creating-command-also-refuses-a-duplicate-across-rows`
(draft). The only route until it ships is to drop the row-set guard from `PrepareImage`, which
loses the `already-present` outcome.

The second half of acceptance 2, `tools/synth-domain.sh node` finishing, waits on ess 0.99.23
("synthesis of a command with several row-set refusals no longer grows with each one"): rerun
it under a memory cap once tagged and send ess the peak and the time if it still grows.

## Clears when

ess ships the story above in a release weft pins, and `tools/synth-domain.sh node` on that
release lists both scenarios in `.check/synth-node/report.json`.
