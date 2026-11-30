---
format: aep.planning-md/3
id: story:cloudspec-pin-a8e1de6
kind: story
status: active
title: 'weft vendors cloudspec a8e1de6: a not_expressed coverage entry is left out and listed, the apply goes on'
relations:
- decomposes: epic:container-runtime
- serves: vision:weft
- depends_on: story:cloudspec-pin-48a2311
scope:
- confidence: cited
  path: Taskfile.yml
- confidence: cited
  path: ess/
- confidence: cited
  path: product/cloud/crates/weft-bin/src/cloudspec_apply.rs
- confidence: cited
  path: product/cloud/crates/weft-bin/tests/
- confidence: cited
  path: product/cloud/crates/weft-cloudspec/tests/
- confidence: cited
  path: product/cloud/crates/weft-controllers/tests/
- confidence: cited
  path: product/cloud/crates/weft-impl/src/behaviours/
- confidence: cited
  path: product/cloud/crates/weft-testkit/tests/
- confidence: cited
  path: quality/spec-diff-acknowledgements.json
- confidence: cited
  path: tests/fixtures/
- confidence: cited
  path: website/docs/run/cloudspec-submission.md
revision: 5
transitions:
- {from: "draft", to: "proposed", at: "2026-11-30T16:20:18Z", actor: "human:operator", revision: 4}
- {from: "proposed", to: "active", at: "2026-11-30T16:20:18Z", actor: "human:operator", revision: 5, decided_on: {"recorded":{"approval":1}}}
---
## Found

cloudspec main a8e1de69de99c7dec63e33895fe4a76204775903 (PR #86), 2026-11-30, range
48a23113..a8e1de69 (PRs #82 to #86):
1. `cloudspec-coverage/1` gains the entry status `not_expressed` with `reason` and an optional
   `gap`, and `counts.not_expressed` (absent when 0). Such an object is one the source holds and
   cloudspec does not express yet: left out of what the step writes, the rest written, the run
   goes on; a step's `status` reads it as a loss, never as refused (cloudspec c1b38be,
   `crates/cloudspec/src/cover.rs`, `docs/layers/layout.md`). The format stays `/1`.
2. Check rule `agent_digest_missing` (cloudspec 29ce096, `crates/cloudspec/src/arch/rules.rs`):
   an agent workload needs `package.agent.digest` (`sha256:<64 hex>`) and a `package.runtime`
   naming an image or a role. Goldens `fixtures/weft/workload-config.submission.json` and
   `workstation.submission.json` regenerated: agent documents carry no `format` line, so their
   agent digests and the architecture digests changed; coverage counts unchanged (5/0/11 and
   4/0/29). The other five goldens and the three `cloudspec-format` copies are byte-equal.
3. Blocks: `cloud.scope.Toleration`, `Scope.tolerations` and `OpenScope.tolerations`
   (`story:scope-tolerations`); `NodeRequirement.apart` (`story:workload-node-separation`);
   `Formation.tiers_strict` and `Tier.reaches` (`story:tier-rules`). All Optional.
4. `generate weft` maps a workload's `node.apart` in a scope placed on one host with loss (row 87,
   `NODE_APART_ONE_HOST`); check rules `tier_reach`, `tier_skip`, `tier_missing`.

weft pins 48a2311 (`Taskfile.yml:4`, `ess/cloud/cloud.lock:2`,
`tests/fixtures/cloudspec/goldens.lock:1`, `tests/fixtures/cloudspec-format/format.lock:1`,
`product/cloud/crates/weft-cloudspec/tests/goldens.rs:10`). weft reads coverage only in
`Refused::of` (`product/cloud/crates/weft-bin/src/cloudspec_apply.rs:1334-1352`): the `object` of
entries with status `refused` (`:1347`). A `not_expressed` entry is not in that set, so its object
would be applied as if mapped, and the apply's answer (`:454-469`) names none. The architecture
digests of the two regenerated goldens are pinned in
`product/cloud/crates/weft-cloudspec/tests/accept.rs:54` and `:344`, their source digests in
`accept.rs:112`, `:376`, `product/cloud/crates/weft-cloudspec/tests/goldens.rs:121`, `:124` and
`product/cloud/crates/weft-testkit/tests/cloudspec_goldens.rs:611`, `:656`. `OpenScope` stores no
tolerations (`product/cloud/crates/weft-impl/src/behaviours/open_scope.rs:55-60`). weft runs no
`cloudspec check`: no gate step calls the cloudspec CLI; only `tools/local-weft.sh:1178-1179` runs
`cloudspec generate weft`, outside the gate, on cloudspec's own architectures.

