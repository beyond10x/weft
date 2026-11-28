---
format: aep.planning-md/3
id: dependency-blocker:cloudruntime-scenarios-on-ess
kind: dependency-blocker
status: open
title: 'Two CloudRuntime scenarios wait on ess: a filed defect and a single-candidate search'
relations:
- blocks: story:cloud-blocks-cloudruntime-scenarios
revision: 1
---
Two of the three scenarios of `story:cloud-blocks-cloudruntime-scenarios` wait on ess:

- `ConfigureCloud/already-configured` fails on ess 0.99.2 and on 0.99.15: a defect ess has filed.
- `ConfigureAccess/configured` has no scenario (ESS-SYNTH-003): ess 0.99.2 tries one candidate
  CloudRuntime row and none lets `configured` answer. Whether 0.99.14 or later tries more is not
  known. A spec patch (`existing_instance: true` on the guard) made the access synthesis run past
  30 minutes on 0.99.2 and is not applied.

Cleared when an ess release weft requires synthesizes both as passing scenarios.
