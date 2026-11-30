// A recorded control host for the live tests: a loopback HTTP server that answers
// `GET /weft/views/<View>` the way weft's control host does (`{"rows": [...]}`, the response
// schema `<view>.Response` of its OpenAPI document), with the rows below and `{"rows": []}` for
// every other view. A view's query params select rows whose field of that name equals them, as a
// view's filter `param.<name>` does. `GET /weft/providers` answers the rows of PROVIDERS to the
// ClusterOperator and 403 to any other caller, as weft-bin's providers.rs does. Every request is
// kept with its parsed `X-Weft-Caller` header. `POST /weft/providers/<name>/start` answers
// PRESET_STARTED for a preset the provider offers (story runpod-model-presets). `POST /weft/commands/RemoveLink` and
// `RemoveComponent` remove a row of the stub's own copy (COMMANDS below).
// The rows are invented and differ from every fixture row; test/bundles.test.ts holds them to the
// fields of their views.

import { createServer } from 'node:http';
import type { AddressInfo } from 'node:net';
import type { ServerResponse } from 'node:http';

type Row = Record<string, unknown>;

/** The caller attributes the live console signs in with (`WEFT_CONTROL_CALLER`). */
export const LIVE_CALLER = {
  principal_id: '0b7e2f6a-4c1d-4e8f-9a3b-5d6c7e8f9a01',
  tenant_id: '1c8f3a7b-5d2e-4f90-8b4c-6e7d8f9a0b12',
  account_id: '2d9a4b8c-6e3f-4a01-9c5d-7f8e9a0b1c23',
  scope_id: '3e0b5c9d-7f4a-4b12-8d6e-8a9f0b1c2d34',
};

export const LIVE_NODE = '4f1c6d0e-8a5b-4c23-9e7f-9b0a1c2d3e45';
const LIVE_NODE_B = '5a2d7e1f-9b6c-4d34-8f8a-0c1b2d3e4f56';
const LIVE_POOL = '6b3e8f2a-0c7d-4e45-9a9b-1d2c3e4f5a67';
const LIVE_CLOUD = '7c4f9a3b-1d8e-4f56-8bac-2e3d4f5a6b78';
export const LIVE_FORMATION = '9e6b1c5d-3f0a-4b78-8dce-4a5b6c7d8e90';
const LIVE_WEB = 'a0c3e5f7-1b2d-4e6f-8a9b-0c1d2e3f4a12';
const LIVE_STORE = 'b1d4f6a8-2c3e-4f70-9bac-1d2e3f4a5b23';
/** A component no link names: RemoveComponent removes it. */
export const LIVE_SPARE = 'c2e5a7b9-3d4f-4a81-8cbd-2e3f4a5b6c34';
export const LIVE_LINK = 'c7f2a9e1-5b3d-4c68-9a0e-6d7e8f9a0b45';
const facts = { kvm_present: true, cgroups_delegated: true, egress_denied: true, gpu_passthrough: true, levels: ['ProcessSandbox', 'Container'] };

