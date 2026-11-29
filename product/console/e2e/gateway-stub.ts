// A recorded model gateway and credential pool for the tests of the model gateway page: loopback
// HTTP servers that answer the way weft-testkit's programs do (product/cloud/crates/weft-testkit/
// src/model_gateway.rs and credential_pool.rs): the gateway `GET /models` with
// `{"models": [{"name", "version", "upstream"}]}`, the pool `GET /views/Members`,
// `GET /views/Sessions` and `GET /views/Capacity` with a JSON list of rows, timestamps in seconds
// since the epoch; an older pool answers no `Capacity` (startOlderPoolStub). The gateway answers
// `GET /stats` with its recorded counters and `POST /probe` with the recorded probe of the model
// its body names (story gateway-probe-and-counters), `404` with `model_unknown` for any other
// model. Every other request answers 404 `{"error": "not_found"}`. Every request is kept, a POST
// with its body. The rows are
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

/** 2026-11-29T08:00:00Z: the newest minute of the recorded counters. */
export const STATS_MINUTE = 1795939200;

const counts = (success = 0, client_error = 0, throttled = 0, server_error = 0) => ({ success, client_error, throttled, server_error });

/**
 * The gateway's `GET /stats` (model_gateway.rs, `Stats::snapshot`; the counts and times named by the
 * model_endpoint KPIs of cloudspec 7cc0c24): 15 minutes, oldest first, the newest with 2 hosted
 * success, 1 hosted throttled and 1 local success, three minutes before it one hosted server error
 * (a timeout); one request in flight; no streaming request; the last requests newest first.
 */
export const GATEWAY_STATS = {
  window_minutes: 15,
  per_minute: Array.from({ length: 15 }, (_, i) => ({
    minute: STATS_MINUTE - (14 - i) * 60,
    local: i === 14 ? counts(1) : counts(),
    hosted: i === 14 ? counts(2, 0, 1) : i === 11 ? counts(0, 0, 0, 1) : counts(),
    none: counts(),
  })),
  by_route: { local: counts(1), hosted: counts(2, 0, 1, 1), none: counts() },
  requests: 5,
  success: 3,
  client_error: 0,
  throttled: 1,
  server_error: 1,
  timeouts: 1,
  in_flight: 1,
  queued: 0,
  time_to_first_byte_p50: 412,
  time_to_first_byte_p95: 1830,
  duration_p50: 412,
  duration_p95: 30000,
  latency_p99: 30000,
  first_token_latency_p99: null,
  recent: [
    { at: STATS_MINUTE + 42, route: 'hosted', member: 'rec-member-9', model: 'rec-hosted-large@7', status: 429, attempts: 1, duration_ms: 95 },
    { at: STATS_MINUTE + 31, route: 'local', member: null, model: 'rec-local-chat@3', status: 200, attempts: 1, duration_ms: 1830 },
    { at: STATS_MINUTE + 20, route: 'hosted', member: 'rec-member-9', model: 'rec-hosted-large@7', status: 200, attempts: 2, duration_ms: 412 },
    { at: STATS_MINUTE + 5, route: 'hosted', member: 'rec-member-9', model: 'rec-hosted-large@7', status: 200, attempts: 1, duration_ms: 380 },
    { at: STATS_MINUTE - 170, route: 'hosted', member: 'rec-member-9', model: 'rec-hosted-large@7', status: 504, attempts: 1, duration_ms: 30000 },
  ],
};

/** The gateway's answers to `POST /probe`, per `<name>@<version>`. */
export const GATEWAY_PROBES: Record<string, Row & { status: number }> = {
  'rec-hosted-large@7': { model: 'rec-hosted-large@7', route: 'hosted', status: 200, ttfb_ms: 388, member: 'rec-member-9', attempts: 1, duration_ms: 389, input_tokens: 24, output_tokens: 29 },
  'rec-local-chat@3': { model: 'rec-local-chat@3', route: 'local', status: 200, ttfb_ms: 1204, attempts: 1, duration_ms: 1205, input_tokens: 24, output_tokens: 3 },
};

/** Members as the pool answers since cloudspec a910c53: with state, rejected_reason, rejected_at; provider_id since story provider-members-in-pool (rec-member-3 from a pool before it). */
export const POOL_MEMBERS: Row[] = [
  { member_id: 'rec-member-1', secret: 'REC_CREDENTIAL_ONE', model: 'rec-hosted-large@7', state: 'Active', live: 1, cap: 4, remaining: 52000, resets_at: RESET_FIRST, rejected_reason: null, rejected_at: null, provider_id: 'rec-provider' },
  { member_id: 'rec-member-2', secret: 'REC_CREDENTIAL_TWO', model: 'rec-hosted-large@7', state: 'Active', live: 0, cap: 2, remaining: 0, resets_at: RESET_LATER, rejected_reason: null, rejected_at: null, provider_id: null },
  { member_id: 'rec-member-3', secret: 'REC_CREDENTIAL_THREE', model: 'rec-hosted-large@7', state: 'Rejected', live: 0, cap: 8, remaining: 90000, resets_at: RESET_FIRST, rejected_reason: 'unauthorized', rejected_at: 1795935000 },
];

