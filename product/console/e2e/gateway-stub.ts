// A recorded model gateway and credential pool for the tests of the model gateway page: loopback
// HTTP servers that answer the way weft-testkit's programs do (product/cloud/crates/weft-testkit/
// src/model_gateway.rs and credential_pool.rs): the gateway `GET /models` with
// `{"models": [{"name", "version", "upstream"}]}`, the pool `GET /views/Members` and
// `GET /views/Sessions` with a JSON list of rows, timestamps in seconds since the epoch. Every
// other request answers 404 `{"error": "not_found"}`. Every request is kept. The rows are
// invented and differ from the fixture rows (ui/fixtures/operator/hosts/ModelGateway.yaml); a
// member names its secret by name, as the pool does, and no value of a secret is in any answer.
// SECRET_VALUES are values a credential environment could hold; a test gives them to the
// console's server and checks the page never shows one.

import { createServer } from 'node:http';
import type { AddressInfo } from 'node:net';

type Row = Record<string, unknown>;

/** 2099-01-01T00:00:00Z and one hour later: resets in the future of every run. */
export const RESET_FIRST = 4070908800;
export const RESET_LATER = 4070912400;

export const GATEWAY_MODELS = {
  models: [
    { name: 'rec-local-chat', version: '3', upstream: 'local' },
    { name: 'rec-hosted-large', version: '7', upstream: 'hosted' },
  ],
};

export const POOL_MEMBERS: Row[] = [
  { member_id: 'rec-member-1', secret: 'REC_CREDENTIAL_ONE', model: 'rec-hosted-large@7', live: 1, cap: 4, remaining: 52000, resets_at: RESET_FIRST },
  { member_id: 'rec-member-2', secret: 'REC_CREDENTIAL_TWO', model: 'rec-hosted-large@7', live: 0, cap: 2, remaining: 0, resets_at: RESET_LATER },
];

export const POOL_SESSIONS: Row[] = [
  { session_id: 'rec-session-bound', model: 'rec-hosted-large@7', member_id: 'rec-member-1', held_until: null, used_at: 1795936000, tokens_spent: null, invocations_spent: null, state: 'Bound' },
  { session_id: 'rec-session-ended', model: 'rec-hosted-large@7', member_id: 'rec-member-1', held_until: null, used_at: 1795930000, tokens_spent: 120, invocations_spent: 1, state: 'Ended' },
  { session_id: 'rec-session-expired', model: 'rec-hosted-large@7', member_id: 'rec-member-2', held_until: null, used_at: 1795920000, tokens_spent: null, invocations_spent: null, state: 'Ended' },
  { session_id: 'rec-session-held', model: 'rec-hosted-large@7', member_id: null, held_until: RESET_LATER, used_at: null, tokens_spent: null, invocations_spent: null, state: 'Held' },
];

/** Values a credential environment could hold for the members' secrets; never in an answer. */
export const SECRET_VALUES: Record<string, string> = {
  REC_CREDENTIAL_ONE: 'rec-secret-value-0001',
  REC_CREDENTIAL_TWO: 'rec-secret-value-0002',
  REC_PROVIDER_KEY: 'rec-secret-value-0003',
};

export interface SeenCall {
  method: string;
  path: string;
}

export interface ServiceStub {
  url: string;
  seen: SeenCall[];
  close: () => Promise<void>;
}

function serve(routes: Record<string, unknown>): Promise<ServiceStub> {
  const seen: SeenCall[] = [];
  const server = createServer((req, res) => {
    const path = new URL(req.url ?? '/', 'http://stub').pathname;
    seen.push({ method: req.method ?? 'GET', path });
    const body = req.method === 'GET' ? routes[path] : undefined;
    if (body === undefined) {
      res.writeHead(404, { 'content-type': 'application/json' }).end(JSON.stringify({ error: 'not_found' }));
      return;
    }
    res.writeHead(200, { 'content-type': 'application/json' }).end(JSON.stringify(body));
  });
  return new Promise((resolve) => {
    server.listen(0, '127.0.0.1', () => {
      const { port } = server.address() as AddressInfo;
      resolve({ url: `http://127.0.0.1:${port}`, seen, close: () => new Promise((r) => server.close(() => r())) });
    });
  });
}

/** The recorded gateway on a free loopback port. */
export const startGatewayStub = (): Promise<ServiceStub> => serve({ '/models': GATEWAY_MODELS });

/** The recorded credential pool on a free loopback port. */
export const startPoolStub = (): Promise<ServiceStub> => serve({ '/views/Members': POOL_MEMBERS, '/views/Sessions': POOL_SESSIONS });
