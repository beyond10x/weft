---
format: aep.planning-md/3
id: story:cloudspec-goldens-ports
kind: story
status: implemented
title: 'cloudspec goldens at 08fb5d0: runtime ports weft does not serve are named'
relations:
- serves: vision:weft
scope:
- confidence: cited
  path: product/cloud/crates/weft-bin/src/cloudspec_apply.rs
- confidence: cited
  path: product/cloud/crates/weft-cloudspec/
- confidence: cited
  path: product/cloud/crates/weft-testkit/tests/
- confidence: cited
  path: tests/fixtures/cloudspec/
revision: 5
transitions:
- {from: "draft", to: "proposed", at: "2026-11-29T00:07:40Z", actor: "human:operator", revision: 3}
- {from: "proposed", to: "active", at: "2026-11-29T00:07:40Z", actor: "human:operator", revision: 4, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-29T00:56:43Z", actor: "human:operator", revision: 5, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Found

cloudspec main 08fb5d0 (cloudspec#42) derives the runtime ports a part needs from its format table.
Two goldens gain coverage entries `port_not_served` (a needed runtime port weft's target does not
serve, naming port, part and field); no submission field changes:

- workload-config.submission.json: sha256 166de30372cab6a03d5518afeb02bbf0e27f90c31a8af5c7dd85da2808c0d25c
- workstation.submission.json: sha256 60a58913c9d606ccb3d5be6b12ce40558c6831c3fd5f22eece6f2a34055284bf
- host-daemon, process and snippet unchanged from 5aa070f.

cloudspec declares weft's target to serve: exec, node-facts, workloads, endpoints, machines, edge,
network (cloudspec `crates/cloudspec/format/ports.yaml`).

## Outcome

1. `tests/fixtures/cloudspec/goldens.lock` names cloudspec 08fb5d0 and the two new digests; the two
   goldens are the files of that commit.
2. weft reads a `port_not_served` coverage entry: nothing it names reaches a workload, and the
   golden tests assert the entries of both goldens.
3. The list of ports cloudspec declares weft to serve is compared with what weft serves; any port
   weft serves that the list lacks, or lists that weft does not serve, is reported to cloudspec.

## Scope

`tests/fixtures/cloudspec/`, `product/cloud/crates/weft-testkit/tests/`,
`product/cloud/crates/weft-cloudspec/`, `product/cloud/crates/weft-bin/src/cloudspec_apply.rs`.

## Acceptance

1. The golden tests fail with the new lock and the 5aa070f files, and pass with the 08fb5d0 files.
2. `slot --timeout 30m sh -c 'tools/test-setup.d/10-generated.sh && task check'` exits 0;
   `tools/slow.d/30-cloudspec-goldens.sh` exits 0 against 08fb5d0.
