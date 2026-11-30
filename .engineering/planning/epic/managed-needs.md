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
revision: 1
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

## Needed from cloudspec

Which contracts and blocks name managed services today, which `need` contracts a weft target
may meet with a managed service, and whether a binding can already name a provider for a need.
