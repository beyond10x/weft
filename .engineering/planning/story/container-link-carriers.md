---
format: aep.planning-md/3
id: story:container-link-carriers
kind: story
status: draft
title: The apply route carries each link on a served contract port of its target
relations:
- decomposes: epic:container-runtime
- serves: vision:weft
- depends_on: story:container-network-spec
- depends_on: story:cloudspec-service-parts
- depends_on: story:ess-system-runtime
scope:
- confidence: cited
  path: product/cloud/crates/weft-bin/src/cloudspec_apply.rs
- confidence: inferred
  path: product/cloud/crates/weft-testkit/tests/cloudspec_apply.rs
revision: 4
---
## Epic

Decomposes `epic:container-runtime`, outcome item 5: links[0-3] of the target model-gateway
(`weft_link_port_not_served`); each link is carried by a served contract port.

Waits on cloudspec through `story:container-network-spec`. Holds whatever runtime is chosen: it
is the apply route only.

## Found

- The apply route finds the carrier of each link among the served ports of its target: by
  `to_port` among the named ports, else the one TCP port of its protocol; the first link no served
  port carries is a `422` `LinkPortNotServed`
  (`product/cloud/crates/weft-bin/src/cloudspec_apply.rs:734-770`). A contract port is no served
  port there, so every link of the target variant is refused.
- The links of the target variant (cloudspec 27da731, `architectures/model-gateway.yaml`):
  `client -> llm` (`model_endpoint/1`, to the group, provided `via: gateway.models`),
  `gateway -> pool` (`from_port: pool`, `to_port: sessions`), `gateway -> provider` (an external
  part, `from_port: hosted`), `gateway -> local-models` (`from_port: local`, `to_port: models`).
- The applied links are recorded on their carriers (`record_links`,
  `product/cloud/crates/weft-bin/src/cloudspec_apply.rs:880-955`).

## Outcome

1. `carriers` takes a contract port of the target as the carrier of a link whose `to_port` names
   it, with the address `story:container-network-spec` declares; a link to a group takes the port
   the group provides `via`.
2. A link to an external part (`gateway -> provider`) is recorded on the out port of its caller
   (`from_port`), in the form `story:container-network-spec` vendors for such a port. This story
   claims nothing of the reach: that is `story:container-contract-ports`, outcome 5.
3. A link whose `to_port` names no port of its target, or a contract port of another contract or
   major, is still `422` `LinkPortNotServed`, naming the link.

## Domain relations

- `weft.architecture.Link` -> the served port that carries it, many-to-one, references —
  inferable: `ess/cloud/9-composition/architecture.yaml`, entity `weft.architecture.Link`, field
  `to_port`.
- `weft.architecture.Link` -> `weft.architecture.Component` (caller and target), many-to-one,
  references — inferable: `ess/cloud/9-composition/architecture.yaml`, entity
  `weft.architecture.Link`, relations `caller` and `target`.

## Scope

- `product/cloud/crates/weft-bin/src/cloudspec_apply.rs` (cited)
- `product/cloud/crates/weft-testkit/tests/cloudspec_apply.rs` (inferred)

## Acceptance

1. A test applies a submission with the four links of the target variant and reads four links
   recorded, each on its carrier, and no `LinkPortNotServed`.
2. A test applies a link whose `to_port` names a contract port of another contract and reads
   `422` `LinkPortNotServed` naming that link.
3. A test applies a link whose `to_port` names no port of its target at all and reads `422`
   `LinkPortNotServed` naming the link and that `to_port`.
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
