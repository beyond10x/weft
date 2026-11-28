---
format: aep.planning-md/3
id: story:slot-node-network
kind: story
status: implemented
title: Ports, links, egress, border ingress and unix or FIFO sockets of an architecture run on the node (outline)
relations:
- decomposes: epic:slot-node-daemon
- serves: vision:weft
- depends_on: story:slot-node-process
- depends_on: story:slot-node-host-paths
scope:
- confidence: inferred
  path: product/cloud/crates/weft-agent/src
- confidence: inferred
  path: product/cloud/crates/weft-cloudspec/src
- confidence: inferred
  path: product/cloud/crates/weft-impl/src/behaviours
revision: 7
transitions:
- {from: "draft", to: "proposed", at: "2026-11-28T18:37:06Z", actor: "human:operator", revision: 5, decided_on: {"recorded":{"approval":1}}}
- {from: "proposed", to: "active", at: "2026-11-28T18:37:06Z", actor: "human:operator", revision: 6, decided_on: {"recorded":{"approval":1}}}
- {from: "active", to: "implemented", at: "2026-11-28T20:16:11Z", actor: "human:operator", revision: 7, decided_on: {"recorded":{"test_result":1,"approval":1}}}
---
---
format: aep.planning-md/3
id: story:slot-node-network
kind: story
status: draft
title: Ports, links, egress, border ingress and unix or FIFO sockets of an architecture run on the node
relations:
- decomposes: epic:slot-node-daemon
- serves: vision:weft
- depends_on: story:slot-node-process
- depends_on: story:slot-node-pool-placement
- depends_on: story:slot-node-host-paths
scope:
- confidence: inferred
  path: product/cloud/crates/weft-bin/src
- confidence: inferred
  path: product/cloud/crates/weft-impl/src
- confidence: inferred
  path: product/cloud/crates/weft-platform/src
- confidence: inferred
  path: product/cloud/crates/weft-agent/src
- confidence: inferred
  path: product/cloud/crates/weft-testkit
---
## Epic

Decomposes `epic:slot-node-daemon`, outcome 3 and the third step of its Order (network and
sockets). cloudspec rules this lets cloudspec map in `generate weft` (cloudspec
`8d919bf:crates/cloudspec/src/generate/weft/runs.rs`, rows "an inbound endpoint", "a unix socket
or FIFO port on the host", "an egress destination", "a network path between parts", "an ingress on
the border"), with the items of slot's architecture (`beyond10x/slot`
`docs/design/cloudspec/slot.architecture.yaml`, run 2026-11-28):

- `weft_network_unsupported`, 10:
  - inbound endpoints, 3: `slot-daemon.ports[0]` (`web`, 7411, `bind: loopback`, `protocol:
    http`), `node-daemon.ports[0]` (`ssh`, 22, `bind: all`), `sccache.ports[0]` (`cache`, 4226,
    `bind: loopback`, `protocol: tcp`);
  - egress, 2: `slot-daemon.egress[0]` (`build-node-ssh`, `to: node-daemon`, `link: slot-daemon ->
    node-daemon carries job`), `node-daemon.egress[0]` (`crates.io:443`);
  - links without data, 4: `links[0]` (agent-session → slot-daemon, carries `job`, `to_port:
    jobs`), `links[1]` (operator → slot-daemon, `view`, `http`), `links[2]` (slot-daemon →
    node-daemon, `job`, `ssh`), `links[5]` (slot-daemon → sccache, `compile`, `tcp`);
  - border, 1: `border.slot-daemon`.
- `weft_socket_unsupported`, 2: `slot-daemon.ports[1]` (`jobs`, unix `${runtime_dir}/slot.sock`),
  `slot-daemon.ports[2]` (`jobserver`, fifo `${home}/.local/state/slot/jobserver.fifo`); both
  activation `None` (absent).

12 of 44. The two data links (`links[3]`, `links[4]`) were recorded by `story:slot-node-host-paths`;
this story admits their carrier (outcome 4). `contract port` and `edge endpoint` rows have no item
in slot's architecture and stay refused.

## Dependencies

