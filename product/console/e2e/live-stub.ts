// A recorded control host for the live tests: a loopback HTTP server that answers
// `GET /weft/views/<View>` the way weft's control host does (`{"rows": [...]}`, the response
// schema `<view>.Response` of its OpenAPI document), with the rows below and `{"rows": []}` for
// every other view. A view's query params select rows whose field of that name equals them, as a
// view's filter `param.<name>` does. `GET /weft/providers` answers the rows of PROVIDERS to the
// ClusterOperator and 403 to any other caller, as weft-bin's providers.rs does. Every request is
// kept with its parsed `X-Weft-Caller` header.
// The rows are invented and differ from every fixture row; test/bundles.test.ts holds them to the
// fields of their views.

import { createServer } from 'node:http';
import type { AddressInfo } from 'node:net';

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
    { formation_id: '9e6b1c5d-3f0a-4b78-8dce-4a5b6c7d8e90', scope_id: LIVE_CALLER.scope_id, name: 'live-formation', internal_domain: 'live-formation.weft.internal', quota_slice: [{ resource_class: 'cpu', amount: 4 }], state: 'Active' },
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
];

export interface SeenRequest {
  method: string;
  path: string;
  query: Record<string, string>;
  /** The parsed `X-Weft-Caller` header; undefined when the request had none or it was not JSON. */
  caller?: { actor?: string; caller?: Record<string, unknown> };
}

export interface ControlStub {
  url: string;
  seen: SeenRequest[];
  close: () => Promise<void>;
}

const byLastName = new Map(Object.entries(RECORDED).map(([view, rows]) => [view.split('.').pop()!, rows]));

/** Starts the recorded control host on a free loopback port. */
export function startControlStub(): Promise<ControlStub> {
  const seen: SeenRequest[] = [];
  const server = createServer((req, res) => {
    const url = new URL(req.url ?? '/', 'http://stub');
    const query = Object.fromEntries(url.searchParams);
    let caller: SeenRequest['caller'];
    try { caller = JSON.parse(String(req.headers['x-weft-caller'] ?? '')); } catch { caller = undefined; }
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
    const rows = (byLastName.get(m[1]) ?? []).filter((r) => Object.entries(query).every(([k, v]) => !(k in r) || String(r[k]) === v));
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