export const POOL_SESSIONS: Row[] = [
  { session_id: 'rec-session-bound', model: 'rec-hosted-large@7', member_id: 'rec-member-1', held_until: null, used_at: 1795936000, tokens_spent: null, invocations_spent: null, ended_reason: null, state: 'Bound' },
  { session_id: 'rec-session-ended', model: 'rec-hosted-large@7', member_id: 'rec-member-1', held_until: null, used_at: 1795930000, tokens_spent: 120, invocations_spent: 1, ended_reason: 'ended', state: 'Ended' },
  { session_id: 'rec-session-expired', model: 'rec-hosted-large@7', member_id: 'rec-member-2', held_until: null, used_at: 1795920000, tokens_spent: null, invocations_spent: null, ended_reason: 'expired', state: 'Ended' },
  { session_id: 'rec-session-held', model: 'rec-hosted-large@7', member_id: null, held_until: RESET_LATER, used_at: null, tokens_spent: null, invocations_spent: null, ended_reason: null, state: 'Held' },
  { session_id: 'rec-session-rejected', model: 'rec-hosted-large@7', member_id: 'rec-member-3', held_until: null, used_at: 1795934000, tokens_spent: 0, invocations_spent: 0, ended_reason: 'credential_rejected', state: 'Ended' },
];

/**
 * The pool's view Capacity over the Active members (rec-member-3 is Rejected and counts in no
 * row). Its `remaining` differs from the sum a page would compute from Members (52,000), so a
 * test tells the view's row from a computed one.
 */
export const POOL_CAPACITY: Row[] = [
  { model: 'rec-hosted-large@7', members_active: 2, live: 1, cap: 6, free: 5, remaining: 51000, next_reset: RESET_LATER },
];

/** The members of an older pool, before cloudspec a910c53: no state, no rejection. */
export const OLDER_POOL_MEMBERS: Row[] = [
  { member_id: 'rec-member-1', secret: 'REC_CREDENTIAL_ONE', model: 'rec-hosted-large@7', live: 1, cap: 4, remaining: 52000, resets_at: RESET_FIRST },
  { member_id: 'rec-member-2', secret: 'REC_CREDENTIAL_TWO', model: 'rec-hosted-large@7', live: 0, cap: 2, remaining: 0, resets_at: RESET_LATER },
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
  /** The body of a request that is not a GET. */
  body?: string;
}

export interface ServiceStub {
  url: string;
  seen: SeenCall[];
  close: () => Promise<void>;
}

type Post = (body: string) => { status: number; body: unknown };

/** The gateway's `POST /probe`: the recorded probe of the model, else `404` `model_unknown`. */
const probe: Post = (text) => {
  let input: { model?: unknown; version?: unknown } = {};
  try {
    input = JSON.parse(text);
  } catch {
    return { status: 400, body: { error: 'bad_request' } };
  }
  if (typeof input.model !== 'string' || typeof input.version !== 'string') return { status: 400, body: { error: 'bad_request' } };
  const model = `${input.model}@${input.version}`;
  const known = GATEWAY_PROBES[model];
  return known ? { status: 200, body: known } : { status: 404, body: { model, status: 404, refusal: 'model_unknown', attempts: 0, ttfb_ms: 1, duration_ms: 1 } };
};

function serve(routes: Record<string, unknown>, posts: Record<string, Post> = {}): Promise<ServiceStub> {
  const seen: SeenCall[] = [];
  const server = createServer((req, res) => {
    const path = new URL(req.url ?? '/', 'http://stub').pathname;
    const method = req.method ?? 'GET';
    let text = '';
    req.on('data', (chunk) => { text += String(chunk); });
    req.on('end', () => {
      seen.push(method === 'GET' ? { method, path } : { method, path, body: text });
      const post = method === 'POST' ? posts[path] : undefined;
      if (post) {
        const answer = post(text);
        res.writeHead(answer.status, { 'content-type': 'application/json' }).end(JSON.stringify(answer.body));
        return;
      }
      const body = method === 'GET' ? routes[path] : undefined;
      if (body === undefined) {
        res.writeHead(404, { 'content-type': 'application/json' }).end(JSON.stringify({ error: 'not_found' }));
        return;
      }
      res.writeHead(200, { 'content-type': 'application/json' }).end(JSON.stringify(body));
    });
  });
  return new Promise((resolve) => {
    server.listen(0, '127.0.0.1', () => {
      const { port } = server.address() as AddressInfo;
      resolve({ url: `http://127.0.0.1:${port}`, seen, close: () => new Promise((r) => server.close(() => r())) });
    });
  });
}

/** The recorded gateway on a free loopback port. */
export const startGatewayStub = (): Promise<ServiceStub> => serve({ '/models': GATEWAY_MODELS, '/stats': GATEWAY_STATS }, { '/probe': probe });

/** The recorded credential pool on a free loopback port. */
export const startPoolStub = (): Promise<ServiceStub> => serve({ '/views/Members': POOL_MEMBERS, '/views/Sessions': POOL_SESSIONS, '/views/Capacity': POOL_CAPACITY });

/** A recorded pool from before cloudspec a910c53: no view Capacity (404), members without state. */
export const startOlderPoolStub = (): Promise<ServiceStub> => serve({ '/views/Members': OLDER_POOL_MEMBERS, '/views/Sessions': POOL_SESSIONS });
