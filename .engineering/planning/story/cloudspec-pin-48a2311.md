---
format: aep.planning-md/3
id: story:cloudspec-pin-48a2311
kind: story
status: implemented
title: 'weft vendors cloudspec 48a2311: a submission grant names its key, two secret size refusals'
relations:
- decomposes: epic:container-runtime
- serves: vision:weft
- depends_on: story:container-secret-keys-spec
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
  path: product/cloud/crates/weft-impl/src/behaviours/
- confidence: cited
  path: product/cloud/crates/weft-testkit/tests/
- confidence: cited
  path: quality/spec-diff-acknowledgements.json
- confidence: cited
  path: tests/fixtures/
- confidence: cited
  path: website/docs/run/cloudspec-submission.md
revision: 6
transitions:
- {from: "draft", to: "proposed", at: "2026-11-30T10:12:28Z", actor: "human:operator", revision: 3}
- {from: "proposed", to: "active", at: "2026-11-30T10:12:28Z", actor: "human:operator", revision: 4, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-30T11:51:29Z", actor: "human:operator", revision: 6, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Found

cloudspec main 48a23113e00c109473f4fef97bd6482abf96da48 (PR #81), 2026-11-30:
1. `generate weft` submission grants are `{secret, key, mode, target, pin}`; the schema id stays
   `cloudspec-weft-submission/1` (a field added). The key is the one the variable names, else the
   variable's name (cloudspec `generate/weft.rs` `with_grants`).
2. `cloud.secrets.SecretGranted` carries `key` (Optional).
3. `AddSecretVersion` refuses `too-many-keys` (over 64 keys) and `values-too-large` (the values
   over 983040 bytes together). The second is `external` with `before_row: true`: the runtime
   computes the sum.
4. Translate coverage lists each source object once; a rename is the `renamed` field of its entry
   (cloudspec docs/layers/layout.md). Of the goldens only `model-gateway-host-secrets` changed.

weft pins af65fd2 (weft#85, 6107185). Its cloudspec apply step grants every secret with key
`value` (`cloudspec_apply.rs`); the apply route's grant entry is `{part, secret, target,
grant_id}` (`cloudspec_apply.rs:681`). GrantSecret refuses a key the secret's latest version lacks
with `KeyNotInVersion` (`grant_secret.rs:178`, `:184`). weft reads coverage only in
`Refused::of` (`cloudspec_apply.rs:1285-1297`): the `object` of entries with status `refused`; it
reads no `renamed`.

## Outcome

1. `task vendor-update REV=48a23113e00c109473f4fef97bd6482abf96da48` has run; the lock check
   passes; generated code, goldens and acknowledgements follow.
2. The cloudspec apply step grants the key the submission's grant names; a grant with no `key`
   (a submission of an older pin) is granted key `value`. A grant whose secret lacks the named key
   is refused by the apply with `KeyNotInVersion`, naming the part and the secret, and is never
   skipped silently.
3. AddSecretVersion refuses `too-many-keys` and `values-too-large`; weft computes the sum of the
   value sizes for the second.
4. weft reads no rename of translate coverage; nothing changes there.
5. The stored `SecretGrant` row and the `SecretGranted` event carry the key.

## Scope

`ess/`, `tests/fixtures/`, `quality/spec-diff-acknowledgements.json`, `Taskfile.yml`,
`product/cloud/crates/weft-impl/src/behaviours/`, `product/cloud/crates/weft-bin/src/cloudspec_apply.rs`,
`product/cloud/crates/weft-bin/tests/`, `product/cloud/crates/weft-testkit/tests/`,
`website/docs/run/cloudspec-submission.md`.

## Acceptance

1. `tools/check-vendor-lock.sh` exits 0 and `grep -c 48a23113e00c109473f4fef97bd6482abf96da48
   Taskfile.yml ess/cloud/cloud.lock` prints 1 for each file (red at af65fd2: 0 for each).
2. A test applies a submission whose grant names key `api_key` and reads `api_key` from the
   stored `SecretGrant` row and from the `SecretGranted` event (red at af65fd2: both read
   `value`).
3. A test applies a submission whose grants carry no `key`; the grants are created with key
   `value`.
4. A test applies `model-gateway-host-secrets` with each secret holding the key its grant names,
   and every grant is created; with one secret lacking its named key, the apply answers
   `KeyNotInVersion` naming that part and secret.
5. Tests in `weft-bin/tests/secret_keys.rs`: a version of 65 keys answers `TooManyKeys`; a version
   whose values sum over 983040 bytes, each under the single-value limit, answers
   `ValuesTooLarge` (red at af65fd2).
6. `cargo nextest run --workspace -E 'test(cloudspec_goldens)'` exits 0 against the goldens of the
   new pin (byte copies of cloudspec's).
7. `git grep -n renamed -- product/cloud/crates/weft-cloudspec product/cloud/crates/weft-bin`
   prints nothing.
8. The gate exits 0 with items 2 to 6 in the run.

## Order

After weft#85 (merged). Beside story:ports-node-images-local: the scopes do not overlap.
