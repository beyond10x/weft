# Built-in services

weft comes with services of its own. Each serves one of cloudspec's runtime ports
(`crates/cloudspec/format/ports.yaml`), and those under `managed-services` (C8) each play one
contract of cloudspec. A deployment binding names which built-in plays a contract, as it names
any other engine, by the name in the `engine` column (`needs.<contract>.<name>.engine` in
the binding). The console lists the built-ins as the platform's services, and later the
same list is what weft offers tenants as managed services.

cloudspec keeps `targets.weft.serves` in `ports.yaml` in line with this file. The `state`
column is the source: `built` means a program or adapter in this repository serves it on `main`,
`in progress` means a story is active, and `planned` means weft is to serve it and no story has
started; the story column names the story once one exists.

## The list

| name | engine | port | contract (managed-services) | state | where | story |
|---|---|---|---|---|---|---|
| credential-pool | `weft.credential-pool` | managed-services (C8) | `credential_pool/1` | built | program `credential-pool`, crate `weft-testkit` (`src/credential_pool.rs`); domain `cloud.credentials` in memory | `story:model-gateway-host-programs` |
| model-gateway | `weft.model-gateway` | managed-services (C8) | `model_endpoint/1` | built | program `model-gateway`, crate `weft-testkit` (`src/model_gateway.rs`); routes to a local model runtime or to a hosted provider through the pool | `story:model-gateway-host-programs` |
| secret-store, local | `weft.secret-store` | secret-store (C6) | none | built | `ClusterStore`, an encrypted file in the control host's state directory; `put`, `get` for a delivery, `disable`, `probe`; an operator enters a value with `weft secret set`; signing keys not yet | `story:ports-cloud-secret-store-local` |
| providers | `weft.providers` | machines (C1), managed-services (C8) offerings | `model_endpoint/1` (offerings) | built | the provider registry, `docs/provider-registry.md`: `runpod` contributes machines and offerings, `claude` contributes `credentials` (pool members) and `offerings`; each refused `secret-missing` until the secret store holds its secret; an `https://` provider needs the TLS client, in progress | `story:provider-registry-runpod`, `story:provider-claude-adapter`, `story:provider-https-client` |
| build-pool | `weft.build-pool` | managed-services (C8) | `build_pool/1` | planned | jobs admitted in arrival order, a large job holds back the head, each job has a time limit (cloudspec's `cloud.builds`) | none yet |
| source-repository | `weft.source-repository` | managed-services (C8) | `source_repository/1` | planned | repositories hosted by the platform | none yet |
| change-review | `weft.change-review` | managed-services (C8) | `change_review/1` | planned | changes proposed against a source repository and reviewed before they land | none yet |
| mirror | `weft.mirror` | managed-services (C8) | `mirror/1` | planned | one batched push a day of a source repository to an outside forge | none yet |

The runtime ports weft serves itself, not as a built-in service: `exec`, `node-facts`,
`workloads`, `endpoints`, `devices`, `edge` and `network`. cloudspec's `targets.weft.serves` at
7cc0c24 lists these, `machines`, `managed-services`, which the built-ins above play, and
`secret-store`, the control host's backend `ClusterStore` (`--secret-store`).

## Notes

- credential-pool and model-gateway are minimal programs. They live in the test kit today because
  the local run of `model-gateway-host` needed them first. They keep their state in memory, so a
  restart of the part loses members and sessions.
- The gateway's local model runtime (Ollama, the part `local-models`) is not a built-in service.
  The binding names its program, and weft starts it like any other host process.
- The stub provider `model-provider-stub` is a test double, not a service.
- A secret value reaches a process only through the secret store or an environment file that weft
  writes for that start, never as a literal in a binding or a submission.