## Outcome

1. `task vendor-update REV=a8e1de69de99c7dec63e33895fe4a76204775903` has run; the vendor lock
   check passes; the two changed goldens are byte copies of cloudspec's, both locks and the
   pinned digests follow; the spec-diff acknowledgements are written for the new `after`.
2. The apply leaves out what a `not_expressed` entry names, as it does a refused one, and goes
   on: it is no refusal and no `422`. The `202` answer carries `not_expressed`, each such entry
   of every coverage step in order as `{step, object, reason, gap?}` (`[]` when none).
3. `OpenScope` stores its `tolerations` on the scope; `CreateFormation` stores
   `tiers_strict: None`. weft places nothing by scope tolerations, `node.apart` or tiers.
4. The docs page `website/docs/run/cloudspec-submission.md` names the pin `a8e1de6`, the status
   `not_expressed` and the answer's `not_expressed`.

weft runs no `cloudspec check`, so `agent_digest_missing` and the tier rules bind no weft file
(Found); the agent parts in weft's goldens come from cloudspec and carry both digests. This story
changes nothing there.

## Scope

`Taskfile.yml`, `ess/` (`cloud/cloud.lock` and three vendored blocks), `tests/fixtures/`,
`quality/spec-diff-acknowledgements.json`, `product/cloud/crates/weft-impl/src/behaviours/`
(`open_scope.rs`, `create_formation.rs`), `product/cloud/crates/weft-impl/src/transformations.rs`,
`product/cloud/crates/weft-bin/src/cloudspec_apply.rs`, `product/cloud/crates/weft-bin/tests/`,
`product/cloud/crates/weft-cloudspec/tests/`, `product/cloud/crates/weft-controllers/tests/`,
`product/cloud/crates/weft-testkit/tests/`, `website/docs/run/cloudspec-submission.md`.

## Acceptance

1. `tools/check-vendor-lock.sh` exits 0 and `grep -c a8e1de69de99c7dec63e33895fe4a76204775903
   Taskfile.yml ess/cloud/cloud.lock tests/fixtures/cloudspec/goldens.lock
   tests/fixtures/cloudspec-format/format.lock` prints 1 for each file (red at 07e6c5da: 0 each).
2. `cloudspec_not_expressed::a_not_expressed_entry_is_left_out_listed_in_the_answer_and_the_apply_goes_on`:
   a process part whose coverage marks `parts.daemon.environment.POOLD_GPU` `not_expressed`, with
   a translate step holding one more such entry, is applied `202` with the part `daemon`; the
   answer's `not_expressed` lists both entries with step, object and reason, and `gap` only on the
   entry that names one; the workload's environment is `POOLD_LOG` alone (red at 07e6c5da:
   `not_expressed` is null).
3. `cloudspec_not_expressed::an_apply_without_a_not_expressed_entry_lists_none`: an apply of a
   coverage with no such entry answers `not_expressed: []` (red at 07e6c5da: null).
4. `git grep -l -e 22e99e8f -e 15cf937b -e f93c1d84 -e 3861ac6e -- product/cloud/crates` lists
   the weft-cloudspec and weft-testkit golden tests (red at 07e6c5da: no file); those tests pass
   in the gate of item 8.
5. The `after` of `quality/spec-diff-acknowledgements.json` is
   `76710a2a0b519b62cf3676472c7912d025085e6b8d1295e26517d66de7bced2d` (red at 07e6c5da:
   `f3ff57a0…`), and `tools/check-spec-diff.sh` exits 0.
6. `grep -c -E 'not_expressed|a8e1de6' website/docs/run/cloudspec-submission.md` prints at least 3
   (red at 07e6c5da: 0).
7. `grep -c tolerations product/cloud/crates/weft-impl/src/behaviours/open_scope.rs` and
   `grep -c tiers_strict product/cloud/crates/weft-impl/src/behaviours/create_formation.rs` print
   at least 1 each (red at 07e6c5da: 0 each).
8. The gate exits 0 with items 2 to 4 in the run.

## Order

After story:cloudspec-pin-48a2311 (implemented). Gaps left for their own stories: scope
tolerations and `node.apart` are stored, not placed by; `tiers_strict` and `reaches` are set by no
weft command; `managed.submission.json` and `every.yaml` are not copied.
