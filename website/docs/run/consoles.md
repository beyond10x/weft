---
title: The consoles
description: The operator console and the account console of weft, specified as ESS UI documents and drawn by weft's own renderer on fixture data.
---

weft has two web consoles, one for the cluster operator and one for a tenant's engineer. Each one is an ESS UI document (`ess-ui/1`)
checked against weft's specification. The same renderer draws both. The renderer and its
components live in [`product/console`](https://github.com/beyond10x/weft/tree/main/product/console).

:::note[Fixture data]
By default the consoles answer every read from fixture files. They can read from a running
control host instead ([Read from a control host](#read-from-a-control-host)). On fixture data a
command you send, such as Drain or Scale, shows what it would send and changes nothing. On a
control host the console sends it, and the control host accepts or refuses it. The names, ids and
hosts in the fixtures are invented.
:::

## Operator console

Actor: `weft.actors.ClusterOperator`, the operator who runs the cloud. Document:
[`product/console/ui/operator.ui.yaml`](https://github.com/beyond10x/weft/blob/main/product/console/ui/operator.ui.yaml).

| Page | Shows | Commands |
|---|---|---|
| Overview | Counts of nodes, node pools, tenants and requests, the clouds with their access mode and control plane, requests that cannot be placed, agent sessions that are not open, preemptions and drains | Create a cloud, then configure its access mode and control plane; scale the control plane, set the cloud policy |
| Nodes, node detail | Every node with its zone, pool, role, isolation facts and state. On one node: its devices, agent sessions, capacity reports, observations, placements, claim bindings and drains | Provision, cordon, uncordon, drain, remove, reset a device, cancel a drain, issue a join token |
| Node pools | Pools with their desired size drawn between the minimum and the maximum, and their scale requests | Create, edit, scale up and down, delete |
| Zones, join tokens, inventory | Zones, nodes waiting to join, resource classes and free devices | Declare and retire a zone, issue a join token, provision a pool node, define and retire a resource class |
| Requests, placements, priority classes | Scheduling requests grouped by state with the scope that asked, gangs, placement decisions and priority classes | Define and retire a priority class |
| Tenants, tenant detail, quotas | Tenants, their account tree, quotas with a usage bar, roles and principals | Create and close a tenant, bind an owner, grant, raise and lower quotas |
| Platform | Runtimes, translators, trust domains and secret backends | Request a key rotation, retire a runtime or a translator |
| Model gateway (a tab of Platform) | How to call the model gateway with curl, its models and their route, a test request per model, the gateway's requests by status, capacity per model, the credential pool's members and sessions, the providers ([The model gateway page](#the-model-gateway-page)) | |

## Account console

Actors: `weft.actors.Deployer` on most pages, and `weft.actors.AccountAdmin` on the formations
list and on usage and cost. A tenant's engineer ships and runs workloads there. Document:
[`product/console/ui/account.ui.yaml`](https://github.com/beyond10x/weft/blob/main/product/console/ui/account.ui.yaml).

| Page | Shows | Commands |
|---|---|---|
| Overview | Formations, instances, managed services, spend by meter, alerts and services with their running replicas | |
| Formations, formation detail | Formations as cards; on one formation its revisions, components, the workloads assigned to it and environments, then its network (links and border routes; no endpoint section until it is decided how weft-edge is reached) and config (configs, mounts) | Create, pin to a cluster (a formation is placed nowhere until it is pinned), retire, commit a revision, remove a component or link |
| Workloads, services, instances | Workloads of the account with their identity, services with a replica bar, instances grouped by state. On one instance: its record, identity documents, log streams with their lines, observations, assignments and exec sessions | Scale a service, retire a workload, pause, resume, snapshot and stop an instance, cancel a job |
| Releases, release detail | Releases of an environment, plans, rollout steps with a ready-replica bar, drift | Apply or discard a plan, roll back |
| Catalog, managed services | Offerings and products as cards; managed service instances with the workload identities bound to them, backups and restores | Provision, back up, restore, deprovision, unbind a service |
| Secrets | Secret references with their path and, under each row, its grants. A secret value is never shown | Create, add a version, grant |
| Usage and cost | Spend by meter for a time window, usage by meter (CSV export), budgets with a spend bar, statements | Set, change and remove a budget |

## Run them locally

The consoles need Node 22 or later and the `ess` CLI on the `PATH`. From the repository root:

```shell-session
$ npm --prefix product/console ci
$ npm --prefix product/console run dev
```

Open `http://127.0.0.1:4416/` and choose a console: `/operator/` or `/account/`. The page
switches between light and dark with the system setting. The account menu at the top right can
fix it to one of them.

Add `?latency=0` before the `#` to answer reads without the simulated
delay. The account console signs in with the roles `deployer` and `account_admin`. Add
`?actor=deployer` to sign in with `deployer` only. The menu and the pages then leave out what that
role is not granted, such as the formations list and "New formation".

To serve a production build instead:

```shell-session
$ npm --prefix product/console run build
$ npm --prefix product/console run preview
```

The build goes to `target/console/dist`. `preview` serves it on port 4417.

## Read from a control host

Set `WEFT_CONTROL_URL` to the base URL of a running control host
([build and run one](control-host-and-node.md)) when you start `dev` or `preview`:

```shell-session
$ WEFT_CONTROL_URL=http://127.0.0.1:7480 npm --prefix product/console run dev
```

The server then forwards every request under `/weft/` to that control host, so the browser calls
only the console's own origin. Each page reads its views with
`GET /weft/views/<View>?<parameters>`. Each request names the page's actor and its caller
attributes in the header `X-Weft-Caller`. Only the control host's test build (feature
`test-callers`) trusts that header. The bar at the top of each page says `Control host` instead of
`Fixture data`.

The caller attributes come from the fixture actor of the console. To read as an actor that exists
on the control host, set `WEFT_CONTROL_CALLER` to a JSON object of its attributes. Without them
the account console reads the fixture actor's scope, which the control host does not know, and
its lists stay empty:

```shell-session
$ WEFT_CONTROL_URL=http://127.0.0.1:7480 \
  WEFT_CONTROL_CALLER='{"principal_id": "<id>", "tenant_id": "<id>", "account_id": "<id>", "scope_id": "<id>"}' \
  npm --prefix product/console run dev
```

In this mode every page reads from the control host, and no read falls back to the fixtures. A
view the control host cannot answer shows the section's error state with the status and the
reason. A control host that cannot be reached shows the same error state. The control host
serves no view for these sections yet, so they show the error state:

- the alerts on the account Overview (`weft.observability.Alerts`);
- the log streams of an instance (`weft.observability.InstanceLogStreams`);
- the deploy gates of an environment (`weft.pipelines.DeployGatesOfEnvironment`).

A command is sent as `POST /weft/commands/<Command>` with its input as the body. It names the
page's actor in `X-Weft-Caller` when that actor is granted the command, otherwise the first held
actor that is. A message shows the outcome the control host answered. After an accepted command
every section of the page reads again. A refusal changes nothing. A command the control host has
no behaviour for answers 501, and the message shows that status and the reason.

The log tail of an instance shows no lines in this mode: the lines come over the exec channel,
which the console does not open.

Without `WEFT_CONTROL_URL`, or with it empty, the consoles read the fixtures. The tests and the
UX loop always run on the fixtures, whatever the shell sets.

## The model gateway page

The operator console's page Model gateway (`/operator/#/model_gateway`, a tab of Platform) shows
the formation `model-gateway-host`: its gateway and its credential pool. It reads three parts:

| Part | Variable | Read |
|---|---|---|
| Gateway | `WEFT_GATEWAY_URL` | `GET /models`, `GET /stats`, `POST /probe` |
| Credential pool | `WEFT_POOL_URL` | `GET /views/Members`, `GET /views/Sessions` |
| Control host | `WEFT_CONTROL_URL` | `GET /weft/providers`, as `weft.actors.ClusterOperator` |

Set the variables when you start `dev` or `preview`. On the local weft
([`tools/local-weft.sh`](https://github.com/beyond10x/weft/blob/main/tools/local-weft.sh)
`status` prints them):

```shell-session
$ WEFT_CONTROL_URL=http://127.0.0.1:7480 \
  WEFT_GATEWAY_URL=http://127.0.0.1:8400 \
  WEFT_POOL_URL=http://127.0.0.1:8401 \
  npm --prefix product/console run dev
```

The console's server forwards `/gateway/` and `/pool/` to those addresses, without the prefix. It
forwards `GET` and `HEAD`, and one `POST`: to `/gateway/probe`, the gateway's probe. It answers
`405` to any other method or path and sends nothing on. The console never changes the pool and
invokes a model only through the probe. The page shows:

- the gateway's address, and one curl request each for a local and a remote model, ready to
  copy;
- the models of `GET /models` and the route of each: the local runtime, or the provider through
  the pool. The gateway names it in the field `upstream` (`local` or `hosted`). Each model has
  the action "Send test request": it posts `{"model", "version"}` to the gateway's `/probe`, which
  sends one fixed short input through the model's route. The answer shows beside the button: the
  status, the route, the member (hosted) and the duration, or the refusal;
- the requests, from the gateway's `GET /stats`: the requests in flight and queued (always 0,
  because the gateway has no queue), the requests, each status class and the timeouts, the time
  to first byte and the duration p50 and p95, the latency p99 and the first token latency p99
  (the model_endpoint KPIs of cloudspec 7cc0c24), the counts per minute, route and status class
  (success, client error, throttled, server error) over the last 15 minutes, and the last
  requests with their time, route, member, model, status, attempts and duration. The section
  reads the counters again after each probe and on "Refresh". The fields are described in
  [Probe the gateway](control-host-and-node.md#probe-the-gateway);
- the capacity per model, computed from the members: free sessions (cap less live), remaining
  tokens and the next reset;
- the members, each with its secret by name and never a value, and the provider that contributed
  it (`provider_id`; `—` for none). A member with no tokens left shows "Exhausted until" its reset
  time;
- the sessions, ended and expired ones included. The pool ends an idle session without recording
  tokens, so the page shows an ended session without tokens as expired;
- the providers, with their state, reason, contributions and what they list.

A part without an address shows "Not configured". A part that does not answer shows its address
as unreachable. The other parts still show. In fixture mode the page reads
`product/console/ui/fixtures/operator/hosts/ModelGateway.yaml`.

## How the consoles are built

### The documents

`ess ui check --model ess` checks each document: every view, command and event it names exists in
the specification, and each page's actor is granted every command the page sends. A part that
ESS UI cannot express is a host slot. Examples are the usage bars and the log tail. Each slot
declares its host component and the reason it exists.

### The renderer

It is React and TypeScript, built with Vite, and it does not use the renderer that ESS ships. At
build time it parses both documents and reads the fixtures they name. It also takes from the
compiled specification the enum variants for choices and the command inputs for forms.

It draws each section kind with its own components: collection, record, metric, chart, filter bar
and form. The two apps share the renderer and the component library. Each has its own accent
color from its document's tokens.

### The signed-in actor

Its roles name actors of the specification. A page shows when the actor holds the page's actor,
and an action shows when its command is granted. An input the caller owns, such as `account_id`
or `scope_id`, is always the actor's own.

The account console binds `scope_id` to the scope the actor's account opened, in each read the
specification can scope. The reads it cannot scope yet are listed in
`product/console/test/unscoped-reads.txt`, and that list may only shrink.

### The checks

`task check` runs `tools/check.d/40-console.sh`. That script checks both documents and their host
components, then runs the type check and the unit tests, builds once, and runs Playwright.

Playwright loads every page of both apps. It fails on any axe violation (WCAG 2.1 A and AA) and on
horizontal overflow at 390 px wide. At 1280 px it fails on content that is cut off, and on a table
that scrolls sideways without a shadow on the hidden side or without keyboard focus.

For the control host mode, Playwright starts `preview` against a recorded control host on
loopback (`product/console/e2e/live-stub.ts`). It checks that the Overview, Nodes, node detail,
Formations and Workloads pages show that control host's rows and not the fixture rows, and that
each request names the page's actor. On a formation's pages it checks the workloads, links and
border routes, and that Remove on a link or a component sends the command and the row is gone
afterwards, while a component a link still names is refused and stays. It also checks that a control host that cannot be reached
shows the error state.

For the model gateway page, Playwright starts `preview` against a recorded gateway and pool
(`product/console/e2e/gateway-stub.ts`) and the recorded control host. It checks both curl
requests, the route of each model, an exhausted member with its reset time, an expired session,
a provider with `secret-missing`, and that no value of a secret is in the page. A second
`preview` points the pool at a port nothing listens on. The page shows the pool's address as
unreachable and the other parts. A third test clicks "Send test request" for both models and
checks the recorded answer's status, route and member, the Requests section, and that the
console's server answers `405` to a `POST` to any other path of the gateway or the pool.
