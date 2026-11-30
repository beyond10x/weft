# Provider registry

Design of `story:provider-registry-runpod`. The owner said yes to this architecture change on
2026-11-29 ("sure runpod!"). It changes `docs/domain-sketch.md:17`, which said "GPU cloud: run open
models on our own GPUs; no Runpod". That line now says that providers such as Runpod contribute
machines and offerings and are registered through config.

## What a provider is

A provider is an outside service that contributes capacity to weft:

- `machines`: instance types with their devices (kind, count, memory), for node pools;
- `offerings`: hosted endpoints of a contract, `model_endpoint` first;
- `credentials`: members of the credential pool, each a secret with the model it serves and its
  cap (`story:provider-claude-adapter`);
- or several of them, as its adapter allows.

The words follow cloudspec's draft story `providers-contribute` (its PR #49 line): a name, what it
contributes, a secret reference (never a value) and a state.

## Where it lives

- `product/cloud/crates/weft-platform/src/providers.rs`: the registry, its states, the config
  parser, the `SecretSource` trait and the `Adapter` trait.
- `product/cloud/crates/weft-platform/src/providers/http.rs`: the `HttpClient` trait every adapter
  calls through, and `PlainHttp`, the one client of this build: HTTP/1.1 over TCP for `http://`
  and over TLS for `https://`. It reads a body in `Transfer-Encoding: chunked` (Runpod answers its
  GPU types so), else by its `Content-Length`, else to the connection's end, and refuses any other
  transfer coding.
- `product/cloud/crates/weft-platform/src/chunked.rs`: the decoder of the chunked coding, shared
  by `PlainHttp` and the host-process client.
- `product/cloud/crates/weft-platform/src/providers/tls.rs`: the connection both HTTP clients open
  (this one and the gateway's, `weft-testkit/src/http_json.rs`). TLS is rustls with ring; the
  server is verified against the host's root certificates (rustls-native-certs: `SSL_CERT_FILE`
  and `SSL_CERT_DIR` when set, else the system's store). A certificate that does not verify is
  refused before a byte of the request is written, and the error names the host, never a header
  or a body.
- `product/cloud/crates/weft-platform/src/providers/runpod.rs`: the Runpod adapter.
- `product/cloud/crates/weft-platform/src/providers/claude.rs`: the Claude adapter.
- `product/cloud/crates/weft-bin/src/providers.rs`: the control host's side: the config file, the
  reload, and the route.

The registry is loaded from config by the control host. It is not an ESS entity yet: no domain
file declares it, no command registers a provider, and the state file keeps nothing of it.

## Config

`weft --providers <file>` names a YAML list. JSON is valid YAML, so a JSON list works too:

```yaml
- name: runpod
  adapter: runpod
  contributes: [machines, offerings]
  secret: runpod-api-key
  settings:
    base_url: https://api.runpod.io/graphql
```

| Field | Required | Means |
|---|---|---|
| `name` | yes | The provider's name, unique in the file. |
| `adapter` | yes | The code that calls it: `runpod` or `claude`. |
| `contributes` | yes | What the adapter may contribute: Runpod `machines` and `offerings`, Claude `credentials` and `offerings`. Not empty, no repeats. Another contribution is refused, and the message names it and the adapter. |
| `secret` | Runpod; Claude with `offerings` | The name of the provider's own secret in the secret source. Never a value. |
| `settings` | no | The adapter's own settings. Runpod: [Runpod](#runpod). Claude: [Claude](#claude). |

A field the parser does not know, at either level, is refused. A file the control host refuses at
start stops the start (exit 2), and the message names the entry and the field. The control host
reads the file again every second. If the bytes changed, it applies the new list and checks the
providers again. If it refuses a changed file, it keeps what it held and writes the refusal to
stderr once.

## States

Every provider starts Registered. The reason of a provider in any state but Ready is one fixed
word:

| State | Reason | When |
|---|---|---|
| Registered | `unchecked` | Named by the config, not checked yet. |
| Registered | `secret-missing` | Its secret does not resolve. Nothing calls the provider. |
| Ready | none | Its secret resolved, its check passed, and its listings were read. |
| Failing | `credential-refused` | The provider answered `401` or `403`, or an error that says unauthorized. |
| Failing | `unreachable` | No connection, an `https://` certificate that does not verify against the host's roots, or a connection that broke before the answer. |
| Failing | `transport-unsupported` | The address uses a scheme this build's client does not speak (neither `http` nor `https`). |
| Failing | `unexpected-answer` | Any other status, or a body the adapter does not read. |
| Failing | `invalid-config` | A config made without the parser names no adapter or settings it can use. Never called. |
| Retired | `removed-from-config` | No longer in the file. Not called again, still listed. |

A provider whose entry changes, and a Retired one named again, start over as Registered,
`unchecked`. A provider is checked when the control host starts listening and whenever the file
changes. Nothing checks it on a timer.

## Secrets

`SecretSource` resolves a secret by its name. The store is the backend `ClusterStore` of the port
`secret-store` (`story:ports-cloud-secret-store-local`): a control host started with
`--secret-store <dir>` resolves a name to the newest `Enabled` version of the `Active` secret of
that name of kind `Platform` in the open scope marked as the platform's (`weft.scope.Scope.platform`,
opened by the cluster operator with `OpenScope {platform: true}`, cloudspec 7cc0c24), read from the
store. Without the store, or while no open scope has the mark, every name is missing, so every
provider stays Registered with `secret-missing` and none is called.
A value added to the store makes the control host check its providers again. Tests use an
in-memory source or the store.

