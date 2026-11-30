---
format: aep.planning-md/3
id: epic:managed-needs
kind: epic
status: draft
title: 'weft resolves an architecture''s unmet needs to managed services: a plan first, applied after acceptance, cloud-account changes only with human approval'
relations:
- serves: vision:weft
- informed_by: story:contract-providers
- informed_by: story:deployments-admit
- informed_by: story:deployments-admit-serve
revision: 3
---
## Goal

From a cloudspec architecture, weft finds each `need` port whose contract no placed part serves
(a database, a secret store, `ess_runtime`), matches it to a managed-service provider it knows,
provisions it, and wires its address and secret grant into the needing part. An unmet need with
no provider is refused by name, never skipped.

Asked 2026-11-30 08:10 CET by the operator: "weft could also detect deployment dependencies
(managed services) and provision them automatically". A draft, spec first, not in the current
wave.

## Found

- weft's catalog publishes managed-service offerings by kind and category (`weft-impl`
  `behaviours/publish_offering.rs`; categories include `ai` and `development`, docs
  `website/docs/concepts/managed-services.md`), and engines are seeded per kind
  (`tools/local-weft.sh catalog`).
- Drafts that this epic builds on: story:contract-providers (engines name the contracts they
  fulfil, a runtime binding picks one), story:deployments-admit and story:deployments-admit-serve
  (a dry-run admit that answers a plan or every violation and missing port, writing nothing).
- The weft cloudspec reader already refuses a need on `package_registry` with no valid format
  (`NeedFormat`, weft-cloudspec); it does not resolve a need to a provider.

## Outcome

1. For a submission, weft lists every `need` port and, per need, the part that serves its
   contract, a managed-service provider of weft that fulfils it, or a refusal naming the need
   and its contract when neither exists. No need is skipped.
2. Provisioning is a plan first: the set of services to provision, their providers, the
   addresses and secret grants to wire, as a record that can be read, diffed against the last
   applied plan and accepted. Nothing is provisioned before the plan is accepted.
3. An accepted plan is applied: each service is provisioned by its provider, and its address
   and a secret grant reach the needing part (the same delivery as any other grant).
4. A provider that changes a cloud account (AWS and the like) is applied only with an explicit
   human approval of that plan, recorded with the plan's digest; without it the plan stays
   accepted and not applied.
5. Applying the same accepted plan twice changes nothing; a changed architecture gives a new plan
   whose diff names what is added, changed and removed.

## Order

1. Spec first: the plan, its entries and its approval as nouns; which of them are cloudspec's
   (contracts, needs) and which are weft's own (the plan, the provider match).
2. The detection (outcome 1) on the reader, before any provisioning.
3. The plan and its diff, then apply for a local provider, then the approval gate for a
   provider that changes a cloud account.

## From cloudspec

cloudspec answered 2026-11-30 (main 38ebb0a). Managed services are layer-1 contracts: core record_store, key_value_store, artifact_store, container_registry, package_registry, semantic_store, graph_store, queue, pubsub, stream, log_store, metric_store, trace_store, model_endpoint, cluster_api, sip_registrar, sip_outbound_proxy, ess_runtime; ci job_runner, compile_cache, artifact_cache, build_pool, mirror, source_repository, change_review. Layer 8 `cloud.services` holds the offerings (OfferingKind with category; `OfferingContract` names a contract only for container_registry and package_registry today). The design is cloudspec docs/layers/contracts.md, section Contract needs: a need names a contract, engines required or refused and a floor per guarantee; an offering names the contracts it fulfils with the guarantee values it meets; a runtime declares per contract what it can bind; a binding maps each need to one; admission refuses an unbound need, a refused engine and a guarantee below its floor, each by name.

Any contract may be met by a managed service; the architecture never says which. A contract a part of the same architecture `provides:` is met by that part; every other need is for the binding or the runtime. `ess_runtime` is met by a runtime image, not a managed service.

Mostly new on the cloudspec side: the binding has no generic `needs` field and admission has no code for those refusals. cloudspec files story binding-maps-contract-needs (binding `needs: {<part>.<port>: {offering|engine}}`, engine and floor checks, coverage) when this epic is ready to consume it.

## From cortex

cortex main, `topology/unprovided.yaml` (2026-11-30): four host needs of `b10x:cortex` with no
provider yet, each a `requires_capability` edge. Input for outcome 1 and for epic:hosted-cortex:
- `b10x:host/model-route`: a model call with no interactive sign-in (the gateway the instance spec
  names, or an unattended credential path).
- `b10x:host/postgres-store`: a PostgreSQL database, only for an instance whose store is
  `postgres`; cortex creates the tables, not the database.
- `b10x:host/home-volume`: a persistent volume for the instance home (checkpoints, registry, lock,
  runs, snapshots, log, metrics).
- `b10x:host/egress`: network to each source's Connectors providers, to the model or its gateway,
  and to PostgreSQL; nothing else.

`b10x:connectors/credential-custody` is provided by Connectors already. When weft names a
provider for one of the four, cortex moves that edge to its `topology/ecosystem.yaml` citing the
weft path, line and commit.
