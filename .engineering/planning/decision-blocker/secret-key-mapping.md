---
format: aep.planning-md/3
id: decision-blocker:secret-key-mapping
kind: decision-blocker
status: cleared
title: 'Nobody has decided how a secret''s keys map onto the secrets block (A: a secret per key; B: a version holds a map)'
relations:
- blocks: story:container-secret-keys-spec
revision: 3
transitions:
- {from: "open", to: "cleared", at: "2026-11-30T07:07:01Z", actor: "human:operator", revision: 3, decided_on: {"recorded":{"approval":1}}}
---
# Nobody has decided how a secret's keys map onto the secrets block

## The relation

`weft.secrets.Secret` -> its keys (`weft.secrets.SecretKey`). An architecture names a secret with
keys: an entry of `secrets` delivers every key of the secret; `environment` and `secret_files`
name one key (`weft.workloads.EnvironmentValue.key`, `weft.workloads.SecretFile.key`,
`ess/cloud/5-workloads/workloads.yaml:474-497`). The secrets block holds one value per version
(`weft.secrets.SecretVersion`, `ess/cloud/6-platform/secrets.yaml:266`), and its grant delivers
one value to one variable or one file (`weft.secrets.SecretGrant`, `:319`).
`weft.secrets.SecretKey` is declared (`:54`) and no entity, command or view uses it.

The block leaves this open, at weft's pin 8d47f02 and at cloudspec 27da731 alike
(`ess/cloud/6-platform/secrets.yaml:45-53`):

> OPEN (owner): a secret of an architecture has keys, a secret of this block holds one value per
> version; how a key maps onto this block is not declared. A: a key names its own secret of this
> block, `<secret>-<key>`; B: a version's value is a map from key to text and a grant names one
> key. Recommended B: one rotation changes the keys that belong together (a certificate and its
> private key) at once.

No ess/1 document and no code of weft settles it: the cardinality (one secret with many keys
under B, one secret per key under A) and the ownership (the version owns its keys under B) differ
by the answer.

## Put to the operator

cloudspec put the question to the operator as D-sec1, default B.

## Options

- **B (default, the recommendation of the block)**: a version's value is a map from key to
  text; a grant names one key or every key.
- **A**: each key is its own secret of the block, named `<secret>-<key>`.

## What it stops

`story:container-secret-keys-spec`, and through it `story:container-secret-keys-delivery`
(epic `container-runtime`, outcome item 4: gateway.secrets[0-2], `weft_secret_keys_unsupported`).

## Cleared when

cloudspec's secrets block declares the mapping at a commit weft can pin: the `OPEN (owner)`
above replaced by the rule taken.