A provider is `secret-missing` while any of its secrets is missing: its own, and each member's.
Each member of a provider of `credentials` has a state of its own: Registered, `secret-missing`,
while its secret is missing, Ready once it resolves.

A secret's value lives only in a `Secret`. Its `Debug` prints no value and it has no `Display`.
The Runpod adapter puts it into one request header, `Authorization: Bearer <key>`, and nowhere
else. No status, reason, error or log line names a value. `HttpRequest`, which carries the header,
has no `Debug` either.

## Runpod

Runpod is the first entry: `contributes: [machines, offerings]`. The adapter models only what the
registry needs, as three queries to Runpod's GraphQL API. Each one is a `POST` of `{"query": ...}`
to `base_url`:

| Call | Query | Read as |
|---|---|---|
| Check | `myself { id }` | Passes when the account has an id. |
| Machines | `gpuTypes { id displayName memoryInGb maxGpuCount }` | One machine type per GPU type: `device_kind` is the id, `count` is `maxGpuCount`, `memory_gb` is `memoryInGb`. A `null` count or memory is unknown: the row shows `null` and the provider stays Ready. Any other value that is not a whole number makes it `unexpected-answer`. |
| Offerings | `myself { endpoints { id name } }` | One `model_endpoint` offering per serverless endpoint. |

The check runs first. If it fails, nothing is listed. Tests serve recorded bodies from a stub on
loopback (`product/cloud/crates/weft-testkit/tests/providers/`). The bodies were written by hand to
Runpod's documented shapes. No request went to Runpod to make them. On 2026-11-29, 46 of Runpod's
47 GPU types answered `maxGpuCount: null`. The console counts machine types only, so the unknown
count does not show there.

