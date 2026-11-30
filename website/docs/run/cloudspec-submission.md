---
title: Submit a cloudspec architecture
sidebar_label: Submit a cloudspec architecture
description: How a cloudspec architecture reaches weft as one submission file, what weft checks offline and refuses by name, and the routes that plan and apply it, running its snippet parts as Jobs and its process parts as host processes.
---

A cloudspec architecture reaches weft as one file, a **submission**. weft reads it as it is and
translates nothing.

Runs today, in the control host's test build: weft checks the file offline, records it as a
deployment source and plans it for an environment. The apply defines one Job workload per
`snippet` part and one supervised `Daemon` workload per `process` part. A node agent runs the Job
to `Succeeded`. It runs a process part as a host process when it was started with
`--host-processes` ([control host and node](control-host-and-node.md)). The test
[`cloudspec_snippet.rs`](https://github.com/beyond10x/weft/blob/main/product/cloud/crates/weft-testkit/tests/cloudspec_snippet.rs)
runs the snippet path end to end.

## Write the submission

cloudspec writes the file:

```console
cloudspec generate weft --from <bundle|architecture> [--binding <file>] --out submission.json
```

`--from` takes a `cloudspec-architecture/2` document or a bundle that cloudspec translates first.
In that format each part names what it is by its `kind` alone and writes no `block`.
The format is specified in cloudspec's
[`docs/layers/translation.md` § 11, Weft submission](https://github.com/beyond10x/cloudspec/blob/a8e1de69de99c7dec63e33895fe4a76204775903/docs/layers/translation.md#11-weft-submission),
at the commit of the goldens below.

The file is one JSON object, format `cloudspec-weft-submission/1`, with exactly five members:

| Member | Holds |
|---|---|
| `format` | `cloudspec-weft-submission/1` |
| `architecture` | the `cloudspec-architecture/2` document, as JSON |
| `binding` | the binding document as JSON (`--binding`), or `null` |
| `coverage` | the `cloudspec-coverage/1` report: one step per translation, the last one `generate weft` |
| `digests` | `{architecture, binding}`: the digest of each of those two members |

A digest is `sha256:<hex>` of the member's **canonical JSON**: object keys sorted by their UTF-8
bytes, no white space, strings and numbers as `serde_json` writes them. A `null` binding has a
digest too, the digest of `null`. The file is named by a third digest, `sha256:<hex>` of its
bytes: the source digest.

## What weft checks offline

The reader is the crate
[`weft-cloudspec`](https://github.com/beyond10x/weft/blob/main/product/cloud/crates/weft-cloudspec/src/lib.rs).
It reads the bytes of the file, opens no network connection, starts no process and needs no
cloudspec binary. It runs these checks in this order and answers the first refusal:

1. the shape: JSON, an object, the five members and no other, `digests` with two strings;
2. the format;
3. the architecture digest, then the binding digest;
4. when there is a binding: the architecture it names, then its roles;
5. the format of each need on a contract that lists formats, today `package_registry`: a
   `needs` entry or a port of kind `need` names one of `go_module`, `maven`, `npm`, `helm` and
   `crate`. cloudspec's check refuses the same need (rule `need_format`), and `cloudspec
   generate weft` writes no file for an architecture that breaks it.

The reader does not judge the coverage. A file whose coverage refuses objects is accepted. The
apply route skips the parts it refuses ([how a submission runs](#how-a-submission-runs)).

From cloudspec `a8e1de6` a coverage entry can also have the status `not_expressed`, with a
`reason` and, when one is known, a `gap`: the source holds the object and cloudspec does not
express it yet. It is not a refusal. The apply leaves the object out, applies the rest, and lists
the entry in its answer under `not_expressed`.

## What weft refuses

Each refusal is a variant of `enum Refusal`. The submission route answers it as `422`
with the body `{"refusal": "<name>"}` and writes nothing.

| Refusal | The file |
|---|---|
| `NotASubmission` | is not JSON, not an object with exactly the five members, or its `digests` is not an object with a string `architecture` and a string `binding` |
| `UnknownFormat` | has a `format` other than `cloudspec-weft-submission/1`, another version included |
| `DigestMismatch` | declares a digest in `digests` that differs from the digest of the member's canonical JSON |
| `BindingForOtherArchitecture` | has a binding whose `architecture` is not the architecture's `architecture` |
| `BindingRoleNamesNoPart` | has a binding with a key of `roles` that no part names as `package.runtime.role` |
| `NeedFormat` | has a need on `package_registry` that names no `format`, or one the contract does not list |

## What weft runs

weft tells a part by its `kind`. A workload part has the kind `service`, `process`, `agent`,
`frontend`, `snippet` or `ess_system`. A scope part has the kind `scope`. Any other kind is
neither. weft runs two workload kinds of a cloudspec architecture:

- `snippet`: one bounded command (`{kind: snippet, command: [<argv>...], environment?}`) run to
  its end, as a Job;
- `process`: a program run on its node's host, as a supervised `Daemon` with isolation `None`.

A scope and an external part map with nothing to run. Any other construct arrives in the
coverage of the `generate weft` step with the status `refused` and the note "weft does not run
this yet". Its rule identifies the construct, such as `weft_service_unsupported`,
`weft_run_as_not_deployer` or `weft_network_unsupported`.

The coverage can also refuse one member of a process part and map the rest. A stop with
`kill: main` is refused as the member `stop.kill` (`weft_stop_unsupported`). Its grace maps, and
weft kills the whole group. A check other than a `ready` check of kind `exec` is refused as
`weft_check_unsupported`. A field that needs a runtime port weft does not serve is refused with
the rule `port_not_served`, which names the port, such as `images` or `secret-store`. A need on a
contract that no part provides, such as a model endpoint, takes the port `managed-services`: the
binding names its player in `needs.<contract>.<name>.engine`, a built-in service of weft
(`weft.credential-pool`, `weft.model-gateway`) or an engine. A need whose player no binding names is
refused with the rule `contract_unbound`.

The full table of rules is in cloudspec's
[`docs/layers/translation.md` § 11](https://github.com/beyond10x/cloudspec/blob/a8e1de69de99c7dec63e33895fe4a76204775903/docs/layers/translation.md#11-weft-submission),
at the commit of the goldens below. When the coverage refuses an object, `cloudspec generate weft`
exits 1 and still writes the file.

## The goldens

[`tests/fixtures/cloudspec/`](https://github.com/beyond10x/weft/tree/main/tests/fixtures/cloudspec)
holds seven submissions written by cloudspec. `goldens.lock` records the cloudspec commit they
come from and the sha256 of each file. A test fails when a file differs from its line, or when
the lock records another commit than `CLOUDSPEC_REV`. The goldens, the vendored blocks and
`CLOUDSPEC_REV` are at cloudspec `a8e1de6`, which writes `cloudspec-architecture/2`. That commit
also writes `managed.submission.json`, a gateway part that needs the credential pool as the managed
offering `weft.credential-pool`; weft does not copy it yet.

| File | Architecture | `generate weft` step | What weft does with it |
|---|---|---|---|
| `snippet.submission.json` | `hello`: one scope and one snippet part, no binding | 4 mapped, 0 mapped with loss, 0 refused | accepts it; runs the snippet `hello` to a `Succeeded` Job |
| `process.submission.json` | `process`: three process parts on a host and a pool, no binding | 46 mapped, 2 mapped with loss, 0 refused | accepts it; applies three `Daemon` workloads with their ports, links, border and egress |
| `workload-config.submission.json` | `workload-config`: a service and an agent, no binding | 5 mapped, 0 mapped with loss, 11 refused (the service, the agent, a port, the variables and files from secrets of both, and their image and package as `port_not_served`) | accepts it; its coverage refuses both parts, so the apply defines no workload and the release stays `Planned` |
| `workstation.submission.json` | `workstation`, translated from an agenticspec deployment, with a binding | 4 mapped, 0 mapped with loss, 29 refused (services, agents, network paths, secrets of keys, a volume, fields as `port_not_served`, and the gateway's model endpoint need as `contract_unbound`) | accepts it; its coverage refuses every workload part, so the apply defines no workload, puts `operator` on the border, and the release stays `Planned` |
| `host-daemon.submission.json` | `host-daemon`: three process parts on a host and a pool, no binding | 32 mapped, 2 mapped with loss, 7 refused (an `http` ready check, a process of shape job, a process run as another user, the links to it) | accepts it; applies `pool-daemon` as a `Daemon` workload with its volumes, ports and links, without its `http` check |
| `model-gateway-host.submission.json` | `model-gateway-host`: three process parts on a host (gateway, local model runtime, pool), with a binding that names their commands | 25 mapped, 0 mapped with loss, 0 refused (the three commands, the pool's environment file and the variable `MODELS_DIR` of `local-models` from the binding) | accepts it; applies `gateway`, `local-models` and `pool` as `Daemon` workloads, each with the command of the binding, its environment, its environment files and its port, and the gateway's egress; the optional GPU of `local-models` becomes no claim |
| `model-gateway-host-secrets.submission.json` | `model-gateway-host` of cloudspec's `fixtures/weft/model-gateway-host-secrets.yaml`: the same, with the gateway's `MODEL_CREDENTIAL_A` and `MODEL_CREDENTIAL_B` from the secrets `model-credential-a` and `model-credential-b` | 27 mapped, 0 mapped with loss, 0 refused (the two variables written as grants on the part `gateway`) | accepts it; applies the three parts as `model-gateway-host` and grants both secrets to `gateway`, each an `EnvVar` of its target at the latest version, of the key its grant names (the variable's name, `MODEL_CREDENTIAL_A` and `MODEL_CREDENTIAL_B`); the secrets must exist first as `Platform` secrets of the platform's scope, and the latest version of each, when there is one, must hold that key |

## How a submission runs

The control host serves two routes under `/cloudspec/`, on the listener of its HTTP surfaces,
beside the command routes `/weft/commands/<name>`. Each request is sent by a caller acting in a
scope.

1. **Submit.** `POST /cloudspec/submissions?formation_id=<id>` with the bytes of the file as the
   body. The reader checks the file ([what weft refuses](#what-weft-refuses)).

   An accepted file runs `weft.deployments.SubmitDeploymentSource` in the caller's scope with
   kind `Cloudspec`, format version `cloudspec-weft-submission/1`, the source digest and the two
   member digests, and no translator. When the command answers `submitted`, the file's bytes are
   kept under the source digest in the same transaction. The route answers what the command
   answers. Its event carries the `source_id`.
2. **Plan.** `weft.deployments.PlanFromSource` with `{source_id, scope_id, environment_id}`
   reads the kept file, checks it again with the reader, and records a new revision of the
   source's formation whose document digest is the architecture digest. It also records a plan
   with the source and no translation. It answers `planned` with the `plan_id`.
3. **Record the plan's result.** `weft.deployments.RecordPlanResult`, sent as
   `weft.actors.ReleaseController` with the plan's diff and simulation, makes a plan without
   violations `Ready`. The control host does not simulate a plan yet. The caller records the
   result.
4. **Apply.** `POST /cloudspec/plans/<plan_id>/apply` with `{"strategy": "Replace"}` (any rollout
   strategy). In one transaction the route reads the kept file and runs its checks (see the
   table below). A host placement names a node by its name. Then it runs
   `weft.deployments.ApplyPlan`. It replaces the release the environment runs: each workload of
   the formation's earlier revisions in that environment is retired
   (`weft.workloads.RetireWorkload`), and each of its live instances is stopped
   (`weft.workloads.StopInstance`, and `weft.nodes.Stop` for the node that holds it). A part whose
   `upgrade` names `reload` keeps its process: the node signals it for the new instance. Every
   strategy replaces the release so; `Rolling` and `BlueGreen` do not wait for the new instances
   yet. For each `snippet`, `process` or `service` part the coverage does not refuse, in key
   order, it adds:
   - a component named after the part, or reuses an existing one of that name;
   - one workload (`weft.workloads.DefineWorkload`) with the identity
     `<scope>/<formation>/<environment>/<part>`. A `Defined` workload of the scope that already
     holds that identity refuses it: `409` `identity-held` (`weft.workloads.IdentityHeld`), and
     nothing is defined. The earlier release's workloads are retired before the new ones are
     defined, so a changed submission does not meet this refusal;
   - its assignment to the plan's revision and environment;
   - a rollout step with 1 replica.

   It records each link the coverage does not refuse on the port that carries it, puts the
   `border` parts on the border, and declares each egress destination `<host>:<port>` as an
   `egress` claim of its part. Then it starts the release and its first step. It answers `202`
   `{"outcome": "applied", "release_id", "parts": [...], "links": [...], "border": [...],
   "claims": [...], "grants": [...], "retired": [{"workload_id", "component"}], "stopped": [...],
   "not_expressed": [{"step", "object", "reason", "gap"}]}`. `not_expressed` lists each coverage
   entry of that status, of every step in the coverage's order; `gap` is there only when the entry
   names one. What such an entry names is applied nowhere, like what the coverage refuses.
   Each grant a part of the submission carries (`grants: [{secret, key, mode, target, pin}]`, cloudspec
   7cc0c24) is sent as `weft.secrets.GrantSecret` of that secret to the part's workload identity,
   of the key the grant names (cloudspec 48a2311: the key of the secret the variable names, else
   the variable's name), or of the key `value` when it names none (a submission of an older pin),
   after the workload is assigned, and answered as `{"part", "secret", "key", "target",
   "grant_id"}`, its `key` the one the `SecretGranted` event names. The
   secret is the `Active` secret of that name in the plan's scope, of kind `Platform` when the
   scope is the one marked as the platform's, else of kind `Scope`. An `Active` grant of the same
   secret, key, identity and target is kept, so a second apply of the same file grants nothing new.
   The value of such a secret is entered under the key its grant names, with
   `weft secret set <name> --key <key>`: for the golden `model-gateway-host-secrets`,
   `weft secret set model-credential-a --key MODEL_CREDENTIAL_A`. Without `--key` the value goes
   under `value` ([Secrets](control-host-and-node.md#secrets)). While a
   release of the environment still applies, `StartRelease` refuses (`ReleaseInProgress`) and
   nothing is retired.
5. **Run.** For a snippet part, the first step submits its Job. The scheduler places the Job's
   one instance on a node, the node agent runs the part's command with its environment, and when
   it exits 0 the task and the Job read `Succeeded`. For a process part, the scheduler places its
   instance on a node of the part's placement, and the node agent runs it as a host process. For
   a service part, the scheduler places its instance on a node of the part's placement, and the
   node agent starts its image through the node's adapter of isolation `Container`, never as a
   host process.

Each part kind gets one fixed profile:

| Part kind | Workload |
|---|---|
| `snippet` | Shape `Job` (parallelism 1, no retries), restart mode `Never`, isolation `Container`, 1 cpu, priority class `standard`, package kind `Snippet` on the registered runtime named `snippet`. |
| `process` | Shape `Daemon`, isolation `None`, 1 cpu, priority class `standard`, package kind `Process` on the registered runtime named `process`. It takes the part's `run_as`, `prestart`, `stop`, `restart`, `volumes`, `ports`, `limits`, `priority`, `environment_files`, `upgrade` and `checks`. |
| `service` | Shape `Daemon`, restart mode `Always`, isolation `Container`, priority class `standard`, package kind `Image` on the registered runtime named `container`. Its artifact is the digest the part's `image` names (`<name>@sha256:<64 hex>`), which must be registered in the scope as an `Image` artifact. It takes the part's `ports` and claims cpu by its `claims.cpu_millis`, rounded up to whole cpus (1 when absent); `claims.memory_mib` reserves nothing yet, since no node reports its memory. It is never run as a host process. |

All three have one `Main` process that runs the part's `command` words, then its `args`, with its
`environment`. A workload's identity is `<scope>/<formation>/<environment>/<part>`. A process
part with no `run_as` is refused by `DefineWorkload` (`RunAsMissing`): isolation `None` needs a
named host user. Where a process part runs and what it may run as is on
[control host and node](control-host-and-node.md#limits-of-host-processes).

The routes' own answers:

| Status | Route | When |
|---|---|---|
| `400` | submit | no `formation_id` in the query |
| `400` | apply | the body names no `strategy` |
| `403` | both | the caller acts in no scope |
| `404` | both | a path under `/cloudspec/` that is neither route |
| `405` | both | a method other than `POST` |
| `422` | submit | a refused file, `{"refusal": "<name>"}` |
| `422` | apply | a plan that names no source, `{"refusal": "PlanNotFromCloudspec"}` |
| `422` | apply | a scope placed on a pool or a host no node pool or node is named: `UnknownPlacementPool`, `UnknownPlacementHost` |
| `422` | apply | a part that runs `per` instance of a scope with no placement: `UnplacedPerScope` |
| `422` | apply | a host directory of a process part with a `mount` other than `same`: `MountNotSame` |
| `422` | apply | a port with `activation: socket`: `SocketActivationUnsupported` |
| `422` | apply | a link no served port carries: `LinkPortNotServed` |
| `422` | apply | an egress whose `link` names no link, or that names a part without a link: `EgressLinkMissing`; an entry that is neither a link nor `<host>:<port>`: `EgressUnreadable` |
| `422` | apply | an `upgrade` by `reload` with `new_pid: true`: `ReloadNewPidUnsupported` |
| `422` | apply | a grant whose secret the scope does not hold: `{"refusal": "GrantSecretMissing", "part", "secret"}` |
| `422` | apply | a grant whose secret's latest version holds no value under the key the grant names: `{"refusal": "KeyNotInVersion", "part", "secret", "key"}` (a secret with no version yet refuses no key) |
| `422` | apply | a service part weft cannot run: `{"refusal": "ServiceFieldUnsupported", "part", "field"}`, the field `isolation` for any isolation but `container` (a service never runs as a host process), `replicas` for a count other than 1, `image` for an image that names no `sha256` digest |

Each `422` of the apply comes before any command runs. A command that refuses inside the apply
makes the transaction commit nothing, and the route answers that refusal. Examples are
`plan-not-ready`, and `no-runtime` when no runtime of the part's kind is registered.

Limits of what runs today:

- Only the control host's test build reads the caller of a request. A build without its test
  feature has no login and answers every request as one without a caller. It still answers a
  malformed file with its refusal, and an accepted one with `403`.
- The apply starts only the first rollout step. The control host's release controller completes
  a running step once its workload has as many ready instances as the step's replicas. It starts
  the next step once every step before it succeeded, and marks the release live once every step
  succeeded. A submission with no part to run leaves its release `Planned`.
- weft moves no data over a data link: it records the link on the port that carries it.

## Not built yet

:::caution[Planned]
Every construct the coverage refuses (services, until cloudspec maps them for weft; agents,
secrets, volumes, a process of another shape than daemon, a process run as another user than the
deployer, a stop that kills the main process alone, a check other than an `exec` ready check, a
field on a runtime port weft does not serve, and the others in cloudspec's table) does not run.
The apply skips it, and it arrives refused by name in the coverage. A service part's `checks`,
`egress`, `secrets` and `secret_files` are not applied yet.
:::
