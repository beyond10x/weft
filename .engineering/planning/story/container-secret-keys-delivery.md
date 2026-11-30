---
format: aep.planning-md/3
id: story:container-secret-keys-delivery
kind: story
status: draft
title: A secret named in a container part's secrets reaches the instance at start with every key
relations:
- decomposes: epic:container-runtime
- serves: vision:weft
- depends_on: story:container-secret-keys-spec
- depends_on: story:container-runtime-adapter
- depends_on: story:cloudspec-service-parts
scope:
- confidence: cited
  path: product/cloud/crates/weft-bin/src/cloudspec_apply.rs
- confidence: cited
  path: product/cloud/crates/weft-bin/src/secrets.rs
- confidence: cited
  path: product/cloud/crates/weft-impl/src/behaviours/deliver_secret.rs
- confidence: inferred
  path: product/cloud/crates/weft-platform/src/local
- confidence: inferred
  path: product/cloud/crates/weft-testkit/tests/secret_store.rs
revision: 4
---
## Epic

Decomposes `epic:container-runtime`, outcome item 4: gateway.secrets[0-2] of the target
model-gateway (`weft_secret_keys_unsupported`); a secret named in `secrets` reaches the instance at
start with every key.

Waits on the decision of `decision-blocker:secret-key-mapping` and on cloudspec, both through
`story:container-secret-keys-spec`. Its content holds whatever runtime is chosen: the delivery
lands in the container through the adapter of `story:container-runtime-adapter`.

## Found

- weft delivers a granted secret to a host process as `NAME=value` lines in the instance's first
  environment file, mode 0600, at `Starting`
  (`product/cloud/crates/weft-bin/src/secrets.rs:1-20`, `:160-210`); one grant, one value, one
  variable (`weft.secrets.SecretGrant`, `ess/cloud/6-platform/secrets.yaml:319-345`).
- The apply route makes grants for process parts only
  (`product/cloud/crates/weft-bin/src/cloudspec_apply.rs:540-605`, `host_process` profiles).
- cloudspec refuses an entry of `secrets` for weft as `weft_secret_keys_unsupported`, and a
  variable from a secret of a container workload as `weft_secret_variable_unsupported` (cloudspec
  27da731, `crates/cloudspec/src/generate/weft/runs.rs:182-185`, `docs/secrets.md:45`).
- `DeliverSecret` decides each delivery and records `weft.secrets.SecretDelivery`
  (`product/cloud/crates/weft-impl/src/behaviours/deliver_secret.rs:1-20`).

## Outcome

1. The apply route grants each secret of a container part's `secrets` to the part's workload
   identity, with every key, in the form `story:container-secret-keys-spec` vendors.
2. At the start of an instance, every key of each granted secret is delivered into the container,
   in the target form cloudspec declares for weft, and one `SecretDelivery` per secret is
   recorded. No value lands in a file outside the instance's own root, and none is in the
   instance's spec, its record or a log.
3. A secret the scope does not hold is the route's `422` `GrantSecretMissing` before anything
   runs, as for process parts today (`cloudspec_apply.rs:540-545`).

## Domain relations

- `weft.secrets.SecretGrant` -> `weft.secrets.SecretVersion`, many-to-one, references —
  inferable: `ess/cloud/6-platform/secrets.yaml`, entity `weft.secrets.SecretGrant`, relation
  `pinned_version`.
- A secret -> its keys: as `story:container-secret-keys-spec` vendors it (requires the answer of
  `decision-blocker:secret-key-mapping`).

## Scope

- `product/cloud/crates/weft-bin/src/cloudspec_apply.rs` (cited: `grants`)
- `product/cloud/crates/weft-bin/src/secrets.rs` (cited)
- `product/cloud/crates/weft-impl/src/behaviours/deliver_secret.rs` (cited)
- `product/cloud/crates/weft-platform/src/local/` (inferred: the delivery into the container)
- `product/cloud/crates/weft-testkit/tests/secret_store.rs` (inferred)

## Acceptance

1. A test applies a container part with `secrets: [s]`, `s` holding two keys with marker values,
   starts its instance on the stub runtime of `story:container-runtime-adapter`, and reads both
   keys in the form the spec declares inside the instance's root, and one `SecretDelivery`.
2. The same test reads neither marker value in the instance's record, the stub's calls or the
   agent's report file, and a search of every file under the test's directory (the node's state,
   the environment files, the logs) finds each marker only below the instance's own root.
3. A test applies a part naming a secret the scope does not hold and reads `422`
   `GrantSecretMissing` naming the part and the secret.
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