| Setting | Default | Means |
|---|---|---|
| `base_url` | `https://api.runpod.io/graphql` | Where the queries and mutations go. A pod create goes to `/v2/pods` on the same scheme, host and port (Runpod's REST API v2, `https://api.runpod.io/v2/pods`). |
| `image` | `vllm/vllm-openai:v0.29.0` | The image a pod serves its model with. No spaces, quotes or control characters. |
| `cloud_type` | (none) | Only `SECURE` is accepted. Any other value is refused at start. |
| `pods` | none | The pods the model gateway routes a model to. See [Pod routes and scale-down](#pod-routes-and-scale-down). |
| `scale_down` | disabled | Whether the gateway stops an idle pod and resumes it on a request. See [Pod routes and scale-down](#pod-routes-and-scale-down). |

### Pods

`story:runpod-secure-pods`. The adapter can start, stop and remove an on-demand pod that serves one
model (`Runpod::start_pod`, `start_pod_with_key`, `stop_pod`, `terminate_pod`) and list the
account's pods (`list_pods`). The operator's command `weft runpod` calls them (below,
`story:runpod-pod-command`). No gateway route and no control host route starts or removes a pod.
The gateway's scale-down stops and resumes a pod the operator named (below). A start costs money,
and a live start needs the owner's word.

| Call | Request |
|---|---|
| Start | `POST /v2/pods` of Runpod's REST API v2 (`story:runpod-pod-entrypoint`) with `{"name", "image", "cloud": "SECURE", "gpu": {"id", "count"}, "entrypoint": [<argv>], "cmd": [], "env": {"MODEL_NAME": "<model>", "PYTORCH_CUDA_ALLOC_CONF": "expandable_segments:True", "HF_HOME": "/workspace/huggingface", "VLLM_API_KEY": "<key>"}, "ports": ["8000/http"], "disk": <container disk>, "mounts": {"persistent": {"size": <volume>, "path": "/workspace"}}}`; answers `201` with the pod (`id`, `status`, `cost`, `gpu`). |
| Stop | `podStop(input: {podId}) { id desiredStatus }`: frees the GPU and keeps the volume. |
| Remove | `podTerminate(input: {podId})`: answers no fields. |
| List | `query { myself { pods { id name desiredStatus gpuCount costPerHr machine { gpuDisplayName secureCloud } } } }`: read-only. |

A start request names `gpu_type_id` (a machine type's id) and `model`, both required. It may also
name `name` (default `weft-model`), `gpu_count` (1), `volume_gb` (80; 0 asks for no volume),
`container_disk_gb` (20), `max_model_len` and `max_num_seqs` (positive whole numbers) and
`gpu_memory_utilization` (above 0, at most 1); the last three become vLLM's arguments of the same
name, and without them vLLM uses its own defaults. The model is a Hugging Face repository or a path
in the pod. It goes into the argv, so a space, a quote or a control character in it is refused.

The container's argv is the `entrypoint` of the create, the whole command of vLLM's server, and
`cmd` is `[]`, so whatever `ENTRYPOINT` and `CMD` the image has take no part:

```text
vllm serve <model> --host 0.0.0.0 --port 8000 --served-model-name <model>
     [--max-model-len <n>] [--max-num-seqs <n>] [--gpu-memory-utilization <f>]
     --generation-config vllm
```

Runpod's documentation of the create
([Create a pod](https://docs.runpod.io/api-reference-v2/pods/create-a-pod), read 2026-11-29)
names `entrypoint` "Container ENTRYPOINT in exec form, overriding the image's own" and `cmd`
"Container CMD in exec form ... Send `[]` to clear". The GraphQL `dockerArgs` weft sent before is
documented only as "Overrides the container's default start command"; the first live pod, started
with `dockerArgs: "<model> --port 8000 ..."`, restarted again and again and never served. The form
of the argv and its environment follow a start of the same image and model that served
(`github.com/beyond10x/llm-gateway`, crate `llm-runpod`). `PYTORCH_CUDA_ALLOC_CONF` lets PyTorch's
CUDA allocator grow its segments, which leaves less of the GPU's memory unused between them.

The served model name is the model (`PodSpec::served_model_name`). The gateway calls a pod of
`settings.pods` with the `<name>` of its `model: <name>@<version>` (below), so a pod started for
`<model>` is named `model: <model>@<version>` in the providers file.

Every pod's environment sets `HF_HOME` to `/workspace/huggingface`, under the volume, so vLLM keeps
the downloaded model on the volume and not on the container disk (`story:runpod-model-on-volume`).
Runpod resets the container disk when a pod stops and keeps the volume, so a resume after a stop
reads the model from the volume. The default volume of 80 GB holds the weights of
`Qwen/Qwen3.8-27B-FP8` (about 30 GB) with room for a second download; the container disk keeps its
default of 20 GB.

The pod's vLLM server takes an API key: `start_pod_with_key` writes it as the pod's environment
variable `VLLM_API_KEY`, which vLLM's OpenAI server reads when no `--api-key` argument is given,
and then answers `401` to a request under `/v1` without `Authorization: Bearer <key>`. The key is
not in the argv: the exec form runs without a shell, so an argument cannot refer to the variable,
and the variable alone keeps the key out of the command. Runpod stores it with the pod's
environment, where the account's key can read it. A key that is empty or holds a space, a quote or
a control character is refused before any call.

#### `weft runpod`

```text
weft runpod pods [--key-file <file>] [--base-url <url>]
weft runpod start --gpu <type id> --model <hf model> --vllm-key-file <file> [--name <name>]
     [--max-model-len <n>] [--max-num-seqs <n>] [--gpu-memory-utilization <f>] [--volume-gb <n>]
     [--container-disk-gb <n>] [--image <image>] [--key-file <file>] [--base-url <url>]
weft runpod stop <pod id> [--key-file <file>] [--base-url <url>]
weft runpod terminate <pod id> [--key-file <file>] [--base-url <url>]
```

- The Runpod key is read from the file `--key-file` names, else from standard input (one line,
  without echo on a terminal). It is never an argument. `--base-url` defaults to
  `https://api.runpod.io/graphql`; the pod create of `start` goes to `/v2/pods` on its host.
- `pods` prints a header and one tab-separated line per pod: id, name, GPU, GPU count, status, cost
  per hour in US dollars, and `secure` or `community` (`-` where Runpod answers nothing).
- `start` sends one pod create through `start_pod_with_key`, so every guard below holds: no
  argument names a cloud. `--vllm-key-file` is required: the file's key is the pod's
  `VLLM_API_KEY`. `--image` is the image (default the entry default, `vllm/vllm-openai:v0.29.0`).
  It prints four lines: `pod <id>`, `gpu <GPU type>`, `cost_per_hr <dollars>` and
  `url https://<id>-8000.proxy.runpod.net`.
- `stop` prints `pod <id> <desired status>`. `terminate` removes the pod and its volume and prints
  `pod <id> terminated`.
- No output holds a key or an argument's value. Arguments that do not read, an empty key file, and
  a start the adapter refuses exit 2 before any request; a request that fails exits 1 with the
  adapter's reason (`credential-refused`, `unreachable`, `unexpected-answer`).

Every pod runs on Runpod's secure cloud. Four things hold that:

- a start request has no field that chooses the cloud;
- a `cloud_type` of anything but `"SECURE"` in a request or in the settings is refused before any
  call (`cloud-type-refused`);
- the create always writes `"cloud": "SECURE"` (the REST API v2 field; its default is `SECURE`
  too, and its only other value `COMMUNITY`);
- the body is checked last (`secure_create`): its `cloud` must be the string `SECURE`, and it must
  not name `cloudType`.

Runpod's public documentation (read 2026-11-29) shows the GraphQL mutations and the REST API v2
create above. It does not show that the image's vLLM reads `VLLM_API_KEY` (vLLM's documentation and
source say it does). The create's answer was not seen from Runpod; its fields follow the documented
`Pod` of the REST API v2. No live pod was started with this create yet.

### Presets

`story:runpod-model-presets`. A preset is an approved model with its GPU types in order of
preference, the least memory per GPU, the image, the vLLM settings (`--max-model-len`,
`--max-num-seqs`, `--gpu-memory-utilization`, and `vllm_args`, which follow the fixed arguments of
`PodSpec::argv` in the create's `entrypoint`), the disks and a price ceiling per hour in US dollars.
The catalogue is committed data, `product/cloud/crates/weft-platform/src/providers/runpod/presets.json`
(format `weft-runpod-presets/1`), read by `runpod::presets`. It is not in the ESS model: the
registry is not either, and an offering's price is a field of the route's row only. A preset's
`served_model` is `<model>@<version>` of its own model, since a pod serves the model under the
model's name (`PodSpec::served_model_name`); `vllm_args` may not name an argument weft sets
(`--served-model-name`, `--generation-config` and the others), and may hold quotes, since the
argv runs without a shell.

The first preset is `Qwen/Qwen3.8-27B-FP8`, routed as `Qwen/Qwen3.8-27B-FP8@fp8`, with a ceiling
of 2.00 USD per hour for an owner's bound of under 2 EUR. Its settings are llm-gateway's documented
48 GB profile (`docs/model-profiles.md` of that repository, "Default: broad availability, 32k
context"): image `vllm/vllm-openai:v0.27.1`, L40S then A40 (48 GB), max model length 32768, 8
sequences, 0.90 of the GPU's memory, an 80 GB volume holding the model; thinking off
(`--default-chat-template-kwargs {"enable_thinking":false}`) with the model card's non-thinking
sampling (`--override-generation-config` with temperature 0.7, top_p 0.8, top_k 20 and
presence_penalty 1.5), then the profile's flags.

- `settings.presets` lists the ids an entry offers, and an unknown id is refused at parse.
  `settings.pod_key_secret` names the secret of the started pods' API key.
- The listing sends one price query per GPU type:
  `gpuTypes(input: {id}) { id memoryInGb securePrice lowestPrice(input: {gpuCount, secureCloud: true}) { uninterruptablePrice stockStatus } }`.
  Each preset is an offering with `price {model, machine, per_hr_usd, ceiling_per_hr_usd}`. The
  machine is the first type that is in stock (`stockStatus` not `null`), priced at or under the
  ceiling, and not stated below the memory.
- `POST /weft/providers/<name>/start {"preset"}` (cluster operator only) and
  `weft runpod start --preset` read the prices again and create the pod through
  `start_pod_with_key`, so `secure_create` holds. When no type fits, they refuse with the prices
  and send no create. The
  route adds the pod to the entry's `settings.pods` in the providers file. The running gateway
  routes the pod's model from its next request on, with no restart
  ([Pod routes and scale-down](#pod-routes-and-scale-down)).

### Pod routes and scale-down

`story:runpod-idle-scale-down`. The operator names pods that exist already; weft creates none. The
model gateway (`--providers <file>`) routes each pod's model to the pod:

```yaml
- name: runpod
  adapter: runpod
  contributes: [machines]
  secret: runpod-api-key
  settings:
    pods:
      - {id: abc123xyz, model: Qwen/Qwen2.5-7B-Instruct@1}
    scale_down: {enabled: true, idle_seconds: 900, resume_seconds: 300}
```

| Field of a pod | Required | Means |
|---|---|---|
| `id` | yes | Runpod's id of the pod: letters, digits, `-` and `_`. No two pods of an entry name the same id. |
| `model` | yes | The model the pod serves, `<name>@<version>`. The gateway calls the pod with `<name>` as the model. No two pods of an entry serve the same model. |
| `base_url` | no | The pod's OpenAI-compatible API. Default `https://<id>-8000.proxy.runpod.net/v1`, Runpod's proxy of port 8000. |
| `gpu_count` | no | The GPUs a resume asks for, default 1. |
| `key_secret` | no | The name of the secret that holds the pod's vLLM API key (`story:runpod-pod-command`): lower-case letters, digits and `-` inside. The gateway sends the key to the pod as `Authorization: Bearer <key>`. Never a value. |

| Setting of `scale_down` | Default | Means |
|---|---|---|
| `enabled` | `false` | Whether the gateway stops and resumes the entry's pods. |
| `idle_seconds` | (none) | A positive whole number, required when `enabled` is true: the seconds with no request after which a pod is stopped. |
| `resume_seconds` | 300 | How long a request for a stopped pod waits for it to answer. |

A key either level does not know is refused at start, and so is `enabled: true` without
`idle_seconds`.

- The gateway calls `POST <endpoint>/chat/completions` as it calls the local runtime. A pod that
  names `key_secret` gets `Authorization: Bearer <key>` on that call and on `GET <endpoint>/models`,
  the key read from the gateway's environment variable of that secret (`pod-a-vllm-key` is
  `POD_A_VLLM_KEY`). While that variable is unset or empty, a request answers `500`
  `credential_missing` with the secret and the variable, and the pod is not called. A pod without
  `key_secret` gets no `Authorization` header. A local route wins over a pod route, and a pod route
  over a pool member of the same model. `/models` lists the model as `hosted`, and `/stats` counts its requests under the route
  `hosted`. A pod that fails answers `502` `pod_failed`.
- With `scale_down` enabled, one thread checks each pod every 200 ms. A pod that no request called
  for `idle_seconds` is stopped with `podStop`. It is never terminated, so its volume stays.
- The gateway does not take a pod to be running. When it starts, and when the file adds a pod, it
  reads the pod's state once with the read-only query `pod(input: {podId}) { id desiredStatus }`
  (one line `pod_status`). A pod that reads `EXITED` counts as stopped. If the read fails, or says
  anything else, the pod counts as running until a request finds it down.
- A request for a stopped pod sends `podResume(input: {podId, gpuCount})` once, however many
  requests wait. Each request then waits until `GET <endpoint>/models` answers `200`, at most
  `resume_seconds` from its arrival. Past that it answers `503` `pod_starting`. A resume that
  Runpod refuses answers `502` `pod_failed`, and the next request tries again.
- A request whose call finds the pod down takes the same resume path and calls the pod once more,
  instead of answering `pod_failed`. Down means no connection, or an answer `502`, `503` or `404`
  (what Runpod's proxy answers for a pod that does not run), while the pod does not answer
  `GET <endpoint>/models`. The line `pod_down` names it.
- Each stop and each resume is one line on the gateway's standard error: `pod_stopped` or
  `pod_resumed`, with the pod id, the model, the reason (`idle` or `request`) and the idle seconds.
  `pod_resumed` also names `providers_digest`, the SHA-256 of the providers file the resume was
  routed by: the gateway resumes only a pod that file names.
- The Runpod key is the gateway's environment variable of the entry's `secret`, the name in upper
  snake case (`runpod-api-key` is `RUNPOD_API_KEY`). Without it a stop or resume fails, and the line
  `pod_stop_failed` or `pod_resume_failed` names the variable.
- Without `scale_down`, or with `enabled: false`, the gateway never calls Runpod.

The gateway follows the file while it runs (`story:gateway-reloads-pods`). It reads the file again
before each request and every 200 ms, and takes changed bytes for the next request, with no
restart:

- Its pod routes and the Claude Code CLIs of its claude providers are built again from the new
  file. A pod whose entry, provider endpoint, secret and `scale_down` did not change keeps its
  state (running, stopped, last use). A changed pod starts over, as at the gateway's start: taken
  to run, its state read once when `scale_down` is enabled.
- A pod the file no longer names is dropped (one line `pod_route_dropped` with the pod and the
  model). The gateway never calls, stops or resumes it again; a request already calling it ends as
  it would have.
- At start the line `providers_read digest=<sha256>` names the SHA-256 of the file's bytes, and
  each change taken is one line `providers_reloaded digest=<sha256>`.
- A changed file that does not read, or that the parser refuses, keeps the routes of the last file
  taken. One line `providers_refused digest=<sha256> error=<message>` (or `providers_unreadable
  error=<message>`) names it, once for the same bytes.
- The credential pool still reads the file at its start only: a provider added for its members
  takes a restart of the pool.

Not verified against Runpod (documentation only): the input of `podResume`, the status query
`pod(input: {podId})`, the proxy URL form and the proxy's answers for a pod that does not run. No
live pod was read, stopped or resumed.

## Claude

`contributes: [credentials]`, `[offerings]` or both; `machines` is refused at start by name.

```yaml
- name: claude
  adapter: claude
  contributes: [credentials]
  settings:
    members:
      - {secret: claude-token-a, models: [claude-opus-5-5, claude-sonnet-5-5, claude-haiku-5-5], cap: 4}
      - {secret: claude-token-b, model: claude-sonnet-5-5, cap: 4}
```

| Setting | Required | Means |
|---|---|---|
| `members` | with `credentials`, refused without | A non-empty list of `{secret, model, cap}` or `{secret, models, cap}`. With `model`, the entry is one member of the credential pool, named by its secret (the member id), with the model the credential serves. With `models` (a non-empty list, no model twice), it is one member per model, named `<secret>.<model>`, all with the same secret. `cap` is the live sessions each member takes at most (a positive integer). A member may name `account` (a DNS label of 1 to 56 characters) instead of `secret`: its secret is `claude-<account>`, which the control host creates once, without a value, as a `Platform` secret that the provider manages. An entry with both `secret` and `account`, or with neither, is refused. A secret named twice, or both `model` and `models`, is refused. |
| `cli` | no | The Claude Code CLI the model gateway runs to call a member, default `claude` on the gateway's `PATH`. |
| `base_url` | no | The hosted API of `offerings`, default `https://api.anthropic.com`. |

- The model gateway calls a member of `credentials` through the Claude Code CLI, not over HTTP
  (`story:claude-provider-via-cli`): `claude -p --output-format json --model <model>
  --no-session-persistence --tools "" --strict-mcp-config --setting-sources ""
  --disable-slash-commands`, with the member's token (a subscription's setup-token) in
  `CLAUDE_CODE_OAUTH_TOKEN` and the prompt on standard input. It runs in an empty directory of its
  own, which is also its `HOME`, and gets no other variable of the gateway except `PATH`, the
  locale, the time zone and proxy settings. No system prompt of weft's own is added. The models are
  `claude-opus-5-5`, `claude-sonnet-5-5` and `claude-haiku-5-5`.

- `credentials`: no call checks a member. A member is Ready when its secret resolves; the provider
  is Ready when all its secrets resolve.
- `offerings`: the entry names `secret`, the hosted API's key. The check is `GET
  <base_url>/v1/models` with the key as the header `x-api-key` and `anthropic-version:
  2023-06-01`; `401` or `403` is `credential-refused`. Each model of the answer's `data` is one
  `model_endpoint` offering: its `id`, and its `display_name` as the name. The test stub answers a
  body written by hand to the documented shape; no request went to the hosted API.

## Member secrets

The control host grants the secret of each member of a Claude provider that is not `Retired` to
the part `gateway` of the platform: a `Defined` workload of the platform's scope whose identity
ends in `/gateway`. The secret becomes the variable of its name, so `claude-token-a` becomes
`CLAUDE_TOKEN_A` (`story:claude-member-secrets`; `weft-bin`'s `member_grants.rs`). The control
host sends `weft.secrets.GrantPlatformSecret` as `weft.actors.ControlPlane` once the platform's
scope holds the secret. It does this on the next tick after the providers file changes. It never
grants the same secret, part and variable twice. An active grant from an apply or one made by
hand is left alone. When a member leaves the file, the control host revokes the grant it made
(`weft.secrets.RevokePlatformGrant`). A grant revoked by hand stays revoked while the member stays
in the file. A refused command is tried again after a wait that doubles. The gateway gets a newly
granted value at its next start. These are the two member-grant steps of cloudspec's component
`credential-pool`. Their rows are the members of the providers file, not
`weft.credentials.MemberDelivery` records: no component of weft holds that entity, and the
control host writes a `weft-not-run/1` line for it.

A member may name an account label instead of a secret:

```yaml
- name: claude
  adapter: claude
  contributes: [credentials]
  settings:
    members:
      - {account: acct0, models: [claude-opus-5-5], cap: 2}
```

Its secret is `claude-<account>`. The control host creates that secret once, as a `Platform`
secret of the platform's scope with no value and `managed_by` set to the provider's name
(`weft.secrets.CreateSecret` as `weft.actors.ControlPlane`). If a secret of that name already
exists, it is used as it is; a secret the operator made has no `managed_by` and stays so. The
operator enters the value as for any secret. `managed_by` is a field of `weft.secrets.Secret`
(cloudspec 5535eb3): only `CreateSecret` sets it, no command changes it, and the view
`weft.secrets.Secrets` shows it. weft does not derive it from the providers file. `GET
/weft/managed-secrets` lists the secrets of the platform's scope that are not `Deleted` and whose
`managed_by` names a provider, as `{"rows": [{"name": "claude-acct0", "managed_by": "claude"}]}`,
for `weft.actors.ClusterOperator` and for a caller acting in the platform's scope. Every other
caller gets `403`. The list holds names only, never a value. A secret stays listed after its
member leaves the file. The secrets page of the account console reads `managed_by` from the rows
of `weft.secrets.Secrets`, hides these secrets until **Show managed secrets** is on, and then names
the provider of each under Managed by. `tools/local-weft.sh apply` adds an account member to the
pool's members file with the secret `claude-<account>`.

## Route

`GET /weft/providers` answers `{"rows": [...]}`, one row per provider:

```json
{"name": "runpod", "adapter": "runpod", "contributes": ["machines", "offerings"],
 "secret": "runpod-api-key", "state": "Registered", "reason": "secret-missing",
 "machines": [], "offerings": [], "members": []}
```

A claude row of `credentials` lists its members, each with `member_id`, `secret`, `model`, `cap`,
`state`, `reason` and `account` (the label, or `null`). Whether a provider manages a secret is the
secret's `managed_by`, not a member's field. `secret` is `null` when the entry names none:

```json
{"name": "claude", "adapter": "claude", "contributes": ["credentials"], "secret": null,
 "state": "Registered", "reason": "secret-missing", "machines": [], "offerings": [],
 "members": [{"member_id": "claude-token-a", "secret": "claude-token-a",
   "model": "claude-sonnet-4-5", "cap": 4, "state": "Registered", "reason": "secret-missing",
   "account": null}]}
```

It answers only the caller `weft.actors.ClusterOperator` (`403` for any other caller and for no
caller) and only `GET` (`405`). It sits under `/weft/`, which the consoles' server forwards to the
control host. Each request is written to the control host log as a request line with no
operation.

## OPEN

- OPEN: how this maps onto cloudspec's layer-2 Provider once cloudspec models it (story
  `providers-contribute`). The expected mapping: an entry becomes a provider registered by a
  command with its name, contribution kinds and a reference to a layer-6 secret. The check becomes
  the verify command, removal becomes retire, and the four states carry over unchanged. Machine
  types become instance families with devices for node pools, and offerings become layer-8
  offerings of `model_endpoint`. weft then takes the provider from its vendored blocks and drops the
  config file, or keeps the file as the operator's way to send the register commands. That is
  decided when cloudspec lands it.
- OPEN: a provider's secrets are `Platform` secrets of the platform's scope (cloudspec 7cc0c24),
  which an account acts in once it records that scope as its own (`tools/local-weft.sh` does);
  `AddSecretVersion` is granted to account actors only, not to the cluster operator.
- OPEN: the registry adds no credentials member to the credential pool itself. `tools/local-weft.sh
  apply` writes each member of a provider of `credentials` into the pool's members file with its
  `provider_id` (the provider's name), and pool and gateway read this file with `--providers`
  (`story:provider-members-in-pool`). The pool takes a provider of the file as Ready; the
  registry's state does not reach it.
- OPEN: whether Runpod's GraphQL API takes the key as a bearer header for these queries. Runpod
  documents the `api_key` query parameter, which would put the key into URLs. Verify this with a
  real key before Ready is relied on.
- OPEN: a check on a timer, so that a Failing provider recovers without a file change.
- OPEN: pods. Which command starts a pod, and how the gateway routes to its port 8000, are not
  decided. Also open: a gated model's token (`HF_TOKEN` from the secret store), a CUDA version
  filter for the image (`allowedCudaVersions`), and Runpod's error message when no machine is free
  (today it reads `unexpected-answer`). Runpod plans to retire the GraphQL API in early 2027 in
  favour of REST v2 (`POST /v2/pods` with `cloud: SECURE`).
- OPEN: weft serves no `machines` port. A Ready provider's machine types are listed, not
  provisioned, and node pools do not name a provider.
- OPEN: a console page. The route is readable through the consoles' forwarding, but no UI document
  shows it. A provider is not in the ESS model, so a page needs a host slot.
