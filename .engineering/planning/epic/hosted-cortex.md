---
format: aep.planning-md/3
id: epic:hosted-cortex
kind: epic
status: draft
title: 'cortex as a hosted managed service of weft: one service per instance, its needs provisioned, removal approved'
relations:
- serves: vision:weft
- depends_on: epic:managed-needs
- informed_by: story:managed-catalog-ai
revision: 1
---
## Goal

cortex becomes a hosted, managed service of weft, its first managed-service candidate: an
operator asks for a cortex instance from the catalog, and weft places it, provisions what it
needs, observes its health and removes it on request.

Ordered 2026-11-30 09:24 CET by the owner: "cortex shall become a hosted/managed service of
weft". File only, build nothing. cortex keeps its side in its own planning store
(`epic:weft-hosted-cortex`).

## Found

- weft's catalog already seeds the engine cortex 0.9.1 and the offering `knowledge` in category
  `ai` (story managed-catalog-ai; `tools/local-weft.sh catalog`).
- What cortex places today (from cortex, 2026-11-30):
  - a `cortex` binary, one tarball per release, for x86-64 Linux; each source runs from a systemd
    user timer today; a one-shot runner for an external scheduler and a container image are
    drafts on cortex's side;
  - per instance `$CORTEX_HOME/<instance>/` (checkpoints per source, registry, lock, runs, log)
    and one store (SQLite in the home, or PostgreSQL through its store provider);
  - optional long-running parts: an HTTP `ask` service and an MCP server per instance;
  - needs from the host: a pinned `ekr` binary, the `connectors` binary with its credential
    custody (no secret enters cortex), a model (CLI or a model gateway), egress to the
    connectors' providers and the model, a home volume, PostgreSQL when the instance spec names
    it;
  - health: per-source status, metrics and a hook call exist;
  - add an instance from an instance spec file; remove it by disabling its runs and deleting its
    home and store (a data deletion).

## Outcome

1. One weft service per cortex instance (one store per instance): placed from the catalog's
   `knowledge` offering with its instance spec, its home on a volume of its own.
2. Each source of an instance runs on weft's schedule instead of a systemd user timer.
3. The instance's needs are met through epic managed-needs: PostgreSQL when its spec names it,
   the connectors' credential custody, the model through the model gateway; an unmet need is
   refused by name.
4. weft shows each instance's per-source status and metrics from cortex's existing health
   surface.
5. Removing an instance deletes its home and store only after an explicit approval, as a data
   deletion.

## Order

Draft only; nothing is built. It depends on epic managed-needs for outcome 3, and on epic
container-runtime only if cortex ships as an image.