export const RECORDED: Record<string, Row[]> = {
  'weft.infrastructure.Nodes': [
    { node_id: LIVE_NODE, cloud_id: LIVE_CLOUD, name: 'live-node-a', zone: 'live-zone', node_pool_id: LIVE_POOL, role: 'Worker', join_token_expires_at: '2026-11-29T10:00:00Z', join_token_used: true, isolation_facts: facts, observed_at: '2026-11-29T09:00:00Z', state: 'Ready' },
    { node_id: LIVE_NODE_B, cloud_id: LIVE_CLOUD, name: 'live-node-b', zone: 'live-zone', node_pool_id: LIVE_POOL, role: 'Worker', join_token_expires_at: '2026-11-29T10:00:00Z', join_token_used: true, isolation_facts: facts, observed_at: '2026-11-29T09:00:05Z', state: 'Cordoned' },
  ],
  'weft.infrastructure.NodePools': [
    { node_pool_id: LIVE_POOL, cloud_id: LIVE_CLOUD, name: 'live-pool', zones: ['live-zone'], autoscaled: false, instance_families: [], arch: 'Amd64', limits: null, taints: [], machine_type: 'live-16x64', image: 'live-image-1', min_size: 1, max_size: 4, desired_size: 2, machine_failure: null, state: 'Active' },
  ],
  'weft.inventory.NodeDevices': [
    { device_id: '8d5a0b4c-2e9f-4a67-9cbd-3f4a5b6c7d89', node_id: LIVE_NODE, class_name: 'gpu-live', hardware_id: 'pci-live:01:00.0', vendor: 'vendor-live', model: 'accel-live', memory_bytes: 25769803776, driver_version: '1.0', parent_device_id: null, interconnect_id: null, state: 'Free' },
  ],
  'weft.architecture.Formations': [
    { formation_id: LIVE_FORMATION, scope_id: LIVE_CALLER.scope_id, name: 'live-formation', internal_domain: 'live-formation.weft.internal', quota_slice: [{ resource_class: 'cpu', amount: 4 }], state: 'Active' },
  ],
  'weft.architecture.FormationComponents': [
    { component_id: LIVE_WEB, formation_id: LIVE_FORMATION, name: 'live-web', internal_name: 'live-web.live-formation.weft.internal', on_border: true },
    { component_id: LIVE_STORE, formation_id: LIVE_FORMATION, name: 'live-store', internal_name: 'live-store.live-formation.weft.internal', on_border: false },
    { component_id: LIVE_SPARE, formation_id: LIVE_FORMATION, name: 'live-spare', internal_name: 'live-spare.live-formation.weft.internal', on_border: false },
  ],
  'weft.architecture.FormationLinks': [
    { link_id: LIVE_LINK, formation_id: LIVE_FORMATION, caller_component_id: LIVE_WEB, caller_name: 'live-web', target_component_id: LIVE_STORE, target_name: 'live-store', protocol: 'Tcp', port: 5432, to_port: null, from_port: null },
  ],
  'weft.architecture.FormationBorder': [
    { route_id: 'd3a8b4c2-6e1f-4a90-8bcd-7e8f9a0b1c56', formation_id: LIVE_FORMATION, endpoint_id: 'e4b9c5d3-7f2a-4b01-9cde-8f9a0b1c2d67', host: 'live.example.test', path: '/live', component_id: LIVE_WEB, component_name: 'live-web', port: 8000 },
  ],
  'weft.architecture.FormationWorkloads': [
    { component_workload_id: 'f5c0d6e4-8a3b-4c12-8def-9a0b1c2d3e78', formation_id: LIVE_FORMATION, formation_revision_id: '06d1e7f5-9b4c-4d23-9ef0-0b1c2d3e4f89', environment_id: '17e2f806-0c5d-4e34-8f01-1c2d3e4f5a90', component_id: LIVE_WEB, component: 'live-web', workload_id: 'af7c2d6e-4a1b-4c89-9edf-5b6c7d8e9fa1' },
  ],
  'weft.workloads.WorkloadList': [
    { workload_id: 'af7c2d6e-4a1b-4c89-9edf-5b6c7d8e9fa1', scope_id: LIVE_CALLER.scope_id, identity: 'live-formation/production/live-web', component: 'live-web', package_kind: 'Image', shape: 'Service', isolation: 'Container', state: 'Defined' },
  ],
};

/**
 * The rows of `GET /weft/providers` (weft-platform's ProviderStatus::to_json): one provider whose
 * secret does not resolve, one Ready with an offering. A secret by name only.
 */
