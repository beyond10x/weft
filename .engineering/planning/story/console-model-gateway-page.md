---
format: aep.planning-md/3
id: story:console-model-gateway-page
kind: story
status: implemented
title: The console shows how to use the model gateway, its pool members, sessions, capacity and providers
relations:
- decomposes: epic:model-gateway
- serves: vision:weft
- decomposes: epic:consoles
scope:
- confidence: cited
  path: product/console/
- confidence: cited
  path: tools/local-weft.sh
- confidence: cited
  path: website/docs/run/consoles.md
revision: 7
transitions:
- {from: "draft", to: "proposed", at: "2026-11-29T09:37:07Z", actor: "human:operator", revision: 5}
- {from: "proposed", to: "active", at: "2026-11-29T09:37:08Z", actor: "human:operator", revision: 6, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-29T10:26:44Z", actor: "human:operator", revision: 7, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
## Found

The owner asked (relayed by cloudspec, 2026-11-29) to see in weft how to use the model gateway with
its credential pool, which tokens expired, and the current capacity. The console on the local weft
reads the control host only. The running formation model-gateway-host has the gateway
(`GET /models`, `POST /invoke`) and the credential pool (`GET /views/<View>`: Members, Sessions),
started by weft as host processes. The provider registry answers `GET /weft/providers` to the
ClusterOperator.

## Outcome

1. A console page for the model gateway formation shows:
   - the gateway's address and one copy-paste curl request each for a local and a remote model;
   - the models it serves from `GET /models`, and per model whether it goes to the local runtime
     or to the remote provider through the pool;
   - capacity per model: free = cap - live, remaining tokens, next reset, computed from Members
     (to be replaced by the view `cloud.credentials.Capacity` when cloudspec adds it);
   - pool members from Members: member_id, the secret's name (never a value), model, live/cap,
     remaining, resets_at; a member with remaining 0 is marked "exhausted until <resets_at>";
   - sessions from Sessions: state, member, held_until, used_at, tokens_spent; ended and expired
     sessions are listed;
   - the providers of `GET /weft/providers` with state, reason and what each contributes.
2. The console reaches the gateway and the pool through its own server, at addresses given by
   configuration; no address is hard-coded in the page.
3. A part that does not answer shows as unreachable with its address; the page still renders.

## Scope

`product/console/`, `tools/local-weft.sh`, `website/docs/run/consoles.md`.

## Acceptance

1. Playwright against recorded answers of the gateway, the pool and the control host: the page
   shows both curl requests, two models with their route, one exhausted member with its reset
   time, an expired session, a provider with `secret-missing`, and no value of a secret.
2. With the pool unreachable, the page shows the pool's address as unreachable and the rest.
3. `slot --timeout 30m sh -c 'tools/test-setup.d/10-generated.sh && task check'` exits 0, the
   console ratchet with 0 violations.
