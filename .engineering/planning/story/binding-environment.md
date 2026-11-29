---
format: aep.planning-md/3
id: story:binding-environment
kind: story
status: implemented
title: 'cloudspec pin 0b54f0c: a binding gives a program its environment; the env file template goes'
relations:
- decomposes: epic:model-gateway
- serves: vision:weft
scope:
- confidence: cited
  path: Taskfile.yml
- confidence: cited
  path: deploy/local/
- confidence: cited
  path: ess/
- confidence: cited
  path: product/cloud/crates/
- confidence: cited
  path: quality/spec-diff-acknowledgements.json
- confidence: cited
  path: tests/fixtures/cloudspec/
- confidence: cited
  path: tools/check.d/47-local-weft-selftest.sh
- confidence: cited
  path: tools/local-weft.sh
- confidence: cited
  path: website/docs/run/
revision: 13
transitions:
- {from: "draft", to: "proposed", at: "2026-11-29T05:49:14Z", actor: "human:operator", revision: 11}
- {from: "proposed", to: "active", at: "2026-11-29T05:49:14Z", actor: "human:operator", revision: 12, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-29T06:39:58Z", actor: "human:operator", revision: 13, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Found

cloudspec main 0b54f0c (cloudspec#50) lets a binding give a program an environment:
`programs.<part>.environment: {NAME: string}`. `generate weft --binding` maps it into the process
environment after the part's own, with source: binding. The golden host variant has 25 mapped and
0 refused. weft's binding for model-gateway-host gives Ollama its OLLAMA_HOST, OLLAMA_MODELS and HOME
through a separate env file template (`deploy/local/model-gateway-host.local-models.env`), because
the binding had no environment map. weft vendors cloudspec at 25a0a68.

## Outcome

1. weft vendors cloudspec at 0b54f0c, and the goldens follow it.
2. weft's binding gives local-models its environment through the map, and the env file template
   is gone. `apply` fills the placeholders in the map.
3. weft's apply passes a process part's environment to the host process. A test shows a variable
   from the binding in the started process's environment.
4. The run on the host still starts the three parts, and the local model answers.

## Scope

`ess/`, `Taskfile.yml`, `tests/fixtures/cloudspec/`, `quality/spec-diff-acknowledgements.json`,
`deploy/local/`, `tools/local-weft.sh`, `tools/check.d/47-local-weft-selftest.sh`,
`product/cloud/crates/`, `website/docs/run/`.

## Acceptance

1. `tools/check-vendor-lock.sh` and the gate exit 0. goldens.lock names 0b54f0c.
2. A test applies a submission whose process part has an environment variable from the binding, and
   reads it in the instance's environment.
3. The run on the host is recorded: three parts started, and one local answer.