export const PROVIDERS: Row[] = [
  { name: 'rec-gpu-cloud', adapter: 'runpod', contributes: ['machines', 'offerings'], secret: 'REC_PROVIDER_KEY', state: 'Registered', reason: 'secret-missing', machines: [], offerings: [] },
  { name: 'rec-ready-cloud', adapter: 'runpod', contributes: ['offerings'], secret: 'REC_PROVIDER_KEY_READY', state: 'Ready', reason: null, machines: [], offerings: [{ contract: 'model_endpoint', id: 'rec-offering-1', name: 'rec-offering' }] },
  {
    name: 'rec-preset-cloud', adapter: 'runpod', contributes: ['machines', 'offerings'], secret: 'REC_PROVIDER_KEY_PRESETS', state: 'Ready', reason: null,
    machines: [{ id: 'rec-gpu-48', name: 'REC 48', device_kind: 'rec-gpu-48', count: null, memory_gb: 48 }],
    offerings: [
      { contract: 'model_endpoint', id: 'rec-preset-a', name: 'rec-chat@fp8', price: { model: 'Rec/Chat-FP8', machine: 'rec-gpu-48', per_hr_usd: 0.59, ceiling_per_hr_usd: 2 } },
      { contract: 'model_endpoint', id: 'rec-preset-b', name: 'rec-large@fp8', price: { model: 'Rec/Large-FP8', machine: null, per_hr_usd: null, ceiling_per_hr_usd: 2 } },
    ],
  },
];

/** The answer of `POST /weft/providers/rec-preset-cloud/start` for `rec-preset-a` (weft-bin's providers.rs). */
export const PRESET_STARTED = { provider: 'rec-preset-cloud', preset: 'rec-preset-a', model: 'rec-chat@fp8', pod: 'rec-pod-7', gpu: 'rec-gpu-48', per_hr_usd: 0.59, cost_per_hr_usd: 0.59, url: 'https://rec-pod-7-8000.proxy.runpod.net', pods_entry: { id: 'rec-pod-7', model: 'rec-chat@fp8' }, written: true };

export interface SeenRequest {
  method: string;
  path: string;
  query: Record<string, string>;
  /** The parsed `X-Weft-Caller` header; undefined when the request had none or it was not JSON. */
  caller?: { actor?: string; caller?: Record<string, unknown> };
  /** The parsed JSON body of a command; undefined for a read. */
  body?: Record<string, unknown>;
}

export interface ControlStub {
  url: string;
  seen: SeenRequest[];
  close: () => Promise<void>;
}

/**
 * The commands the stub answers, by short name: each removes the row of `view` whose `key` the
 * input names and answers as weft's control host does (`weft.architecture.RemoveLink` and
 * `RemoveComponent` in ess/cloud/9-composition/architecture.yaml): 202 with the outcome `removed`
 * and its event, 404 `unknown-<x>` for an id no row has, and for a component a link names at
 * either end 409 `linked` or `linked-as-target`.
 */
const COMMANDS: Record<string, { view: string; key: string; event: string; unknown: string; error: string }> = {
  RemoveLink: { view: 'weft.architecture.FormationLinks', key: 'link_id', event: 'weft.architecture.LinkRemoved', unknown: 'unknown-link', error: 'weft.architecture.NoSuchLink' },
  RemoveComponent: { view: 'weft.architecture.FormationComponents', key: 'component_id', event: 'weft.architecture.ComponentRemoved', unknown: 'unknown-component', error: 'weft.architecture.NoSuchComponent' },
};

function answer(res: ServerResponse, status: number, body: unknown) {
  res.writeHead(status, { 'content-type': 'application/json' }).end(JSON.stringify(body));
}

