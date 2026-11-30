---
format: aep.planning-md/3
id: story:cloudspec-pin-48a2311
kind: story
status: draft
title: 'weft vendors cloudspec 48a2311: a submission grant names its key, two secret size refusals'
relations:
- decomposes: epic:container-runtime
- serves: vision:weft
- depends_on: story:container-secret-keys-spec
revision: 1
---
## Found

cloudspec main 48a23113e00c109473f4fef97bd6482abf96da48 (PR #81), 2026-11-30:
1. `generate weft` submission grants are `{secret, key, mode, target, pin}`; the schema id stays
   `cloudspec-weft-submission/1` (a field added). The key is the one the variable names, else the
   variable's name.
2. `cloud.secrets.SecretGranted` carries `key`.
3. `AddSecretVersion` refuses `too-many-keys` (over 64 keys) and `values-too-large` (the values
   over 960 KiB together). The second is an external outcome: the runtime computes the sum.
4. Translate coverage lists each source object once; a rename is the `renamed` field of its entry
   (cloudspec docs/layers/layout.md).

weft pins af65fd2 after weft#85. Its cloudspec apply step grants every secret with key `value`
(`cloudspec_apply.rs`, from story:container-secret-keys-spec).

## Outcome

1. `task vendor-update REV=48a23113e00c109473f4fef97bd6482abf96da48` has run; the lock check
   passes; generated code, goldens and acknowledgements follow.
2. The cloudspec apply step grants the key the submission's grant names, and `value` for a grant
   from a submission of an older pin that has no key.
3. AddSecretVersion refuses `too-many-keys` and `values-too-large`; weft computes the sum of the
   value sizes for the second.
4. weft-cloudspec reads translate coverage with one entry per source object and a `renamed`
   field, or the story records that weft reads no rename.
5. `SecretGranted` events carry the key.

## Scope

`ess/`, `tests/fixtures/`, `quality/spec-diff-acknowledgements.json`, `Taskfile.yml`,
`product/cloud/crates/weft-impl/src/behaviours/`, `product/cloud/crates/weft-bin/src/cloudspec_apply.rs`,
`product/cloud/crates/weft-cloudspec/`, `product/cloud/crates/weft-testkit/tests/`,
`website/docs/run/cloudspec-submission.md`.

## Acceptance

1. `tools/check-vendor-lock.sh` exits 0 with `CLOUDSPEC_REV` at 48a2311.
2. A test applies a submission whose grant names key `api_key` and reads the grant's key as
   `api_key` (red at af65fd2: the apply step sends `value`).
3. Tests: a version of 65 keys answers `TooManyKeys`; a version whose values sum over 960 KiB,
   each under the single-value limit, answers `ValuesTooLarge` (red before the change).
4. The goldens tests pass at the new pin, and no part that was applied before is refused after.
5. The gate exits 0 with items 2 and 3 in the run.

## Order

After weft#85 merges (it carries the pin af65fd2 and the apply step this story changes). Beside
story:ports-cloud-objects-local: the scopes do not overlap.
