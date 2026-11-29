---
format: aep.planning-md/3
id: architecture-decision-record:cloudspec-main-format
kind: architecture-decision-record
status: accepted
title: cloudspec stays weft's main deployment format; other sources translate to cloudspec first
relations:
- serves: vision:weft
revision: 2
transitions:
- {from: "proposed", to: "accepted", at: "2026-11-29T00:34:48Z", actor: "human:operator", revision: 2, decided_on: {"recorded":{"approval":1}}}
---
## Context

On 2026-11-29 the owner asked whether cloudspec should be only one of several deployment formats,
each with its own runtime behind one dispatch port, and whether operator and account should run as
separate services. Options put: A adopt all (cloudspec one runtime among several, weft's model apart
from cloudspec's files, operator and account deployed apart); B runtime dispatch only; C keep the
design.

## Decision

The owner, 2026-11-29, typed in the weft session: "the main format or the main runtime should
remain Claude spec. If we do want to run something like a Docker Compose, it would just be
translated to Claude spec before that." ("Claude spec" is cloudspec, spoken.)

- cloudspec stays weft's main deployment format, and weft stays its runtime.
- Another source (a Compose file, a Helm chart) is translated to cloudspec before weft sees it;
  weft has no translator of its own (README).
- weft's own API keeps taking a workload directly (DefineWorkload with a package kind).

## Not decided

- Whether operator and account are deployed as separate services (option A's third part).

## Consequences

The design stays as built: a cloudspec submission is the deploy input of the control host. Stories
that would make cloudspec one runtime among several are not filed.