/** Starts the recorded control host on a free loopback port, with rows of its own: a command changes only this stub's rows. */
export function startControlStub(): Promise<ControlStub> {
  const seen: SeenRequest[] = [];
  const held: Record<string, Row[]> = structuredClone(RECORDED);
  const byLastName = (last: string) => Object.entries(held).find(([view]) => view.split('.').pop() === last)?.[1];
  const server = createServer((req, res) => {
    const url = new URL(req.url ?? '/', 'http://stub');
    const query = Object.fromEntries(url.searchParams);
    let caller: SeenRequest['caller'];
    try { caller = JSON.parse(String(req.headers['x-weft-caller'] ?? '')); } catch { caller = undefined; }
    const preset = /^\/weft\/providers\/([^/]+)\/start$/.exec(url.pathname);
    if (req.method === 'POST' && preset) {
      // As weft-bin's providers.rs: the ClusterOperator only; a preset the provider offers starts (201), any other is 404.
      let text = '';
      req.on('data', (d) => { text += String(d); });
      req.on('end', () => {
        let body: Record<string, unknown> | undefined;
        try { body = JSON.parse(text); } catch { body = undefined; }
        seen.push({ method: 'POST', path: url.pathname, query, caller, body });
        if (caller?.actor !== 'weft.actors.ClusterOperator') { answer(res, 403, { refused: 'not granted: only weft.actors.ClusterOperator starts a preset' }); return; }
        const offered = PROVIDERS.find((p) => p.name === preset[1])?.offerings as Row[] | undefined;
        if (!offered?.some((o) => o.id === body?.preset && o.price)) { answer(res, 404, { refused: `${preset[1]} offers no preset of that id`, reason: 'preset-not-offered' }); return; }
        answer(res, 201, PRESET_STARTED);
      });
      return;
    }
    const command = /^\/weft\/commands\/([A-Za-z]+)$/.exec(url.pathname);
    if (req.method === 'POST' && command) {
      let text = '';
      req.on('data', (d) => { text += String(d); });
      req.on('end', () => {
        let body: Record<string, unknown> | undefined;
        try { body = JSON.parse(text); } catch { body = undefined; }
        seen.push({ method: 'POST', path: url.pathname, query, caller, body });
        const spec = COMMANDS[command[1]];
        if (!spec || !body) { answer(res, 404, { refusal: `no command ${command[1]} on the recorded control host` }); return; }
        const rows = held[spec.view];
        const id = String(body[spec.key] ?? '');
        const at = rows.findIndex((r) => r[spec.key] === id);
        if (at < 0) { answer(res, 404, { outcome: spec.unknown, published: [], error: spec.error }); return; }
        if (spec.key === 'component_id') {
          const links = held['weft.architecture.FormationLinks'];
          const inUse = links.some((l) => l.caller_component_id === id) ? 'linked' : links.some((l) => l.target_component_id === id) ? 'linked-as-target' : undefined;
          if (inUse) { answer(res, 409, { outcome: inUse, published: [], error: 'weft.architecture.ComponentInUse' }); return; }
        }
        rows.splice(at, 1);
        answer(res, 202, { outcome: 'removed', published: [{ event: spec.event, payload: { [spec.key]: id, formation_id: body.formation_id } }] });
      });
      return;
    }
    seen.push({ method: req.method ?? 'GET', path: url.pathname, query, caller });
    if (req.method === 'GET' && url.pathname === '/weft/providers') {
      // As weft-bin's providers.rs: the ClusterOperator only, else 403.
      if (caller?.actor !== 'weft.actors.ClusterOperator') {
        res.writeHead(403, { 'content-type': 'application/json' }).end(JSON.stringify({ refusal: 'not granted: only weft.actors.ClusterOperator reads /weft/providers' }));
        return;
      }
      res.writeHead(200, { 'content-type': 'application/json' }).end(JSON.stringify({ rows: PROVIDERS }));
      return;
    }
    const m = /^\/weft\/views\/([A-Za-z]+)$/.exec(url.pathname);
    if (req.method !== 'GET' || !m) {
      res.writeHead(404, { 'content-type': 'text/plain' }).end('no such route');
      return;
    }
    const rows = (byLastName(m[1]) ?? []).filter((r) => Object.entries(query).every(([k, v]) => !(k in r) || String(r[k]) === v));
    res.writeHead(200, { 'content-type': 'application/json' }).end(JSON.stringify({ rows }));
  });
  return new Promise((resolve) => {
    server.listen(0, '127.0.0.1', () => {
      const { port } = server.address() as AddressInfo;
      resolve({ url: `http://127.0.0.1:${port}`, seen, close: () => new Promise((r) => server.close(() => r())) });
    });
  });
}

/** A loopback port nothing listens on: bound once, then closed. */
export function closedPort(): Promise<number> {
  return new Promise((resolve) => {
    const s = createServer();
    s.listen(0, '127.0.0.1', () => {
      const { port } = s.address() as AddressInfo;
      s.close(() => resolve(port));
    });
  });
}
