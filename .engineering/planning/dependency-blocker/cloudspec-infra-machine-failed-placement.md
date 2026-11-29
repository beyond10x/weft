---
format: aep.planning-md/3
id: dependency-blocker:cloudspec-infra-machine-failed-placement
kind: dependency-blocker
status: cleared
title: cloudspec models a failed machine and an unserved placement in the infrastructure domain
relations:
- blocks: story:ports-spec-machine-failed
- blocks: story:ports-spec-placement
revision: 2
transitions:
- {from: "open", to: "cleared", at: "2026-11-29T03:49:27Z", actor: "human:operator", revision: 2}
---
## What is missing

The infrastructure domain weft vendors from cloudspec (`ess/cloud/2-infrastructure/infrastructure.yaml`,
pin 59129eb) has no command that records a machine the provider could not make, and no outcome of
`CreateCloud` for a placement the control host does not serve. Both moved with the domain to
cloudspec, so the spec changes these stories describe are cloudspec's to make.

## Who clears it

cloudspec took both on 2026-11-29 as one unit, story infra-machine-failed-placement:
`RecordNodeMachineFailed {node_id, reason}` (ControlPlane, Provisioning -> Gone, event
`NodeMachineFailed`, a binding to scheduling `RecordScaleRefused`), and a required control
component setting `placement` with the `CreateCloud` outcome `placement-not-served`
(`PlacementNotServed`). It ships after cloudspec#43 and its layer-check change.

## Clears when

cloudspec's main holds the unit and weft's vendored copy (`ess/cloud/cloud.lock`) moves to it.
weft then keeps only the wiring: the behaviour of the new command, the controller step that sends
it, and the control host's `--placement`.
