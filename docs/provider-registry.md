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
  and over TLS for `https://`.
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
| `settings` | no | The adapter's own settings. Runpod has one: `base_url`, default `https://api.runpod.io/graphql`. Claude: [Claude](#claude). |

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
`--secret-store <dir> --secret-scope <scope_id>` resolves a name to the newest `Enabled` version of
the `Active` secret of that name (kind `Scope`) in that scope, read from the store. Without both,
every name is missing, so every provider stays Registered with `secret-missing` and none is called.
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
| Machines | `gpuTypes { id displayName memoryInGb maxGpuCount }` | One machine type per GPU type: `device_kind` is the id, `count` is `maxGpuCount`, `memory_gb` is `memoryInGb`. |
| Offerings | `myself { endpoints { id name } }` | One `model_endpoint` offering per serverless endpoint. |

The check runs first. If it fails, nothing is listed. Tests serve recorded bodies from a stub on
loopback (`product/cloud/crates/weft-testkit/tests/providers/`). The bodies were written by hand to
Runpod's documented shapes. No request went to Runpod to make them.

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
| `members` | with `credentials`, refused without | A non-empty list of `{secret, model, cap}` or `{secret, models, cap}`. With `model`, the entry is one member of the credential pool, named by its secret (the member id), with the model the credential serves. With `models` (a non-empty list, no model twice), it is one member per model, named `<secret>.<model>`, all with the same secret. `cap` is the live sessions each member takes at most (a positive integer). A secret named twice, or both `model` and `models`, is refused. |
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

## Route

`GET /weft/providers` answers `{"rows": [...]}`, one row per provider:

```json
{"name": "runpod", "adapter": "runpod", "contributes": ["machines", "offerings"],
 "secret": "runpod-api-key", "state": "Registered", "reason": "secret-missing",
 "machines": [], "offerings": [], "members": []}
```

A claude row of `credentials` lists its members, each with `member_id`, `secret`, `model`, `cap`,
`state` and `reason`; `secret` is `null` when the entry names none:

```json
{"name": "claude", "adapter": "claude", "contributes": ["credentials"], "secret": null,
 "state": "Registered", "reason": "secret-missing", "machines": [], "offerings": [],
 "members": [{"member_id": "claude-token-a", "secret": "claude-token-a",
   "model": "claude-sonnet-4-5", "cap": 4, "state": "Registered", "reason": "secret-missing"}]}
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
- OPEN: a provider's secrets are secrets of one account's scope (`--secret-scope`); cloudspec's
  secrets have no cluster scope, and `AddSecretVersion` is granted to account actors only, not to
  the cluster operator.
- OPEN: the registry adds no credentials member to the credential pool itself. `tools/local-weft.sh
  apply` writes each member of a provider of `credentials` into the pool's members file with its
  `provider_id` (the provider's name), and pool and gateway read this file with `--providers`
  (`story:provider-members-in-pool`). The pool takes a provider of the file as Ready; the
  registry's state does not reach it.
- OPEN: whether Runpod's GraphQL API takes the key as a bearer header for these queries. Runpod
  documents the `api_key` query parameter, which would put the key into URLs. Verify this with a
  real key before Ready is relied on.
- OPEN: a check on a timer, so that a Failing provider recovers without a file change.
- OPEN: weft serves no `machines` port. A Ready provider's machine types are listed, not
  provisioned, and node pools do not name a provider.
- OPEN: a console page. The route is readable through the consoles' forwarding, but no UI document
  shows it. A provider is not in the ESS model, so a page needs a host slot.
