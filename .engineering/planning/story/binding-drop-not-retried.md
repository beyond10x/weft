---
format: aep.planning-md/3
id: story:binding-drop-not-retried
kind: story
status: draft
title: A binding refusal declared under drop is dropped, not held and retried at every pump
relations:
- serves: vision:weft
revision: 1
---
## Found

While building `story:release-assignment-closes-sessions`: the generated delivery of a binding turns
a declared `drop:` refusal (for example `none-open`) into retry. The control host keeps one System
for its whole life, so every such refusal is held in memory and retried at every pump. Bindings
known to reach it: `node-stop-processes-on-end`, `node-close-endpoint-on-end`; the
`telemetry-*-on-failure` pair also still answers unmet for an instance with no stream or series.
The stories so far worked around it by delivering such bindings by hand.

## Outcome

1. The generated binding delivery drops a refusal the binding declares under `drop:` (one log line
   with `result: dropped`), and retries only the others.
2. The hand delivery added only for this reason is removed where the generated delivery now serves
   the binding.
3. `telemetry-close-log-streams-on-failure` and `telemetry-retire-series-on-failure` invoke nothing
   for an instance with no stream or series.

## Scope

The binding runner in `product/cloud/crates/weft-impl/src/bindings/mod.rs` (or the generator input
it reads), `tools/test-generated.sh`, `tools/synth-input.sh`, the hand-delivered binding files that
become unnecessary, and tests in `product/cloud/crates/weft-testkit/tests/`.

## Acceptance

1. A test ends an assignment with no endpoint session and no process and reads one `dropped` line
   per binding and no held attempt after three pumps.
2. An instance with no stream fails, and the failure answers 2xx with no unmet obligation.
3. `slot --timeout 30m sh -c 'tools/test-setup.d/10-generated.sh && task check'` exits 0.
