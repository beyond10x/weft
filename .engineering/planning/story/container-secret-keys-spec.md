---
format: aep.planning-md/3
id: story:container-secret-keys-spec
kind: story
status: implemented
title: 'Spec, cloudspec first: the keys of a secret in the secrets block; weft pins it'
relations:
- decomposes: epic:container-runtime
- serves: vision:weft
scope:
- confidence: cited
  path: Taskfile.yml
- confidence: inferred
  path: ess/5-runtime/secrets.yaml
- confidence: cited
  path: ess/cloud
- confidence: inferred
  path: product/cloud/crates/weft-impl/src/behaviours
- confidence: cited
  path: quality/spec-diff-acknowledgements.json
revision: 9
transitions:
- {from: "draft", to: "proposed", at: "2026-11-30T08:32:06Z", actor: "human:operator", revision: 6}
- {from: "proposed", to: "active", at: "2026-11-30T08:32:06Z", actor: "human:operator", revision: 7, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-30T10:26:57Z", actor: "human:operator", revision: 9, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Epic

Decomposes `epic:container-runtime`, Order 1 (spec first) for outcome item 4: the noun "a secret's
keys" is declared before any delivery code. Its home is cloudspec's secrets block under
`ess/cloud/` (`AGENTS.md:228-240`, Vendored blocks), so it changes in cloudspec first and this
story ends with a weft pin bump. It does not edit `ess/cloud/`.

Waits on a decision of the operator: `decision-blocker:secret-key-mapping`. cloudspec put it to the
operator as D-sec1, default B (a version's value is a map from key to text; a grant names one
key). Waits on no runtime decision.

## Found

- `weft.secrets.SecretKey` is declared and unused (`ess/cloud/6-platform/secrets.yaml:45-57`),
  beside an `OPEN (owner)` on how a key maps onto the block.
- A version holds one value (`weft.secrets.SecretVersion`, `ess/cloud/6-platform/secrets.yaml:266`);
  a grant delivers it to one variable or one file (`weft.secrets.SecretGrant`, `:319-345`).
- An architecture names keys: `EnvironmentValue.key`, `SecretFile.key`
  (`ess/cloud/5-workloads/workloads.yaml:474-497`), and an entry of `secrets` means every key
  (cloudspec `docs/secrets.md:19` at 27da731).
- weft pins cloudspec at 8d47f02 (`Taskfile.yml:4`).

## Outcome

1. cloudspec declares the mapping the decision takes, with `SecretKey` used by the entity and the
   commands that hold and deliver a key, and the delivery of every key of a secret at a start.
2. `task vendor-update REV=<that commit>` moves `CLOUDSPEC_REV` and `ess/cloud/` there; weft's
   own secrets files (`ess/5-runtime/secrets.yaml`, `weft.secrets.SecretDelivery`) and the code
   that names a changed field follow.
3. Nothing of the delivery changes here: that is `story:container-secret-keys-delivery`.

## Domain relations

- A secret -> its keys: requires-stakeholder-input, `decision-blocker:secret-key-mapping`. This
  story writes the answer cloudspec takes and no other.
- `weft.secrets.SecretGrant` -> `weft.secrets.SecretVersion`, many-to-one, references —
  inferable: `ess/cloud/6-platform/secrets.yaml`, entity `weft.secrets.SecretGrant`, relation
  `pinned_version`.

## Scope

- `Taskfile.yml` (cited: `CLOUDSPEC_REV`)
- `ess/cloud/` (cited: only through `task vendor-update`)
- `ess/5-runtime/secrets.yaml` (inferred)
- `product/cloud/crates/weft-impl/src/behaviours/` (inferred: `deliver_secret.rs`,
  `add_secret_version.rs` if a field changes)

- `quality/spec-diff-acknowledgements.json` (cited: a pin bump acknowledges the diff of the
  vendored blocks, `tools/check.d/50-spec-diff`)

`story:container-network-spec` moves the same pin and rewrites the same acknowledgements: it
lands after this story (`depends_on`).

## Acceptance

1. `tools/check-vendor-lock.sh` exits 0 with `CLOUDSPEC_REV` at a cloudspec commit whose
   `ess/cloud/6-platform/secrets.yaml` has no `OPEN (owner)` on keys and names
   `weft.secrets.SecretKey` in an entity or a command.
2. `ess specify validate --path ess --strict-requires` exits 0.
3. The secret tests keep their names: the names `cargo nextest list -p weft-testkit -E
   'test(secret)'` prints before the bump are the same after it and all pass. A file under
   `product/cloud/crates/weft-testkit/tests/` changes only where the pin's new required fields
   (`SecretGrant.key`, `ServedPort.from`) or a golden's digest force it, and no test name changes.
   Amended at implementation: the first wording ("changes no file") cannot hold, since the pin
   adds required fields those tests build.
4. The gate: `slot --tokens 7 --timeout 30m sh -c 'export TEST_STEP_THREADS=6; tools/test-setup.d/10-generated.sh && task check'` exits 0.

## Rules for this work

- Builds and tests run through `slot`: `cargo` is shimmed; anything else that compiles or tests
  carries the `slot` prefix. A script that only measures, probes or waits runs without it.
- No test runs over 60 s (nextest kills it); the test step ends within 120 s. A test over 5 s is
  named with its time in the report.
- A pool job is killed after 10 minutes unless it names its time with `slot --timeout` (at most
  30m; `SLOT_TIMEOUT=30m cargo ...` for a shimmed call).
- No Python in anything committed: Rust or POSIX sh.
- The test step makes no request that leaves the host.
