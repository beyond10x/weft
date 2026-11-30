---
title: Providers of the control host (Planned)
sidebar_label: Providers (Planned)
description: Planned - no release of weft exists. The providers file of the control host built from source - Runpod machines and pods with scale_down, Claude members and the Claude Code CLI, the keys they read - and the command weft runpod.
status: planned
---

:::caution[Planned]
No release of weft exists, and no `weft` CLI. Everything on this page runs on the control host
built from source ([control host and node](control-host-and-node.md)), which has no login yet.
:::

## The providers file

A provider is an outside service that contributes `machines` (GPU instance types), `offerings`
(hosted `model_endpoint` endpoints) or `credentials` (members of the credential pool). The adapters
are `runpod` (`machines`, `offerings`) and `claude` (`credentials`, `offerings`); an entry that
names another contribution is refused at start, and the message names it. The control host
registers the providers listed in the file that `--providers` names
([Start the control host](control-host-and-node.md#start-the-control-host)):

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
pods on its secure cloud only, and only the operator's command `weft runpod start`
([Start a Runpod pod](#start-a-runpod-pod)) starts one. A GPU type for
which Runpod states no count or memory is listed with `null` for it. The control host reads the
file again every second, and a provider removed from it is `Retired`.

## Runpod pods and scale_down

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
  gateway reads each pod's state once when it starts or when the file adds the pod, and a pod that
  reads `EXITED` is resumed by its first request. A request that finds its pod down (no
  connection, or the proxy's answer for a pod that does not run) is resumed the same way instead
  of failing. Each stop and resume is one line on the gateway's standard error (`pod_stopped`,
  `pod_resumed`) with the pod, the model, the reason and the idle seconds; `pod_resumed` also
  names `providers_digest`, the SHA-256 of the providers file it resumed the pod by. The gateway
  reads the Runpod key from its environment variable of `secret` (`RUNPOD_API_KEY` for
  `runpod-api-key`). On the local weft,
  `tools/local-weft.sh apply` grants that secret to the gateway as that variable when the entry
  names a pod, and not otherwise
  ([Enter a token on the local weft](control-host-and-node.md#enter-a-token-on-the-local-weft)).
- Without `scale_down`, or with `enabled: false`, the gateway never stops or resumes a pod.
- The gateway follows the providers file while it runs: it reads the file again before each
  request and every 200 ms, and a change (a pod added, removed or changed, `scale_down` changed)
  takes effect for the next request, with no restart. A pod the file no longer names is never
  called, stopped or resumed by the gateway again; a pod whose entry did not change keeps its
  state. Each change is one line `providers_reloaded digest=<sha256>`. A changed file the gateway
  cannot read or parse keeps the last file it took, with one line `providers_refused` (or
  `providers_unreadable`) for it. The credential pool reads the file at its start only.

The input of `podResume`, the query of a pod's state and the proxy address follow Runpod's
documentation and were not checked against a live pod.

## Addresses and keys

The control host calls a provider, and the model gateway the address its `--provider` names, over
`http://` or `https://`. An `https://` server is verified against the host's root certificates
(`SSL_CERT_FILE` and `SSL_CERT_DIR` when set, else the system's store). A certificate that does not
verify is refused before the request, and its key, is sent: the provider is `Failing` with the
reason `unreachable`, and the gateway answers `provider_failed`.

A secret resolves only from the secret store, as a `Platform` secret of the open scope marked as
the platform's: the scope the cluster operator opened with `weft.scope.OpenScope` and `platform:
true` (cloudspec 7cc0c24, [Secrets](control-host-and-node.md#secrets)). A second open scope with
the mark is refused `PlatformScopeTaken`, and while no open scope has it, no provider secret
resolves. While any of its secrets is missing, a provider stays `Registered` with the reason
`secret-missing`, and the control host never calls it; each Claude member shows its own state. A
value entered into the store makes the control host check its providers again. A provider becomes
`Ready` only when its secret resolves and its check passes. It becomes `Failing` when the check
fails.

## List the providers

`GET /weft/providers` lists them for the caller `weft.actors.ClusterOperator`. Any other caller
gets `403`:

```shell-session
$ curl -s -H 'X-Weft-Caller: {"actor": "weft.actors.ClusterOperator", "caller": {}}' \
    http://127.0.0.1:8080/weft/providers
{"rows":[{"adapter":"runpod","contributes":["machines","offerings"],"machines":[],"members":[],"name":"runpod","offerings":[],"reason":"secret-missing","secret":"runpod-api-key","state":"Registered"}]}
```

No answer contains a secret's value. The design, with every state and reason, is
[`docs/provider-registry.md`](https://github.com/beyond10x/weft/blob/main/docs/provider-registry.md).

## Start a Runpod pod

`weft runpod` lists, starts, stops and removes pods of the Runpod account. A start costs money from
the moment Runpod places the pod.

```sh
weft runpod pods --key-file runpod.key
weft runpod start --key-file runpod.key --vllm-key-file vllm.key \
  --gpu "NVIDIA RTX A6000" --model Qwen/Qwen2.5-32B-Instruct-AWQ --name weft-qwen \
  --max-model-len 16384 --max-num-seqs 8 --gpu-memory-utilization 0.92 \
  --volume-gb 80 --container-disk-gb 30
weft runpod stop <pod id> --key-file runpod.key
weft runpod terminate <pod id> --key-file runpod.key
```

- The Runpod key comes from the file `--key-file` names, or from standard input without it (one
  line, not shown on a terminal). It is never an argument, and no output shows it.
- `pods` prints a header and one tab-separated line per pod: id, name, GPU, GPU count, status, cost
  per hour in US dollars, and `secure` or `community`.
- `start` deploys on Runpod's secure cloud only: no argument chooses another cloud. The GPU is a
  GPU type id of Runpod (the machine types the provider lists). The pod is created with Runpod's
  REST API v2 (`POST /v2/pods` on the host of `--base-url`), whose `entrypoint` is the whole
  command of the pod, so the image's own entrypoint takes no part:
  `vllm serve <model> --host 0.0.0.0 --port 8000 --served-model-name <model>`, then
  `--max-model-len`, `--max-num-seqs` and `--gpu-memory-utilization` when given, then
  `--generation-config vllm`. The pod's environment sets
  `PYTORCH_CUDA_ALLOC_CONF=expandable_segments:True`, and its vLLM server takes the key in the file
  `--vllm-key-file` (required) as its `VLLM_API_KEY`: it answers only requests that carry
  `Authorization: Bearer <key>`. `--image` replaces the default image, and `--volume-gb` (80) and
  `--container-disk-gb` (20) size the disks. It prints `pod <id>`, `gpu <GPU type>`,
  `cost_per_hr <dollars>` and `url https://<id>-8000.proxy.runpod.net`.
- The model is kept on the volume: every pod gets `HF_HOME=/workspace/huggingface`, so vLLM
  downloads the model into the volume mounted at `/workspace`, not onto the container disk. The
  default 80 GB volume holds a model of about 30 GB, such as `Qwen/Qwen3.8-27B-FP8`, with room for
  a second download. Runpod resets the container disk when a pod stops and keeps the volume, so a
  resume after a stop, the gateway's scale-down stop among them, reads the model from the volume
  and does not download it again.
- `stop` releases the GPU and keeps the volume; `terminate` removes the pod and its volume.
- Arguments that do not read exit 2 before any request; a request Runpod refuses exits 1 with the
  reason, such as `credential-refused`.

Then name the pod in the providers file, with the secret that holds its vLLM key as `key_secret`
([Runpod pods and scale_down](#runpod-pods-and-scale_down)), so the gateway routes its model to it
with that key. Name its model `<model>@<version>` with the `--model` it was started with: the
gateway calls the pod with `<model>`, the name its vLLM server serves the model under.

## Runpod presets

A preset is a model that was run before and approved, with what it needs: its GPU types in order
of preference and the least memory per GPU, the image, the vLLM settings, the disk sizes, and the
most it may cost per hour, in US dollars as Runpod prices it. The presets are a file committed with
weft,
[`runpod/presets.json`](https://github.com/beyond10x/weft/blob/main/product/cloud/crates/weft-platform/src/providers/runpod/presets.json).
The first one, `qwen3.8-27b-fp8`, was approved on 2026-11-29:

- model `Qwen/Qwen3.8-27B-FP8`, routed by the gateway as `Qwen/Qwen3.8-27B-FP8@fp8`: the pod's
  vLLM server serves the model under its own name, as every pod `start` creates;
- GPU types NVIDIA L40S, then NVIDIA A40, with at least 48 GB each;
- image `vllm/vllm-openai:v0.27.1`, with the settings of llm-gateway's documented 48 GB profile
  (its `docs/model-profiles.md`, "Default: broad availability, 32k context"): max model length
  32768, at most 8 sequences, 0.90 of the GPU's memory, and the model on the 80 GB volume;
- thinking off: `--default-chat-template-kwargs {"enable_thinking":false}`, with the model card's
  non-thinking sampling as `--override-generation-config
  {"temperature":0.7,"top_p":0.8,"top_k":20,"presence_penalty":1.5}`;
- then the profile's flags: `--language-model-only --max-num-batched-tokens 1536
  --kv-cache-dtype fp8 --mamba-ssm-cache-dtype float16 --mamba-cache-dtype float16
  --enable-prefix-caching --mamba-cache-mode align --reasoning-parser qwen3
  --enable-auto-tool-choice --tool-call-parser qwen3_coder`, after the fixed arguments of `start`
  (`--generation-config vllm` last among them);
- a ceiling of 2.00 USD per hour, for a bound of under 2 EUR per hour. On 2026-11-29 the secure
  price was 1.09 USD for the L40S and 0.59 USD for the A40.

An entry offers the presets its `settings.presets` names, by id; an id that is not in the file is
refused at start. `pod_key_secret` names the secret that holds the API key of each pod started from
a preset:

```yaml
- name: runpod
  adapter: runpod
  contributes: [machines, offerings]
  secret: runpod-api-key
  settings:
    presets: [qwen3.8-27b-fp8]
    pod_key_secret: runpod-pod-key
```

- Each preset is an offering of `model_endpoint` in `GET /weft/providers`, with a `price`: the
  GPU type a start would take now and its secure price per hour, and the ceiling. That GPU type is
  the first of the preset's types that is in stock, at or under the ceiling, and with the memory the
  preset needs. When none is, `machine` and `per_hr_usd` are `null`. The GPU types are still
  listed as machines.
- The console's page Model gateway, section Start a model on Runpod: pick the provider, then the
  model with its cost, then OK. A model with no GPU type at or under its ceiling cannot be picked.
  OK sends `POST /weft/providers/<name>/start` with `{"preset": "<id>"}`, as
  `weft.actors.ClusterOperator`. A preset the entry does not offer answers `404`.
- A start reads the prices again and deploys one pod on Runpod's secure cloud, on the first GPU type
  that fits, with the pod's key as its `VLLM_API_KEY`. When no type fits, it answers `409`
  `no-gpu-under-ceiling` with the prices it read, and sends no deploy. The pod is added to the
  entry's `pods` with `key_secret` set to `pod_key_secret`, and the control host reads the file
  again. The running model gateway routes the pod's model from its next request on, with no
  restart. A YAML file is written back as YAML, without its comments.
- The same from the shell:

  ```sh
  weft runpod presets --key-file runpod.key
  weft runpod start --preset qwen3.8-27b-fp8 --key-file runpod.key --vllm-key-file vllm.key \
    --key-secret runpod-pod-key
  ```

  `presets` prints one line per preset: the GPU type a start would take, its price and the ceiling.
  `start --preset` takes none of the flags the preset sets. Besides the four lines of `start` it
  prints `preset`, `model`, `chosen <GPU type> <price> USD/hr` and `pods_entry <JSON>`, the entry to
  add to `pods`. When no type fits, it exits 1 with the prices it read.

The price query follows the shape Runpod answered on 2026-11-29. For more than one GPU, the price
is taken as per GPU and multiplied by the count; that was not checked.

## Claude members and the Claude Code CLI

Pool and gateway read the control host's providers file (`--providers`, the same format and
parser), as the local weft starts them
([Apply an architecture](control-host-and-node.md#apply-an-architecture)). A provider's id is its
`name`. `AddMember` with a `provider_id` is accepted for a provider of the file that contributes
`credentials`. It is refused `404 no_such_provider` for a name the file does not have, and
`409 not_contributed` for a provider that contributes no credentials. The pool takes each provider
of the file as `Ready`; it does not check its secrets. A member's row in `GET /views/Members`
carries its `provider_id`, or `null`. The gateway calls a member of a `claude` provider by running
the Claude Code CLI, the provider's `settings.cli` (by default `claude` on the gateway's `PATH`),
not over HTTP:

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

## Members of the pool

A member of the pool is `Active`, `LoginRequired`, `Rejected` or `Retired`. When the provider
answers `401` or `403` for a member's credential, the gateway records it at the pool
(`RecordCredentialRejected`, reason `unauthorized`, or `expired` or `revoked` when the provider's
message says so). The member is `Rejected` with the reason and the time and takes no new session,
its session ends with `ended_reason` `credential_rejected`, and the gateway calls the provider
again with another member. Once the member's secret is replaced, `ReinstateMember` makes it
`Active` again; `RetireMember` removes it for good. `GET /views/Capacity` on the pool gives one row
per model over its `Active` members, and the console's model gateway page shows it with each
member's state and each session's `ended_reason`.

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
