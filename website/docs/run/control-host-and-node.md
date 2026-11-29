---
title: Build and run a control host and a node (Planned)
sidebar_label: Control host and node (Planned)
description: Planned - no release of weft exists. How to build the control host weft and the node agent weft-agent from source, start them on one machine with a substrate daemon, and what they run today.
status: planned
---

:::caution[Planned]
No release of weft exists, and no `weft` CLI. Everything on this page is built from source. The
control host has no login yet: a node agent can join only its test build, which listens on
loopback only. Use it to try weft on one machine, not to run a cloud.
:::

## What runs today

Two binaries build from
[`product/cloud/`](https://github.com/beyond10x/weft/tree/main/product/cloud):

| Binary | Crate | Does |
|---|---|---|
| `weft` | `weft-bin` | The control host. It serves the generated HTTP surfaces of `weft-api` and `weft-control`, the node channel and the cloudspec routes on one port, over one SQLite state file. It runs the controllers on a timer. |
| `weft-agent` | `weft-agent` | The node agent. It joins its node with a join token, reports what it observed and opens its session. Then it follows its work list and runs the instances assigned to its node through a `substrate-daemon`. |

This `weft` is the control host, not the planned CLI of the same name.

Not built yet: a login, mutual TLS on the node channel, heartbeats, lease renewal, and the loss of
a silent session. The agent dials plain HTTP.

## Build

You need the Rust toolchain pinned in `rust-toolchain.toml` and `ess` at the version
`ess/ess-inputs.yaml` requires (0.99.21). [Getting started](../getting-started.md#what-you-need)
lists both. The control host's crates are generated from the specification, so generate them
first:

```shell-session
$ tools/synth.sh
$ cargo build -p weft-bin --features test-callers
$ cargo build -p weft-agent
```

`tools/synth.sh` writes the generated crates to `target/generated/`. `weft-bin` uses them as path
dependencies and does not build without them. The binaries are `target/debug/weft` and
`target/debug/weft-agent`.

The feature `test-callers` makes the control host trust the `X-Weft-Caller` header, which names
the actor of each request. Without it, the control host answers every request as one without a
caller, and every command answers `403` `not granted`. A node agent then cannot join.

## Start the control host

```shell-session
$ target/debug/weft --state weft.db --placement Hosts --port 8080
listening 127.0.0.1:8080 callers=test-header
```

| Option | Default | Means |
|---|---|---|
| `--state <path>` | required | The SQLite state file. A state file another control host holds is refused (exit 1). |
| `--placement <name>` | required | The placement this control host serves: `Local`, `Hosts`, `Aws` or `Kubernetes`. `weft.infrastructure.CreateCloud` of a cloud of another placement answers `502` `placement-not-served`. |
| `--log <path>` | the state file's path with `.log` appended | The control host log. |
| `--listen <address>` | `127.0.0.1` | The address to listen on. The test build refuses an address that is not loopback (exit 2). |
| `--port <n>` | `0`, an ephemeral port | The port. |
| `--tick-ms <n>` | `200` | The controllers run once every `n` milliseconds. |
| `--providers <file>` | none | The providers to register, a YAML or JSON list ([Providers](#providers)). A file the control host refuses stops the start (exit 2). |
| `--secret-store <dir>` | none | The secret store: an encrypted file and its key of mode 0600 in `<dir>` ([Secrets](#secrets)). A store that does not open stops the start (exit 2). |

Once it listens, it prints one line: `listening <address> callers=<mode>`. The mode is
`test-header` for the test build and `none` otherwise. A bad argument exits 2.

### A state file of a build before the platform scope

Before cloudspec 7cc0c24 no scope was marked as the platform's. The control host read the secrets
of its providers from the scope its option `--secret-scope` named, where they were secrets of
scope `Scope`. That option is gone, and a command never marks a scope that is open: the mark is
set by `weft.scope.OpenScope`. So the control host upgrades such a state file once, when it opens
it, and prints one line per step on standard error before it listens:

1. It does nothing when a scope is marked already, or when no open scope holds a secret of scope
   `Scope`.
2. It marks the one open scope that holds secrets of scope `Scope` as the platform's.
3. It moves that scope's secrets of scope `Scope` to scope `Platform`. Their identities, versions
   and values stay, so no value is entered again.
4. It keeps the grants of those secrets. A grant to an identity that no `Defined` workload of the
   scope holds would be refused if it were made now; each such grant is named.

```text
weft: state upgrade: scope 0b6f… (local) marked as the platform's: no scope was marked, and it is the one open scope that holds secrets of scope Scope
weft: state upgrade: 5 secrets of scope 0b6f… moved to scope Platform, their identities, versions and values kept
weft: state upgrade: 4 grants of those secrets kept, 0 of them to an identity no Defined workload of scope 0b6f… holds
```

When more than one open scope holds secrets of scope `Scope`, the control host cannot tell which
is the platform's: it names them and does not start (exit 1), and it changes no row. The next
start finds the marked scope and does nothing.

The routes, all on that one port:

| Route | Serves |
|---|---|
| `POST /weft/commands/<Command>` | A command, by the last part of its name: `/weft/commands/JoinNode` for `weft.infrastructure.JoinNode`. |
| `GET /weft/views/<View>?<parameters>` | A view, by the last part of its name. |
| `GET /openapi.json` | The OpenAPI documents of both surfaces, joined. Each alone: `/openapi/weft-api.json`, `/openapi/weft-control.json`. |
| `GET /docs` | The documentation of both surfaces. Each alone: `/docs/weft-api`, `/docs/weft-control`. Each domain page alone: `/docs/<domain>`, such as `/docs/weft-access`. A browser (`Accept: text/html`) gets HTML; any other request gets the Markdown as `text/markdown; charset=utf-8`. |
| `POST /node/hello` | The node channel: the node agent opens its session. |
| `POST /cloudspec/submissions?formation_id=<id>`, `POST /cloudspec/plans/<plan_id>/apply` | A cloudspec submission and its apply ([Submit a cloudspec architecture](cloudspec-submission.md)). |
| `GET /weft/providers` | The registered providers with their state and reason, for the cluster operator ([Providers](#providers)). |

In the test build, a request carries its caller in the header
`X-Weft-Caller: {"actor": "<qualified actor>", "caller": {...}}`. The caller attributes read are
`tenant_id`, `account_id`, `principal_id` and `scope_id`. A header that names no declared actor
counts as no caller.

## Providers

A provider is an outside service that contributes `machines` (GPU instance types), `offerings`
(hosted `model_endpoint` endpoints) or `credentials` (members of the credential pool). The adapters
are `runpod` (`machines`, `offerings`) and `claude` (`credentials`, `offerings`); an entry that
names another contribution is refused at start, and the message names it. The control host
registers the providers listed in the file that `--providers` names:

```yaml
- name: runpod
  adapter: runpod
  contributes: [machines, offerings]
  secret: runpod-api-key
  settings:
    base_url: https://api.runpod.io/graphql
```

```yaml
- name: claude
  adapter: claude
  contributes: [credentials]
  settings:
    members:
      - {secret: claude-token-a, models: [claude-opus-5-5, claude-sonnet-5-5, claude-haiku-5-5], cap: 4}
      - {secret: claude-token-b, model: claude-sonnet-5-5, cap: 4}
```

`secret` names the provider's key. It is never the key itself; Runpod needs one, Claude only with
`offerings`. Each Claude member names its own secret, the model it serves (`model`) or the models
(`models`: one member of the pool per model, named `<secret>.<model>`), and its cap. `settings`
is optional for Runpod: `base_url`, `image` (the image a Runpod pod serves a model with, default
`vllm/vllm-openai:v0.29.0`) and `cloud_type`, which takes only `SECURE`: the adapter starts Runpod
pods on its secure cloud only, and only the operator's command `weft runpod start` (below) starts
one. A GPU type for
which Runpod states no count or memory is listed with `null` for it. The control host reads the
file again every second, and a provider removed from it is `Retired`.

A Runpod entry may also name `pods` and `scale_down`. The model gateway reads them; the gateway
never creates a pod:

```yaml
- name: runpod
  adapter: runpod
  contributes: [machines]
  secret: runpod-api-key
  settings:
    pods:
      - {id: abc123xyz, model: Qwen/Qwen2.5-7B-Instruct@1, key_secret: pod-qwen-vllm-key}
    scale_down: {enabled: true, idle_seconds: 900, resume_seconds: 300}
```

- `pods`: each a Runpod pod id and the model it serves, `<name>@<version>`. The gateway routes the
  model to the pod's OpenAI-compatible API, `https://<id>-8000.proxy.runpod.net/v1` unless the pod
  names a `base_url`, and calls it with `<name>` as the model. The model is listed and counted as
  a `hosted` route. `gpu_count` (default 1) is what a resume asks for. `key_secret` names the
  secret that holds the pod's vLLM key (lower-case letters, digits and `-`): the gateway sends it
  as `Authorization: Bearer <key>`, read from its environment variable of that secret
  (`POD_QWEN_VLLM_KEY` for `pod-qwen-vllm-key`). While that variable is empty, a request for the
  model answers `500` `credential_missing` and the pod is not called. A pod without `key_secret`
  is called with no key. On the local weft, `tools/local-weft.sh apply` grants each pod's
  `key_secret` to the gateway as that variable, as it grants the Runpod key.
- `scale_down`: `enabled` (default `false`), `idle_seconds` (a positive whole number, required when
  enabled) and `resume_seconds` (default 300). With it enabled, the gateway stops a pod (`podStop`;
  never terminated, so its volume stays) after `idle_seconds` with no request. A request for a
  stopped pod resumes it (`podResume`, once for every request that waits) and waits for the pod to
  answer, at most `resume_seconds`; past that it answers `503` with the error `pod_starting`. The
  gateway reads each pod's state once when it starts, and a pod that reads `EXITED` is resumed by
  its first request. A request that finds its pod down (no connection, or the proxy's answer for a
  pod that does not run) is resumed the same way instead of failing. Each stop and resume is one
  line on the gateway's standard error (`pod_stopped`, `pod_resumed`) with the pod, the model, the
  reason and the idle seconds. The gateway reads the Runpod key from its environment variable of
  `secret` (`RUNPOD_API_KEY` for `runpod-api-key`). On the local weft,
  `tools/local-weft.sh apply` grants that secret to the gateway as that variable when the entry
  names a pod, and not otherwise ([Enter a token on the local weft](#enter-a-token-on-the-local-weft)).
- Without `scale_down`, or with `enabled: false`, the gateway never stops or resumes a pod.

The input of `podResume`, the query of a pod's state and the proxy address follow Runpod's
documentation and were not checked against a live pod.

The control host calls a provider, and the model gateway the address its `--provider` names, over
`http://` or `https://`. An `https://` server is verified against the host's root certificates
(`SSL_CERT_FILE` and `SSL_CERT_DIR` when set, else the system's store). A certificate that does not
verify is refused before the request, and its key, is sent: the provider is `Failing` with the
reason `unreachable`, and the gateway answers `provider_failed`.

A secret resolves only from the secret store, as a `Platform` secret of the open scope marked as
the platform's: the scope the cluster operator opened with `weft.scope.OpenScope` and `platform:
true` (cloudspec 7cc0c24, [Secrets](#secrets)). A second open scope with the mark is refused
`PlatformScopeTaken`, and while no open scope has it, no provider secret resolves. While any of its secrets is missing, a provider stays `Registered` with the
reason `secret-missing`, and the control host never calls it; each Claude member shows its own
state. A value entered into the store makes the control host check its providers again. A provider becomes `Ready` only when
its secret resolves and its check passes. It becomes `Failing` when the check fails.

`GET /weft/providers` lists them for the caller `weft.actors.ClusterOperator`. Any other caller
gets `403`:

```shell-session
$ curl -s -H 'X-Weft-Caller: {"actor": "weft.actors.ClusterOperator", "caller": {}}' \
    http://127.0.0.1:8080/weft/providers
{"rows":[{"adapter":"runpod","contributes":["machines","offerings"],"machines":[],"members":[],"name":"runpod","offerings":[],"reason":"secret-missing","secret":"runpod-api-key","state":"Registered"}]}
```

No answer contains a secret's value. The design, with every state and reason, is
[`docs/provider-registry.md`](https://github.com/beyond10x/weft/blob/main/docs/provider-registry.md).

### Start a Runpod pod

`weft runpod` lists, starts, stops and removes pods of the Runpod account. A start costs money from
the moment Runpod places the pod.

```sh
weft runpod pods --key-file runpod.key
weft runpod start --key-file runpod.key --vllm-key-file vllm.key \
  --gpu "NVIDIA RTX A6000" --model Qwen/Qwen2.5-32B-Instruct-AWQ --name weft-qwen \
  --max-model-len 16384 --gpu-memory-utilization 0.92 --volume-gb 80 --container-disk-gb 30
weft runpod stop <pod id> --key-file runpod.key
weft runpod terminate <pod id> --key-file runpod.key
```

- The Runpod key comes from the file `--key-file` names, or from standard input without it (one
  line, not shown on a terminal). It is never an argument, and no output shows it.
- `pods` prints a header and one tab-separated line per pod: id, name, GPU, GPU count, status, cost
  per hour in US dollars, and `secure` or `community`.
- `start` deploys on Runpod's secure cloud only: no argument chooses another cloud. The GPU is a
  GPU type id of Runpod (the machine types the provider lists). The pod's vLLM server serves
  `--model`, with `--max-model-len` and `--gpu-memory-utilization` when given, and takes the key in
  the file `--vllm-key-file` (required) as its `VLLM_API_KEY`: it answers only requests that carry
  `Authorization: Bearer <key>`. `--image` replaces the default image, and `--volume-gb` (50) and
  `--container-disk-gb` (20) size the disks. It prints `pod <id>`, `gpu <name>`,
  `cost_per_hr <dollars>` and `url https://<id>-8000.proxy.runpod.net`.
- `stop` releases the GPU and keeps the volume; `terminate` removes the pod and its volume.
- Arguments that do not read exit 2 before any request; a request Runpod refuses exits 1 with the
  reason, such as `credential-refused`.

Then name the pod in the providers file, with the secret that holds its vLLM key as `key_secret`
(above), so the gateway routes its model to it with that key.

## Secrets

With `--secret-store <dir>` the control host keeps secret values in an encrypted file in `<dir>`
(`secrets.store`, ChaCha20-Poly1305), its key in `secrets.key` beside it, both of mode 0600. The
API never answers a value, and no log line or event holds one.

The operator enters each value with one command, which reads it from standard input and does not
echo it on a terminal:

```shell-session
$ weft secret set claude-token-a --control http://127.0.0.1:8080 --scope <scope_id>
value of secret claude-token-a (not shown):
secret claude-token-a version 3f0c2a5e-8f0b-4d43-9a57-2d1c6f8e4b10
```

It creates the secret in the scope when it has none of that name, of kind `Platform` when the
scope is the one marked as the platform's (`weft.scope.Scope.platform`, cloudspec 7cc0c24), else of
kind `Scope`, and sends `weft.secrets.AddSecretVersion`; it prints the name and the version only.
A `Platform` secret lives only in the marked scope, and is granted only to a workload defined in
that scope (`GranteeNotPlatformPart` otherwise). On the local weft,
`tools/local-weft.sh secret <name>` prints this command with the address and scope filled in.

A grant (`weft.secrets.GrantSecret`, mode `EnvVar`) delivers a secret to the processes of one
workload identity. When such an instance starts, the control host records one
`weft.secrets.SecretDelivery` per grant and writes the values as `NAME=value` lines into the
instance's first environment file, created with mode 0600; the node agent reads it as it starts the
process, and the control host removes it once the start is over. A file that exists is not
written; a missing directory of it is made with mode 0700. A grant whose secret has no value yet
is left out: no delivery is recorded, the file is written without its line, empty when no grant
has a value, and the instance starts. The delivery needs a trust domain (`weft.identity.CreateTrustDomain`), under which the
control host issues the instance's identity document.

## Prepare a node

A node agent joins a node that a node pool provisioned. As the cluster operator, send these
commands in order:

1. `weft.infrastructure.CreateCloud`, then `weft.infrastructure.ConfigureCloud`;
2. `weft.infrastructure.DeclareZone`;
3. `weft.infrastructure.DefinePriorityClass`;
4. `weft.infrastructure.CreateNodePool`;
5. `weft.infrastructure.ProvisionPoolNode`.

The inputs of each step are in
[`sim/experiments/full-setup.yaml`](https://github.com/beyond10x/weft/blob/main/sim/experiments/full-setup.yaml).
[`weft-testkit/src/steps.rs`](https://github.com/beyond10x/weft/blob/main/product/cloud/crates/weft-testkit/src/steps.rs)
sends the same steps, then the default cluster, a tenant, an account, its scope and its quota.

`ProvisionPoolNode` answers the node and its join token:

```shell-session
$ curl -s -X POST http://127.0.0.1:8080/weft/commands/ProvisionPoolNode \
    -H 'Content-Type: application/json' \
    -H 'X-Weft-Caller: {"actor": "weft.actors.ClusterOperator", "caller": {}}' \
    -d '{"node_pool_id": "<pool id>", "name": "<node name>", "zone": "<a zone of the pool>", "join_token_expires_at": "<RFC 3339 time>"}'
```

The answer has the outcome `provisioned` and a `response` with `node_id` and `join_token`. The
expiry must lie in the future, at most 24 hours ahead.

## Start a substrate daemon

The node agent reaches its node only through a `substrate-daemon` on a Unix socket. weft runs
against substrate release 0.29.0. Two scripts of the repository start one:
[`tools/test-setup.d/20-substrate.sh`](https://github.com/beyond10x/weft/blob/main/tools/test-setup.d/20-substrate.sh)
for the tests, and
[`tools/slow.d/40-host-processes.sh`](https://github.com/beyond10x/weft/blob/main/tools/slow.d/40-host-processes.sh)
for host processes. Both do the same:

1. Download the release archive `substrate-daemon-0.29.0-x86_64-unknown-linux-musl.tar.gz` and
   check its SHA-256 against the value in the script.
2. Run the daemon as a transient unit of the user's systemd manager with `Delegate=yes`. The
   unit's cgroup is a cgroup v2 subtree the daemon owns, without root. The unit's first command
   moves itself into the child group `daemon/` and enables `cpu`, `memory` and `pids` for the
   children.
3. Start the daemon with:

   ```shell-session
   $ substrate-daemon --socket <socket> --state <dir>/state.db --workspaces <dir>/workspaces \
       --deployment personal --allow-uid <your uid> --cgroup-root <delegated cgroup root>
   ```

The daemon's startup probe needs bubblewrap (`/usr/bin/bwrap`) and `/usr/bin/socat`. Release
0.29.0 serves host processes when its only listener is the Unix socket and its delegated cgroup
root opens. It then publishes `"process.host":true` in its machine facts (`GET /v1/machine`).

## Start the node agent

Run the agent as the daemon's user:

```shell-session
$ target/debug/weft-agent --control http://127.0.0.1:8080 --node-id <node id> \
    --join-token <join token> --substrate <socket> --report agent.jsonl \
    --host-processes <delegated cgroup root>
```

| Option | Means |
|---|---|
| `--control http://<host>:<port>` | The control host. The agent dials every address the name resolves to, in order. Only `http://`. |
| `--node-id <id>` | The node from `ProvisionPoolNode`. |
| `--join-token <token>` | Its join token. |
| `--substrate <socket>` | The daemon's Unix socket. |
| `--report <path>` | The report file: one JSON line per event (session opened or refused, an instance started, a pass over the work list, a process exit, a refusal). |
| `--host-processes <cgroup root>` | Optional. The daemon's delegated cgroup root (its `--cgroup-root`). Workloads of isolation `None` then run as the daemon's host processes. |
| `--facts <fact file>` | Optional. A file of `name=value` lines. The agent sends its facts when it opens its session. |

The agent:

1. Observes the node through the daemon: its capacity and the isolation it proves.
2. Sends `weft.infrastructure.JoinNode`. The answer is `joined`, or `token-used` when the agent
   restarts on a node that joined before.
3. Sends `weft.infrastructure.RecordNodeObservation` and `weft.inventory.ReportNodeCapacity`.
4. Sends `POST /node/hello` and writes the answer to the report file. A refusal ends the agent
   with exit 1. A lost connection is dialed again after 3 s.
5. Records each instance of its node that an earlier run started and this run does not run as
   failed (`weft.workloads.RecordInstanceFailed`), and writes a line for it to the report file.
   A run holds only the processes it started: after the substrate daemon restarted, nothing runs
   those instances. An instance whose processes the workloads port still reports running is left
   as it is.
6. Follows its work list (`weft.nodes.AssignmentsOfNode`) and starts the instances assigned to
   its node.

A bad argument exits 2, any other failure 1.

How an instance runs:

| Instance | Runs |
|---|---|
| A Job, such as a cloudspec `snippet` | Through the daemon's confined exec: an empty workspace and no network. |
| A `Service` replica | Through the confined exec. With host processes, as a host process, which takes only isolation `None`. |
| A process workload (package kind `Process`, isolation `None`) | As a host process. Without host processes, its start is refused `not-served`. |

Without `--host-processes`, the agent runs exec-only. With the flag, it also runs exec-only when
it cannot find the daemon's user, or when the daemon does not serve host processes. It then says
why in one line on standard error.

## One script for all of it

[`tools/local-weft.sh`](https://github.com/beyond10x/weft/blob/main/tools/local-weft.sh) does
the steps above on one machine and keeps the processes running after the shell that started them
ends:

```shell-session
$ tools/local-weft.sh up
$ tools/local-weft.sh status
$ tools/local-weft.sh apply architectures/model-gateway-host.yaml deploy/local/model-gateway-host.binding.yaml
$ tools/local-weft.sh down
```

`up`:

1. Builds the test build of `weft` and `weft-agent`, the generated crates first, and the programs
   of `weft-testkit`: `credential-pool`, `model-gateway` and `model-provider-stub`. It copies the
   five binaries to `bin/` in the state directory. The units and the parts an apply starts then
   do not depend on the checkout.
2. Starts the substrate daemon 0.29.0 as the user unit `weft-local-substrate`, with
   `Delegate=yes`, as the scripts of [Start a substrate daemon](#start-a-substrate-daemon) do.
3. Starts the control host as the user unit `weft-local-control` on `127.0.0.1`, placement
   `Hosts`, with its secret store in `secrets/` of the state directory and the providers of the
   providers file, which `up` copies to `providers.json` there each time (`--providers`). The
   providers file is `deploy/local/providers.local.json` when it exists, else the committed
   example
   [`deploy/local/providers.json`](https://github.com/beyond10x/weft/blob/main/deploy/local/providers.json);
   `WEFT_LOCAL_PROVIDERS` names another. The local file is ignored by git: it holds your own
   members, so their account names stay out of the repository. The providers read their
   secrets as `Platform` secrets of the platform's scope, which the first `apply` opens.
4. On a new state file, sends the steps of [Prepare a node](#prepare-a-node) as the cluster
   operator, from `CreateCloud` to `ProvisionPoolNode`, and writes the node and its join token to
   `node.env`. The node is named `workstation`, the host that cloudspec's architectures place a
   scope on.
5. Defines the resource class `gpu` with `weft.inventory.DefineResourceClass`: category
   `Compute`, unit `Count`, not divisible, sharing `Exclusive`, scope `NodeLocal`, lifetime
   `Instance`. A node agent's `ReportDevice` for a GPU answers `unknown-class` until the class
   exists. `up` sends it every time, before the agent starts, and also when the units already
   run. The answer `exists` counts as done.
6. Starts the node agent as the user unit `weft-local-agent`, as your user, with
   `--host-processes` on the daemon's cgroup root. It waits for the agent's first opened session.
7. Starts `model-provider-stub` as the user unit `weft-local-provider` on `127.0.0.1:8403`. It
   answers like the one endpoint of the Anthropic Messages API the gateway calls, and calls no
   model. It is no part of an architecture: cloudspec's `model-gateway-host` names the provider as
   an external part, and a binding gives the gateway its address. Port 8402 belongs to the part
   `local-models`, which an apply starts.

A second `up` while the four units run says so and exits 0. `up` fails when another process
listens on the port. `down` stops the units and keeps the state directory, so the next `up` runs
the same cloud and node again. The parts an apply started are host processes of the substrate
daemon and end with it. When the next `up` starts the node agent, the agent records each instance
of its node it no longer runs as failed (`weft.workloads.RecordInstanceFailed`), and the next
`apply` of the same file starts the parts again. `status` prints each unit's state, the control host's address, the
nodes of `GET /weft/views/Nodes` and, when the control host answers, each provider of
`GET /weft/providers` with its state, its reason and its secret's name, and each member of a
provider with its own; names only, never a value. It exits 0 when the four units run and the control host
answers, and 3 otherwise. A bad argument exits 2, a failed step 1.

| Variable | Default | Means |
|---|---|---|
| `WEFT_LOCAL_DIR` | `$HOME/.local/state/weft-local` | The state directory: the binaries, `weft.db`, `weft.log`, `node.env`, `tenant.env`, `agent.jsonl`, the secret store under `secrets/`, `providers.json`, the daemon's files under `substrate/`, the cloudspec checkout and CLI under `cloudspec/` and an apply's files under `apply/`. |
| `WEFT_LOCAL_PORT` | `7480` | The control host's port on `127.0.0.1`. |
| `CLOUDSPEC_URL` | `https://github.com/beyond10x/cloudspec` | The remote `apply` fetches cloudspec from. |

### Apply an architecture

`tools/local-weft.sh apply <architecture> <binding>` runs a cloudspec architecture on the local
weft. `<architecture>` is a path in cloudspec's tree at the commit `CLOUDSPEC_REV` of
`Taskfile.yml`. `<binding>` is a binding file. The four units must run.

1. When the binding, or a file beside it with the same name stem, names `@OLLAMA@`, finds
   `ollama` on `PATH` and the model store: `$OLLAMA_MODELS`, else `$HOME/.ollama/models`. It
   refuses with exit 1 and one line when `ollama` is not on `PATH` or the store is no directory,
   before it looks at the units. It pulls no model.
2. Fetches cloudspec at `CLOUDSPEC_REV` into `cloudspec/src` of the state directory and builds
   its CLI there.
3. Copies the binding, and each file beside it with the same name stem, into `apply/`. It replaces
   each `@WEFT_LOCAL_DIR@` with the state directory, `@OLLAMA@` with the path of `ollama`,
   `@OLLAMA_MODELS@` with the model store and `@HOME@` with `$HOME`, so a committed binding names
   no home directory and no path of one host.
4. Uses the architecture as it is, and writes no copy of it. weft resolves a host placement by the
   node's name, and the local node is named `workstation`, so a scope placed on host
   `workstation` runs on it. The apply refuses a scope placed on any other host with
   `UnknownPlacementHost` and that name.
5. Runs `cloudspec generate weft --from <the architecture> --binding <the copied binding>`
   ([Submit a cloudspec architecture](cloudspec-submission.md)). An exit of 1, a coverage that
   refuses objects, goes on.
6. Sends the tenant and formation steps once, and writes each identity to `tenant.env`:
   `CreateDefaultCluster`, `CreateTenant`, `CreateAccount`; `OpenScope` of the platform's scope
   (`platform: true`, as the cluster operator; an open scope that has the mark already is taken),
   recorded as the account's scope with `RecordAccountScope`, so the account's parts are parts of
   the platform that a `Platform` secret may be granted to; `GrantTopQuota` (64 cpu), then
   `CreateFormation`, `PinFormation`, `CreateEnvironment`, the artifact of package kind `Process`,
   the runtime `process` and the resource class `egress`.
7. Creates the trust domain `weft.local` of the cloud once (`weft.identity.CreateTrustDomain`,
   written to `tenant.env`). A start that gets secrets is issued its identity document under it.
8. When a file beside the binding is `<stem>.members.json`, the members of the credential pool:
   copies the providers file again to `providers.json` in the state directory, and adds each
   member of a provider there that contributes `credentials` to the copied members file, once for
   each model it serves, with the provider's name as its `provider_id`, its secret as its member id
   (with `models`, `<secret>.<model>` for each model), and the model and cap. It prints each one:
   `provider claude: member claude-token-a.claude-sonnet-5-5 (model claude-sonnet-5-5, cap 4) added to the members of the pool`.
   The pool adds the members of that file when it starts (`AddMember`), so a pool that starts
   again holds them again. Then it
   makes each secret the submission grants a part (cloudspec 7cc0c24: `generate weft` writes a
   variable of a host process from a secret as a grant on its part, `{secret, mode: EnvVar,
   target, pin: Latest}`) in the platform's scope without a value, as a `Platform` secret, unless
   the scope has one of that name (`weft.secrets.CreateSecret`). The apply grants it from the
   submission ([Apply a plan](cloudspec-submission.md)); the script sends no
   `weft.secrets.GrantSecret`. Each secret is written to `tenant.env` and not sent again. A
   member's secret that no grant of the submission names is printed. When it holds an active grant
   that an earlier build sent, the grant is named and the secret counts as granted: a new value
   starts the gateway again at the next `apply`. Otherwise the gateway does not get it: cloudspec
   6be94bc grants it through `weft.credentials.DeliverMemberSecret`, which no component of weft
   accepts yet.
   It then refuses (exit 1) when the
   gateway's environment file exists, `$HOME/.config/model-gateway/credentials.env`: weft writes the
   granted values into that file for each start, with mode 0600, and removes it after the start,
   and it leaves a file it did not make alone.
9. Submits, plans, records the plan's result and applies it. It skips this step when the newest
   release of the environment is `Applying`, `Live` or `Planned`, runs a source with the same
   digest, and the granted secrets have the same values as at the last apply (compared by their
   version ids, never by a value). It then reads the parts from that release's steps: an apply of
   the same file would replace that release with an equal one and start every part again. When a
   value was entered since, it applies the same file again, so `gateway` starts again and gets
   it. When a part of that release does not run (its instance failed, exited or was evicted, or
   is unschedulable, as after `down` and `up`), it applies the same file again, so the part starts
   again. A changed submission is applied. weft then replaces the release the environment runs: it
   retires that release's workloads, stops their instances, and the apply prints each retired
   workload. A part whose `upgrade` names `reload` keeps its process, which the node signals
   instead.
10. Prints each `process` or `snippet` part by name: `started` once its instance runs on the node,
   or `refused` with the reason. The reason is the coverage's rule, the apply's refusal, a failed
   instance or an unschedulable one. A part that does neither within 120 s is printed as
   `not started`.
11. For `model-gateway-host`, sends `GET /models` to the gateway on `127.0.0.1:8400`, then one
   `POST /invoke` with each model it lists, the local model, the stub provider's model and the
   models of each provider's members (`claude-opus-5-5`, `claude-sonnet-5-5` and
   `claude-haiku-5-5`, version `latest`: a run of the Claude Code CLI with a member's token), and
   prints each answer with its token counts. The `GET` sends `Content-Length: 0`. The first call
   to a local model loads it, so each invoke may take up to 150 s.

`apply` exits 0 when every part started and every invoke answered 200, and 1 otherwise.

The cluster of the local weft has the minimum isolation `None`. A process part runs with isolation
`None`, and `PlaceInstance` refuses it on a cluster with a stronger minimum
(`below-cluster-container` for `Container`). The cloud keeps its policy
`minimum_isolation: Container`, because no step of weft reads it when it places an instance.

weft's binding for `model-gateway-host` is
[`deploy/local/model-gateway-host.binding.yaml`](https://github.com/beyond10x/weft/blob/main/deploy/local/model-gateway-host.binding.yaml):

| Part | Program | Arguments |
|---|---|---|
| `gateway` | `bin/model-gateway` | `--listen 127.0.0.1:8400 --pool http://127.0.0.1:8401 --provider http://127.0.0.1:8403 --providers providers.json --local http://127.0.0.1:8402 --local-models qwen2.5@1.5b=qwen2.5:1.5b --timeout-ms 120000` |
| `local-models` | `ollama`, found on `PATH` | `serve`, with `OLLAMA_HOST`, `OLLAMA_MODELS` and `HOME` from the binding's environment map |
| `pool` | `bin/credential-pool` | `--listen 127.0.0.1:8401 --members apply/model-gateway-host.members.json --providers providers.json` |

cloudspec gives the component `credential-pool` a level step that binds each `Pending` session
(`PendingSessions` to `BindSession`, every second). `credential-pool` does not run it. When it
starts it writes the record of the refused step on its standard error, one JSON line in
cloudspec's format `cloudspec-step-refusal/1`:

```json
{"format":"cloudspec-step-refusal/1","component":"credential-pool","view":"weft.credentials.PendingSessions","command":"weft.credentials.BindSession","actor":"weft.actors.Instance","every":"PT1S","reason":"step_loop_deferred"}
```

The pool has no status endpoint, so standard error is the only place of the record. The gateway
binds each session itself, as before. The control host runs the level step of the component
`control`: on each tick it refuses every open scale-up of a node pool whose machine the provider
could not make, with the provider's reason. A scale-down makes no machine and is not refused.

The control host runs no build pool (cloudspec's block `cloud.builds`, component `build-pool`) and
no trace stream or telemetry declaration of the observability block. Before it listens it writes
what it does not run on its standard error, one JSON line each: a `cloudspec-step-refusal/1` line
for each of the three level steps of `build-pool` (reason `component_not_run`), and a line of
weft's own format `weft-not-run/1` (keys `format`, `block`, `name`, `reason`) for the component
`build-pool`, its time step `weft.builds.MarkDue`, `weft.observability.TraceStream` and
`telemetry`, which cloudspec's record cannot name:

```json
{"format":"cloudspec-step-refusal/1","component":"build-pool","view":"weft.builds.QueuedJobs","command":"weft.builds.AdmitJob","actor":"weft.actors.Instance","every":"PT1S","reason":"component_not_run"}
{"format":"weft-not-run/1","block":"cloud.builds","name":"weft.builds.MarkDue","reason":"time_step_not_run"}
```

No component accepts the commands of `weft.builds`, `weft.observability.OpenTraceStream` or
`RetireTraceStream`, so the control host has no route for them and answers `404`.

Pool and gateway read the control host's providers file (`--providers`, the same format and
parser). A provider's id is its `name`. `AddMember` with a `provider_id` is accepted for a provider
of the file that contributes `credentials`. It is refused `404 no_such_provider` for a name the
file does not have, and `409 not_contributed` for a provider that contributes no credentials. The
pool takes each provider of the file as `Ready`; it does not check its secrets. A member's row in
`GET /views/Members` carries its `provider_id`, or `null`. The gateway calls a member of a
`claude` provider by running the Claude Code CLI, the provider's `settings.cli` (by default
`claude` on the gateway's `PATH`), not over HTTP:

```sh
claude -p --output-format json --model <model> --no-session-persistence --tools "" \
  --strict-mcp-config --setting-sources "" --disable-slash-commands
```

The member's token, a Claude subscription's setup-token, goes in `CLAUDE_CODE_OAUTH_TOKEN`, and
the prompt on standard input. The CLI runs in an empty directory of its own, which is also its
`HOME`, and is removed after the call. It gets no other variable of the gateway than `PATH`, the
locale, the time zone and proxy settings, so no `ANTHROPIC_API_KEY` and no other member's token
reaches it. No tool, MCP server, settings file or system prompt of weft's own is added. The
answer is the `result` of the CLI's JSON, the token counts its `usage.input_tokens` and
`usage.output_tokens`. A CLI error after the API refused the token (`401`, `403`) makes the member
`Rejected`, after a limit (`429`) it records the limit for 60 s, and anything else answers
`502 provider_failed`. The log names the error's type, never the CLI's text or the token. A member
without a provider goes to `--provider` over the Messages API (`POST /v1/messages`,
`Authorization: Bearer`, `anthropic-beta: oauth-2025-04-20`), the stub provider on 8403. A
provider's model id names no version, such as `claude-sonnet-5-5`. `GET /models` lists it with the
version `latest`, and an invoke of that name with version `latest` reaches its members. A model
that is `<name>@<version>` is listed as it is.

A member of the pool is `Active`, `LoginRequired`, `Rejected` or `Retired`. When the provider answers `401` or `403`
for a member's credential, the gateway records it at the pool (`RecordCredentialRejected`, reason
`unauthorized`, or `expired` or `revoked` when the provider's message says so). The member is
`Rejected` with the reason and the time and takes no new session, its session ends with
`ended_reason` `credential_rejected`, and the gateway calls the provider again with another member.
Once the member's secret is replaced, `ReinstateMember` makes it `Active` again; `RetireMember`
removes it for good. `GET /views/Capacity` on the pool gives one row per model over its `Active`
members, and the console's model gateway page shows it with each member's state and each session's
`ended_reason`.

The pool keeps the figures of cloudspec 7cc0c24 (`story:credential-pool-kpis`). A member carries
`counted` (whether it counts in the usable capacity; `true` when a members file does not say),
`in_flight_cap`, and, from `RecordLimit`, its limit `windows`, `weekly_used_percent` and
`limited_until` (a report without `limited_until` lifts the limit). `RequireLogin` makes an
`Active` member `LoginRequired` until `CompleteLogin`: it takes no session and counts in no
`Capacity` row. A session carries `attempts`, `rebinds`, `queue_wait_ms`, `last_model`,
`last_ttfb_ms` and `last_seen`, which `QueueRequest`, `StartRequest` and `RecordRequest` write;
`RecordRequest` also gives the member its `last_outcome` and `last_model`. `Capacity` adds
`usable_now`, `usable_with_weekly_room`, `usable_in_use` and `weekly_room_percent`. The gateway
sends none of the request commands yet.

The ports on `127.0.0.1`:

| Port | Who listens | Started by |
|---|---|---|
| 7480 | the control host | `up` |
| 8400 | `gateway` | `apply` |
| 8401 | `pool` | `apply` |
| 8402 | `local-models` (Ollama) | `apply` |
| 8403 | `model-provider-stub` | `up` |

The local model runtime is Ollama. The binding names it by the placeholder `@OLLAMA@`, which
`apply` replaces with the path of `ollama` on `PATH`. The binding gives the part its environment
in its map `programs.local-models.environment`: `OLLAMA_HOST=127.0.0.1:8402`, `OLLAMA_MODELS` as
the placeholder `@OLLAMA_MODELS@`, which `apply` replaces with the model store found in step 1, and
`HOME` as `@HOME@`, which Ollama reads and a host process does not get otherwise. cloudspec adds
the map to the part's environment, and the node passes it to the process when it starts it. The gateway routes the model
`qwen2.5@1.5b` to Ollama as `qwen2.5:1.5b`, at Ollama's OpenAI-compatible
`POST /v1/chat/completions`, with no credential and no pool session; every other model goes to the
stub provider through the pool. The model must be in the store already (`ollama pull
qwen2.5:1.5b`); `apply` pulls none. Ollama loads a model at its first call, which can take longer
than the gateway's default wait of 60 s, so the binding gives the gateway 120 s. Ollama uses a GPU
of the host when it finds one, else the processor; cloudspec's part asks for one GPU, optional,
and weft makes no claim of it. weft's HTTP client reads an answer in `Transfer-Encoding: chunked`,
as Ollama may send one.

The tests of the gate never start Ollama, need no GPU and send no request off loopback: a stub of
the local runtime in `weft-testkit` answers in its place.

The members file names two credentials of the model `stub-model@1` by their secrets,
`model-credential-a` and `model-credential-b`, and holds no value. The architecture gives the
gateway the environment file `${home}/.config/model-gateway/credentials.env`. weft writes it for
each start of the gateway with the values the operator entered, as `MODEL_CREDENTIAL_A` and
`MODEL_CREDENTIAL_B`, and the node reads it before the gateway starts. A member whose secret has
no value is not in the file. The gateway still starts, and an invoke bound to that member answers
`500 {"error": "credential_missing", "secret": "model-credential-b", "variable":
"MODEL_CREDENTIAL_B"}` without calling the provider. The stub provider checks only that a
credential arrives.

### Probe the gateway

`tools/local-weft.sh probe` sends the gateway on `127.0.0.1:8400` one `POST /probe` for each
model of its `GET /models`. `tools/local-weft.sh probe <name>@<version>` probes that model only.
It prints one line per model:

```shell-session
$ tools/local-weft.sh probe
probe qwen2.5@1.5b: status 200, route local, 1205 ms
probe stub-model@1: status 200, route hosted, member a, 14 ms
```

It exits 0 when every probe answered 2xx. It exits 1 when one did not, or when the gateway does not
answer. A model that is not `<name>@<version>` exits 2.

The gateway answers `POST /probe` with `{"model", "version"}`. It sends one fixed short input
through the model's route, as an invoke would, and answers with the same status as that invoke:

| Field | Means |
|---|---|
| `model` | `<name>@<version>` |
| `route` | `local` (the local runtime) or `hosted` (the provider through the pool). Absent when the model took no route, such as an unknown model (`404`, `refusal` `model_unknown`). |
| `status` | The status of the invoke. |
| `ttfb_ms` | The time to first byte as the gateway sees it, in milliseconds: from the request's arrival to the first byte of the upstream's answer. The provider and the local runtime answer whole, so this is the time to their whole answer. A request that called no upstream has its duration here. |
| `member` | The member the session was bound to (hosted only). |
| `attempts` | The calls to the provider or the local runtime: one per member tried. |
| `duration_ms` | From the request's arrival to the gateway's answer, in milliseconds. |
| `refusal` or `error` | The refusal or error of an invoke that did not answer 2xx. |

`GET /stats` gives the gateway's counters. They are kept in memory and start again at 0 when the
gateway restarts:

| Field | Means |
|---|---|
| `window_minutes` | 15, the minutes the counts cover. |
| `per_minute` | One entry per minute, oldest first: `minute` (its first second since the epoch), and for each route (`local`, `hosted`, `none` for a request that took no route) the count per status class (`success` 2xx, `client_error` 4xx other than 429, `throttled` 429, `server_error` 5xx). |
| `by_route` | The counts over the 15 minutes, per route and status class. |
| `requests`, `success`, `client_error`, `throttled`, `server_error` | The requests answered over the 15 minutes, and of them each status class. |
| `timeouts` | Of them, those answered `504` (the refusal `timeout`). |
| `in_flight` | The requests the gateway has taken and not answered yet. |
| `queued` | Always 0. The gateway has no queue: it answers each request on a thread of its own. |
| `time_to_first_byte_p50`, `time_to_first_byte_p95` | The time to first byte over the 15 minutes, nearest rank, in milliseconds; `null` before the first request. |
| `duration_p50`, `duration_p95` | The duration over the 15 minutes, nearest rank, in milliseconds; `null` before the first request. |
| `latency_p99` | The duration of the requests other than streaming ones, 99th percentile, in milliseconds. |
| `first_token_latency_p99` | The time to first byte of the streaming requests (`POST /invoke_streaming`), 99th percentile, in milliseconds; `null` before the first one. |
| `recent` | The last 50 requests, newest first: `at` (seconds since the epoch), `route`, `member`, `model`, `status`, `attempts`, `duration_ms`. |

The gateway counts `POST /invoke`, `POST /invoke_streaming` and `POST /probe`, but not `GET
/models` or `GET /stats`. It counts each request once, by the status the client got; each provider
call is one of its `attempts`.

A provider that answers `429` has limited that member. The gateway records the limit at the pool:
the member has no quota left until the provider's `Retry-After` seconds have passed, or 60 seconds
when the provider sends no number. It ends the session with nothing spent and tries once more on
another member. The client gets `200` when that member answers. When the pool has no other member
free, or the provider answers `429` again, the client gets `429` with the refusal
`limit_exceeded`, `held_until` (the earliest time a member of the model is free again) and the
header `Retry-After`. A request that got `200` on the second member counts as `success` with 2
attempts.

The counts and times are named by the KPIs of cloudspec's contract `model_endpoint` (cloudspec
7cc0c24), each id without its prefix `model_endpoint.`; `queued` by `credential_pool.queued`.

### Enter a token on the local weft

The operator enters each value; no script reads, writes or prints one. The secrets of the local
weft:

| Secret | Read by | Reaches it |
|---|---|---|
| `runpod-api-key` | the provider `runpod` of `providers.json`; the gateway as `RUNPOD_API_KEY` when that entry names `pods` (the apply adds the grant to the submission) | the provider at once; the gateway at the next `apply` |
| `claude-token-a`, `claude-token-b` | the members of the provider `claude`; the gateway only through a grant an earlier build sent, kept by the state upgrade, as `CLAUDE_TOKEN_A`, `CLAUDE_TOKEN_B` | the members at once; the gateway at the next `apply` |
| `model-credential-a`, `model-credential-b` | the gateway, as `MODEL_CREDENTIAL_A`, `MODEL_CREDENTIAL_B`, the grants of cloudspec's `fixtures/weft/model-gateway-host-secrets.yaml` | at the next `apply` |

Each is a `Platform` secret of the platform's scope: the scope the first `apply` opens with the
mark `platform` and records as the account's scope.

1. Run `up`, then `apply` once, with the architecture whose gateway takes its credentials from
   secrets. The apply opens the platform's scope, makes the trust domain and the secrets
   `model-credential-a` and `model-credential-b` without a value; the apply of the submission
   grants them to the gateway:

   ```shell-session
   $ tools/local-weft.sh up
   $ tools/local-weft.sh apply fixtures/weft/model-gateway-host-secrets.yaml deploy/local/model-gateway-host.binding.yaml
   local-weft: OpenScope: opened
   ...
   local-weft: CreateTrustDomain: created
   local-weft: provider claude: member claude-token-a.claude-opus-5-5 (model claude-opus-5-5, cap 4) added to the members of the pool
   local-weft: provider claude: member claude-token-a.claude-sonnet-5-5 (model claude-sonnet-5-5, cap 4) added to the members of the pool
   local-weft: provider claude: member claude-token-a.claude-haiku-5-5 (model claude-haiku-5-5, cap 4) added to the members of the pool
   local-weft: provider claude: member claude-token-b.claude-opus-5-5 (model claude-opus-5-5, cap 4) added to the members of the pool
   ...
   local-weft: secret model-credential-a: the submission grants it to gateway as MODEL_CREDENTIAL_A
   local-weft: secret model-credential-b: the submission grants it to gateway as MODEL_CREDENTIAL_B
   local-weft: member secret claude-token-a: no grant names it, so gateway does not get it (cloudspec 6be94bc names that grant with weft.credentials.DeliverMemberSecret, which no component of weft accepts yet)
   local-weft: member secret claude-token-b: ...
   ```

   When it refuses because `~/.config/model-gateway/credentials.env` exists, move that file aside
   and run the apply again: weft makes the file itself at each start of the gateway.
2. Print the command for a secret, then run the command it prints and type the value at its
   prompt. The terminal does not show it, and the command prints the name and the version only:

   ```shell-session
   $ tools/local-weft.sh secret runpod-api-key
   local-weft: enter the value of runpod-api-key with (it reads standard input; a terminal does not echo):
   ~/.local/state/weft-local/bin/weft secret set runpod-api-key --control http://127.0.0.1:7480 --scope <scope_id>
   local-weft: it prints the secret's name and version only; ...
   $ ~/.local/state/weft-local/bin/weft secret set runpod-api-key --control http://127.0.0.1:7480 --scope <scope_id>
   value of secret runpod-api-key (not shown):
   secret runpod-api-key version 3f0c2a5e-8f0b-4d43-9a57-2d1c6f8e4b10
   ```

   Do the same for `claude-token-a`, `claude-token-b` and `model-credential-a`. The stub
   provider takes any value for `model-credential-a`. The path of `bin/weft` is in the state
   directory, `WEFT_LOCAL_DIR`, and `<scope_id>` is the scope of `tenant.env`, the platform's;
   `secret` prints both filled in. The control host reads the providers' secrets there at once.
3. See the providers leave `secret-missing`:

   ```shell-session
   $ tools/local-weft.sh status
   ...
   providers (GET http://127.0.0.1:7480/weft/providers):
     provider runpod (runpod): Failing, transport-unsupported, secret runpod-api-key
     provider claude (claude): Ready
       member claude-token-a.claude-opus-5-5: Ready, secret claude-token-a
       member claude-token-a.claude-sonnet-5-5: Ready, secret claude-token-a
       ...
   ```

   Before a value, a provider reads `Registered, secret-missing`, and so does each member without
   one. `claude` is `Ready` once both members' secrets resolve. `runpod` then reads `Failing,
   transport-unsupported`: its default address is `https://`, and the control host's client speaks
   `http://` only ([Providers](#providers)).
4. Run the same `apply` again. It finds that a granted secret has a value it did not have at the
   last apply, applies the same file again, and the gateway starts with `MODEL_CREDENTIAL_A`. The
   invoke of `stub-model@1` then answers 200 through member `a`.

### Upgrade a local weft from before the platform scope

A state directory written before cloudspec 7cc0c24 holds its secrets in the account's scope that
the control host's `--secret-scope` named, with the grants an earlier `apply` sent. It opens with
this build, and no value is entered again:

1. Stop the units and start them with this build. The control host upgrades the state file at its
   start ([A state file of a build before the platform scope](#a-state-file-of-a-build-before-the-platform-scope)):

   ```shell-session
   $ tools/local-weft.sh down
   $ tools/local-weft.sh up
   $ journalctl --user -u weft-local-control | grep 'state upgrade'
   ```

2. Apply the same architecture and binding as before. Each member's secret with a kept grant is
   named:

   ```shell-session
   $ tools/local-weft.sh apply architectures/model-gateway-host.yaml deploy/local/model-gateway-host.binding.yaml
   ...
   local-weft: member secret claude-token-a: granted to <scope>/<formation>/<environment>/gateway as CLAUDE_TOKEN_A, a grant kept from an earlier build
   ```

3. `tools/local-weft.sh status` lists the providers and members as before the upgrade. The file
   `control.scope` in the state directory is no longer read.

The daemon's socket is `$XDG_RUNTIME_DIR/weft-local/sock`. The units are transient: they do not
start again after a reboot, and `up` starts them again. The unit names are fixed, so one user runs
one local weft.

## Limits of host processes

The agent refuses a host process before anything runs when substrate cannot keep the workload's
rules. The refusal is `NotServed` and names the field:

| Field | Refused when |
|---|---|
| `isolation` | The isolation is not `None`. |
| `run_as` | The user is not the daemon's user. substrate serves host processes only to a client of its own uid and runs them as that uid. The agent reads that user once, from the owner of the socket. |
| `prestart.privileged` | A prestart step is privileged. |
| `stop.kill` | The kill scope is `Main`: substrate's stop always ends every process of the cgroup. |
| `limits.open_files` | The workload sets an open-file limit. That limit must be set before the program runs, and substrate's start takes none. |

The agent keeps the stop grace itself. On stop it sends `SIGTERM` to the cgroup's leader (kill
`Mixed`) or to every process of the cgroup (kill `Group`), waits up to the workload's grace for
the process to end, then calls substrate's stop, which sends `SIGTERM` again and kills the cgroup
after up to 10 s more. A stop runs on its own thread, so a long grace does not hold up the agent's
other workloads.

The CPU and memory limits and the CPU weight are written into the process's cgroup right after it
starts, so the process runs its first milliseconds without them. substrate restarts nothing: the
agent restarts a process by the workload's restart rule.

## What the gate runs

The tests of `task check` start the test build of `weft` and `weft-agent`, with a substrate
daemon 0.29.0 from `tools/test-setup.d/20-substrate.sh`. In
[`cloudspec_snippet.rs`](https://github.com/beyond10x/weft/blob/main/product/cloud/crates/weft-testkit/tests/cloudspec_snippet.rs)
the snippet golden runs to a `Succeeded` Job. The gate tests process workloads through an
in-memory stand-in for host processes. Host processes on a real daemon are tested only in
the slow lane, `tools/slow.d/40-host-processes.sh`.

## What the specification fixes

The specification and its gate fix these for any implementation today:

| Rule | What the specification says |
|---|---|
| The node dials out | A node agent opens one long-lived session to `weft-control` over mutual TLS. A worker opens no inbound port. The session is specified in [`protocols/node-channel.yaml`](https://github.com/beyond10x/weft/blob/main/protocols/node-channel.yaml). |
| Joining | The operator provisions a node from a node pool, which issues a join token. The node agent presents it to join. The node is then `Ready` and takes instances ([nodes and clusters](../concepts/nodes-and-clusters.md)). |
| Observed state | The node agent reports what it observed (heartbeats, instances, usage), not what it was told. Times the control plane decides on are stamped by the control plane. |
| Lost nodes | When heartbeats stop, the session is lost, assignment leases end and the instances are scheduled elsewhere. |
| Access | A cloud is created `SingleUser` (one implicit admin, a local socket, no login) or `Federated` (browser login through an external identity provider), and keeps that mode. |
| The node's records | The node agent is no component of the specification. It sends its records, the processes it runs and their restarts included (`weft.node`), to `weft-control`. |

The setup steps a full cloud needs, in order, are written out as the setup of
[`sim/experiments/full-setup.yaml`](https://github.com/beyond10x/weft/blob/main/sim/experiments/full-setup.yaml):
create the cloud, declare zones, register runtimes, create node pools, provision and join nodes,
open their sessions, create the default cluster, then tenants, accounts and quotas. cloudspec-sim
runs that setup against the specification today
([run cloudspec-sim](../simulator/run.md#simulate)).

## Placements (planned)

The design names how weft itself is deployed:

| Placement | Shape |
|---|---|
| `local` | one process is control plane and worker; single-user access |
| `hosts` | a control host and a node agent per host; workloads in microVMs |
| `aws` | node pools on EC2 launch templates, volumes on EBS, buckets on S3 |
| `kubernetes` | a formation as a namespace, links as network policies |

None of these is implemented.
