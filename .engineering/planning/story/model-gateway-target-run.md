---
format: aep.planning-md/3
id: story:model-gateway-target-run
kind: story
status: draft
title: The target model-gateway variant generates for weft with no refusal and runs on one host
relations:
- decomposes: epic:container-runtime
- serves: vision:weft
- depends_on: story:cloudspec-service-parts
- depends_on: story:ess-system-runtime
- depends_on: story:node-image-records
- depends_on: story:container-runtime-adapter
- depends_on: story:container-contract-ports
- depends_on: story:container-link-carriers
- depends_on: story:container-secret-keys-delivery
- depends_on: story:ports-node-endpoints-local
scope:
- confidence: inferred
  path: deploy/local
- confidence: inferred
  path: product/cloud/crates/weft-testkit/tests
- confidence: cited
  path: tests/fixtures/cloudspec
- confidence: inferred
  path: tools/local-weft.sh
- confidence: inferred
  path: tools/slow.d
revision: 4
---
## Epic

Decomposes `epic:container-runtime`, outcome item 6, and so epic `model-gateway`, outcome 2: with
a binding, `cloudspec generate weft` on the target variant exits 0 with no refusal, and the target
variant runs on one host: the gateway reaches its provider through the pool.

Waits on cloudspec twice: a binding for the target variant (an image by digest for `gateway` and
`local-models`, the runtime of the pool's `ess_runtime` need), and the rows of
`generate weft` that refuse today turned to runs once weft serves them. Holds whatever runtime is
chosen; its slow check runs on the adapter of `story:container-runtime-adapter`.

## Found

- `cloudspec generate weft --from architectures/model-gateway.yaml` (cloudspec 27da731) refuses 17
  entries (epic Outcome): rows `weft_service_unsupported`, `weft_network_unsupported`,
  `weft_link_port_not_served`, `weft_secret_keys_unsupported` and `weft_ess_system_unsupported`
  (`crates/cloudspec/src/generate/weft/runs.rs:132-135`, `:150-157`, `:166-169`, `:182-185`,
  `:416-419`).
- weft locks cloudspec's goldens at 8d47f02, with the host variant and no target variant
  (`tests/fixtures/cloudspec/goldens.lock:1-8`).
- The host variant runs today with its programs as host processes and a provider stub on loopback
  (`product/cloud/crates/weft-testkit/tests/model_gateway_host.rs:1-15`).

## Outcome

1. `tests/fixtures/cloudspec/goldens.lock` moves to a cloudspec commit with the target variant's
   submission (`model-gateway.submission.json`) generated with no refusal.
2. The submission applies on the local placement: `gateway` and `local-models` as `Image`
   workloads under `Container`, `pool` through its ESS runtime, the four links on their carriers,
   the gateway's three secrets granted, `llm` on the border.
3. On one host, a request of the stub client to the border reaches the gateway, which binds a pool
   member and forwards to the provider stub with that member's credential; `local-chat` reaches
   `local-models`.

## Domain relations

- None of its own: it uses the relations its dependencies declare.

## Scope

- `tests/fixtures/cloudspec/` (cited: `goldens.lock`, the new submission)
- `product/cloud/crates/weft-testkit/tests/` (inferred: `cloudspec_goldens.rs`, a target-variant
  test beside `model_gateway_host.rs`)
- `tools/slow.d/` (inferred: the run on one host)
- `deploy/local/` and `tools/local-weft.sh` (inferred: the binding and the apply on the local weft)

## Tests stay fast

The test step applies the golden on the stub runtime and checks the records. The run with real
containers is one hook of the `slow` lane: the images of the gateway and the local model stub are
built once per run from the test kit's programs and cached under `target/` by digest; the
provider stays a stub on loopback; no request leaves the host.

## Acceptance

1. `tools/slow.d/30-cloudspec-goldens.sh` and the goldens test of the test step pass with
   `model-gateway.submission.json` in `goldens.lock`, and the submission lists no refusal.
2. A test applies that submission on the stub runtime and reads every workload of the target
   variant `Running`, four links recorded, and three `Active` `weft.secrets.SecretGrant` rows, one
   for each of `provider-key-a`, `provider-key-b` and `provider-key-c`, to the gateway's workload
   identity.
3. The `slow` hook of the run: a request through the border for model `chat` reaches the provider
   stub with a pool member's marker credential, and one for `local-chat` reaches the local model
   stub; the hook prints `model-gateway-target: ok`.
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
