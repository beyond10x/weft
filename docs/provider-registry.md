# Provider registry

Design of `story:provider-registry-runpod`. The owner said yes to this architecture change on
2026-11-29 ("sure runpod!"). It changes `docs/domain-sketch.md:17`, which said "GPU cloud: run open
models on our own GPUs; no Runpod". That line now says that providers such as Runpod contribute
machines and offerings and are registered through config.

## What a provider is

A provider is an outside service that contributes capacity to weft:

- `machines`: instance types with their devices (kind, count, memory), for node pools;
- `offerings`: hosted endpoints of a contract, `model_endpoint` first;
- or both.

The words follow cloudspec's draft story `providers-contribute` (its PR #49 line): a name, what it
contributes, a secret reference (never a value) and a state.

## Where it lives

- `product/cloud/crates/weft-platform/src/providers.rs`: the registry, its states, the config
  parser, the `SecretSource` trait and the `Adapter` trait.
- `product/cloud/crates/weft-platform/src/providers/http.rs`: the `HttpClient` trait every adapter
  calls through, and `PlainHttp`, the one client of this build.
- `product/cloud/crates/weft-platform/src/providers/runpod.rs`: the Runpod adapter.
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
| `adapter` | yes | The code that calls it. Only `runpod` exists. |
| `contributes` | yes | `machines`, `offerings` or both. Not empty, no repeats. |
| `secret` | yes | The name of the provider's secret in the secret source. Never a value. |
| `settings` | no | The adapter's own settings. Runpod has one: `base_url`, default `https://api.runpod.io/graphql`. |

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
| Failing | `unreachable` | No connection, or it broke before the answer. |
| Failing | `transport-unsupported` | The address uses a scheme this build's client does not speak (`https`). |
| Failing | `unexpected-answer` | Any other status, or a body the adapter does not read. |
| Failing | `invalid-config` | A config made without the parser names no adapter or settings it can use. Never called. |
| Retired | `removed-from-config` | No longer in the file. Not called again, still listed. |

A provider whose entry changes, and a Retired one named again, start over as Registered,
`unchecked`. A provider is checked when the control host starts listening and whenever the file
changes. Nothing checks it on a timer.

## Secrets

No secret store is decided. `SecretSource` resolves a secret by its name. The control host's source
is `NoSecretStore`, which resolves every name as missing, so every provider stays Registered with
`secret-missing` and none is called. Tests use an in-memory source.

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

## Route

`GET /weft/providers` answers `{"rows": [...]}`, one row per provider:

```json
{"name": "runpod", "adapter": "runpod", "contributes": ["machines", "offerings"],
 "secret": "runpod-api-key", "state": "Registered", "reason": "secret-missing",
 "machines": [], "offerings": []}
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
- OPEN: which secret store holds a provider's key. Until it is decided, nothing resolves.
- OPEN: a TLS client. `PlainHttp` speaks `http://` only, so Runpod at its own `https://` address
  would read Failing, `transport-unsupported`, even with a resolved secret. That cannot happen on a
  control host today.
- OPEN: whether Runpod's GraphQL API takes the key as a bearer header for these queries. Runpod
  documents the `api_key` query parameter, which would put the key into URLs. Verify this with a
  real key before Ready is relied on.
- OPEN: a check on a timer, so that a Failing provider recovers without a file change.
- OPEN: weft serves no `machines` port. A Ready provider's machine types are listed, not
  provisioned, and node pools do not name a provider.
- OPEN: a console page. The route is readable through the consoles' forwarding, but no UI document
  shows it. A provider is not in the ESS model, so a page needs a host slot.