- `story:slot-node-process` (merged): the process workload and the Workloads port.
- `story:slot-node-pool-placement` (merged): the node an instance runs on.
- `story:slot-node-host-paths` (merged into an integration branch): `${home}` and `${runtime_dir}`
  in socket and FIFO paths are written at instance creation; the links table
  (`weft-impl/src/links.rs`) and `weft.architecture.AddLink`.
- Substrate is not needed. Every process of slot is isolation None and runs through the
  host-process family (`decision-blocker:slot-node-isolation-none-family`, D-S1 = A): it binds its
  own TCP port, makes its own socket and FIFO in the host's namespaces, and reaches the network
  as any host process does.
  - Gap 2 (`story:inbound-endpoint-for-a-confined-exec`, draft; ADR 0057) relays a port into a
    confined run with no network. Not needed here.
  - Gap 3 (local endpoint, substrate `b4d0e89`, bundle `substrate-wire/0.30.0`, ADR 0054) lets a
    confined run call its node agent through a per-run unix socket. slot's `jobs` socket is a
    socket the process serves to its own clients, not a call to the node agent, so gap 3 does not
    fit it. It stays the transport of the confined levels' calls to `weft.node.OpenLocalEndpointSession`.

## Outcome

1. A served TCP port (`port`, `bind: loopback | all`, `protocol`) of a process part is planned on
   its workload (`weft.workloads.Workload.ports`, `ServedPort`). Once the process runs, the node
   reads which addresses the process tree listens on (`/proc/net/tcp` and `tcp6`, state LISTEN,
   socket inodes held by a descriptor of a process of the instance) and reports each planned
   port observed with its address. A port planned `loopback` that the process listens on at a
   non-loopback address is reported with that address (`BindWider`); the process is not stopped.
2. A unix port (`unix: <path>`) and a FIFO port (`fifo: <path>`) with activation `None` are
   planned with their resolved path. The node reports a unix port observed when a listening unix
   socket of the process tree is bound to the path (`/proc/net/unix`, flag `__SO_ACCEPTCON`), and
   a FIFO port observed when the path is a FIFO (`S_ISFIFO`) that a process of the instance holds
   open. `activation: Socket` is refused at apply by name (`SocketActivationUnsupported`, the
   part and the port).
3. Each planned port that is not observed within the instance's startup window is reported with
   its name (`PortNotObserved`); the instance is not Ready until every planned port is observed.
4. A link is admitted at apply when its carrier port is served, and recorded with
   `weft.architecture.AddLink` with that port, its ends added as components where the formation
   has none of that name (as `record_links` does for data links):
   - `to_port: <name>` names a port of the target part; a unix or FIFO port takes no protocol;
   - a protocol link (`http`, `ssh`, `tcp`, ...) is carried by the served TCP port of the
     serving end whose `protocol` equals the link's, or by its only TCP port when one has no
     protocol word;
   - the serving end is the target, except for a data link with `data: pull`, whose serving end
     is the caller (the receiver pulls from it);
   - a link whose carrier port no part serves is refused `422` `{"refusal": "LinkPortNotServed",
     "link", "to_port" | "protocol"}`, and no command runs.
   For slot: `links[0]` → `jobs` (unix), `links[1]` → 7411, `links[2]` → 22, `links[5]` → 4226,
   data `links[3]` (push) → node-daemon 22, data `links[4]` (pull) → node-daemon 22.
5. An egress destination is recorded on its part:
   - `to: <part>` with `link:` is the named link; it is admitted when that link is (outcome 4),
     and an egress whose `link` names no link of the architecture is refused `422`
     `{"refusal": "EgressLinkMissing", "part", "egress"}`;
   - `<host>:<port>` is recorded as `weft.claims.EgressRule {host, port}` with
     `weft.claims.DeclareClaim` (class `egress`, holder the part's component).
   Under isolation None nothing enforces egress: the host network is the process's. The record is
   what a confined level enforces later.
6. Each part of `border` is put on the formation's border with `weft.architecture.AddToBorder`.
   No `Route` is added: slot's architecture names no edge endpoint.

## Data-link transport

weft moves no bytes of a data link. The parts move the data set over the admitted carrier: for
slot, the slot client sends the tree to the node daemon's port 22 and copies the products back.
Reason: slot keeps the safety rules of what may leave the workstation in its own binary (the
never-sync list, credential names, symlinks sent as links; `beyond10x/slot` `AGENTS.md`
§ Boundary); a second mover in weft would send the tree without them. A data link records its
direction (host-paths) and its carrier port (outcome 4).

Options, if weft wants otherwise:

- A (default, this story): the parts move the data; weft admits and records the carrier.
- B: a node-side mover in weft that copies the named data set over the carrier; needs its own
  never-sync rules and credentials on the node, and a second story.

## Domain relations

- `weft.workloads.ServedPort` → `weft.workloads.Workload`, many-to-one, the workload owns it:
  present in the vendored `ess/cloud/5-workloads/workloads.yaml` (`ports`).
- observed port → instance, many-to-one: inferable in weft's own `ess/5-runtime/node.yaml` (a node
  record beside the restart records), with `BindWider` and `PortNotObserved` as its reports.
- link → served port: `weft.architecture.Link` has `protocol` and `port` (an integer); a link to a
  unix or FIFO port has neither. Kept in the hand-written links table with a `to_port` column;
  requires-stakeholder-input from cloudspec for `to_port` and an optional `protocol` on the
  vendored `Link`.
- egress claim → component, many-to-one: `weft.claims.Claim` with holder `component` and
  `egress_allow`, present in the vendored `ess/cloud/5-workloads/claims.yaml`; `DeclareClaim`
  has no behaviour yet, and a `ResourceClass` row `egress` must exist (weft.inventory).
- border → component: `on_border` and `AddToBorder` are present in the vendored
  `ess/cloud/9-composition/architecture.yaml`; `AddToBorder` has no behaviour yet.

## Scope

`product/cloud/crates/weft-bin/src/cloudspec_apply.rs` (ports on the profile, link admission,
egress, border, the refusals), `product/cloud/crates/weft-impl/src/links.rs` (`to_port`, carrier
port), `product/cloud/crates/weft-impl/src/behaviours/` (new `add_to_border.rs`,
`declare_claim.rs`; `add_link.rs`), `product/cloud/crates/weft-platform/src/node.rs` (ports on
`WorkloadSpec`; the observation from `/proc`), `product/cloud/crates/weft-agent/src/follow/`
(observe after the start, report), `ess/5-runtime/node.yaml`, `product/cloud/crates/weft-testkit/`.

## Acceptance

1. Apply: slot's architecture (with the parts other rules still refuse marked `refused`) is
   applied; the formation records 6 links with carrier ports `jobs`, 7411, 22, 4226, 22 (push)
   and 22 (pull), slot-daemon on the border, and node-daemon's egress claim `crates.io:443`. A
   link `to_port: nope` is refused `LinkPortNotServed`; a unix port with `activation: Socket` is
   refused `SocketActivationUnsupported`; an egress whose `link` names no link is refused
   `EgressLinkMissing`; each refusal commits nothing.
2. Observation (weft-platform): in the test's own process, a TCP listener on `127.0.0.1` at a
   free port, a unix listener and a FIFO opened for reading in a temporary directory are each
   reported observed with their address or path; the same TCP port planned `loopback` but bound
   on `0.0.0.0` is reported `BindWider`; a planned path nobody listens on is reported
   `PortNotObserved`.
3. Node: a planned process part with the three ports reaches Running through the stub Workloads
   port, and the control host records the three ports observed on its instance.

## Rules for this work

- Builds and tests through slot (`cargo` through its shim). One integration-test binary per crate.
  No test over 60 s (the runner kills it); the test step within 120 s; a test over 5 s is named
  with its time. A pool job ends within 10 minutes unless it names its time with `slot --timeout`
  (at most 30m).
- The test step makes no network request, makes no machine and starts no `substrate-daemon`:
  listeners bind `127.0.0.1` at port 0 or a temporary directory; the Workloads port is the stub.
- No Python in anything committed.
