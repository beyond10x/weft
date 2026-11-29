// The model gateway page (story console-model-gateway-page): what it computes from the answers of
// the gateway (`GET /models`), the credential pool (`GET /views/Members`, `GET /views/Sessions`)
// and the control host (`GET /weft/providers`), in src/hosts/gateway-data.ts; and the servers'
// side (build/services.ts): the addresses from WEFT_GATEWAY_URL and WEFT_POOL_URL, the config
// element put into each page, and the GET-only proxy of /gateway/ and /pool/. Every service is a
// recorded stub of e2e/gateway-stub.ts on loopback; nothing here leaves the machine.

import { readFileSync } from 'node:fs';
import { createServer } from 'node:http';
import type { AddressInfo } from 'node:net';
import type { Server } from 'node:http';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { createServer as createViteServer } from 'vite';
import { afterAll, beforeAll, describe, expect, it } from 'vitest';
import { CONSOLE } from '../build/bundle.ts';
import { SERVICE_PATHS, SERVICES_CONFIG_ID, injectServices, proxyToService, servicesFromEnv } from '../build/services.ts';
import { STATS_FIELDS, capacity, capacityOfView, clockText, curlRequest, epochText, memberStatus, minuteRows, parseServices, probeBody, probeText, routeOf, rowsOf, sessionStatus, statsOf } from '../src/hosts/gateway-data.ts';
import type { CapacityViewRow, Member, Session } from '../src/hosts/gateway-data.ts';
import { GATEWAY_MODELS, GATEWAY_PROBES, GATEWAY_STATS, POOL_CAPACITY, POOL_MEMBERS, POOL_SESSIONS, STATS_MINUTE, startGatewayStub, startPoolStub } from '../e2e/gateway-stub.ts';
import type { ServiceStub } from '../e2e/gateway-stub.ts';
import { closedPort } from '../e2e/live-stub.ts';

/** 2026-11-29T08:00:00Z, the clock of these cases. */
const NOW = 1795939200;
const HOUR = 3600;

const member = (over: Partial<Member>): Member => ({ member_id: 'm', secret: 'S', model: 'x@1', live: 0, cap: 2, remaining: 100, resets_at: NOW + HOUR, ...over });
const session = (over: Partial<Session>): Session => ({ session_id: 's', model: 'x@1', member_id: 'm', held_until: null, used_at: NOW, tokens_spent: null, invocations_spent: null, state: 'Bound', ...over });

describe('what the page computes', () => {
  it('capacity per model: free = cap - live, the remaining tokens and the next reset, from the members', () => {
    const rows = capacity([
      member({ member_id: 'a', model: 'x@1', live: 1, cap: 4, remaining: 500, resets_at: NOW + 2 * HOUR }),
      member({ member_id: 'b', model: 'x@1', live: 2, cap: 2, remaining: 0, resets_at: NOW + HOUR }),
      member({ member_id: 'c', model: 'y@2', live: 0, cap: 1, remaining: 7, resets_at: 0 }),
      // d spent past its quota, but its window has reset: not exhausted, and it adds no tokens.
      member({ member_id: 'd', model: 'x@1', live: 0, cap: 1, remaining: -20, resets_at: NOW - HOUR }),
    ], NOW);
    expect(rows).toEqual([
      { model: 'x@1', members: 3, live: 3, cap: 7, free: 4, remaining: 500, next_reset: NOW + HOUR, exhausted: 1 },
      { model: 'y@2', members: 1, live: 0, cap: 1, free: 1, remaining: 7, next_reset: null, exhausted: 0 },
    ]);
    // A member over its cap frees nothing and takes nothing from the others.
    expect(capacity([member({ live: 3, cap: 2 }), member({ member_id: 'n', live: 0, cap: 2 })], NOW)[0].free).toBe(2);
    expect(capacity([], NOW)).toEqual([]);
  });

  it('capacity from the pool\'s view Capacity (cloudspec a910c53), with the exhausted Active members counted from Members', () => {
    const view: CapacityViewRow[] = [
      { model: 'y@2', members_active: 1, live: 0, cap: 1, free: 1, remaining: 7, next_reset: null },
      { model: 'x@1', members_active: 2, live: 3, cap: 6, free: 3, remaining: 500, next_reset: NOW + HOUR },
    ];
    const members = [
      member({ member_id: 'a', model: 'x@1', remaining: 500 }),
      member({ member_id: 'b', model: 'x@1', remaining: 0, resets_at: NOW + HOUR }),
      // A rejected member is in no row of the view and counts as exhausted nowhere.
      member({ member_id: 'r', model: 'x@1', remaining: 0, state: 'Rejected', rejected_reason: 'unauthorized' }),
    ];
    expect(capacityOfView(view, members, NOW)).toEqual([
      { model: 'x@1', members: 2, live: 3, cap: 6, free: 3, remaining: 500, next_reset: NOW + HOUR, exhausted: 1 },
      { model: 'y@2', members: 1, live: 0, cap: 1, free: 1, remaining: 7, next_reset: null, exhausted: 0 },
    ]);
    expect(capacityOfView(view, undefined, NOW).map((r) => r.exhausted)).toEqual([0, 0]);
    // Computed for an older pool, a member that is not Active counts in no row; one without a state is Active.
    expect(capacity(members, NOW)).toEqual([{ model: 'x@1', members: 2, live: 0, cap: 4, free: 4, remaining: 500, next_reset: NOW + HOUR, exhausted: 1 }]);
    expect(capacity([member({ state: 'Retired' })], NOW)).toEqual([]);
  });

  it('a rejected member shows its reason, a retired one is retired', () => {
    expect(memberStatus(member({ state: 'Rejected', rejected_reason: 'expired', rejected_at: NOW }), NOW)).toEqual({ label: 'Rejected: expired', tone: 'danger' });
    expect(memberStatus(member({ state: 'Rejected' }), NOW)).toEqual({ label: 'Rejected', tone: 'danger' });
    expect(memberStatus(member({ state: 'Retired', rejected_reason: 'revoked' }), NOW)).toEqual({ label: 'Retired', tone: 'neutral' });
    expect(memberStatus(member({ state: 'LoginRequired', login_retry_at: NOW + 120 }), NOW)).toEqual({ label: 'Login required, retry 2026-11-29 08:02 UTC', tone: 'warning' });
    expect(memberStatus(member({ state: 'Active' }), NOW)).toEqual({ label: 'Available', tone: 'success' });
  });

  it('a member with no tokens left is exhausted until its reset; a full one is full', () => {
    expect(memberStatus(member({ remaining: 0, resets_at: 4070912400 }), NOW)).toEqual({ label: 'Exhausted until 2099-01-01 01:00 UTC', tone: 'danger' });
    expect(memberStatus(member({ remaining: -5, resets_at: NOW + HOUR }), NOW).label).toMatch(/^Exhausted until /);
    // Past its reset the pool binds it again (credential_pool.rs, qualifies).
    expect(memberStatus(member({ remaining: 0, resets_at: NOW - HOUR }), NOW)).toEqual({ label: 'Window reset', tone: 'info' });
    expect(memberStatus(member({ live: 2, cap: 2 }), NOW)).toEqual({ label: 'Full', tone: 'warning' });
    expect(memberStatus(member({}), NOW)).toEqual({ label: 'Available', tone: 'success' });
  });

  it('an ended session without tokens spent was expired idle; one with tokens was ended by its caller', () => {
    expect(sessionStatus(session({ state: 'Ended', tokens_spent: null }))).toEqual({ label: 'Expired', tone: 'warning' });
    expect(sessionStatus(session({ state: 'Ended', tokens_spent: 27, invocations_spent: 1 }))).toEqual({ label: 'Ended', tone: 'neutral' });
    expect(sessionStatus(session({ state: 'Bound' }))).toEqual({ label: 'Bound', tone: 'success' });
    expect(sessionStatus(session({ state: 'Held', member_id: null, held_until: NOW + HOUR }))).toEqual({ label: 'Held', tone: 'warning' });
    expect(sessionStatus(session({ state: 'Pending' }))).toEqual({ label: 'Pending', tone: 'info' });
    // The pool's ended_reason (cloudspec a910c53) wins over the guess.
    expect(sessionStatus(session({ state: 'Ended', tokens_spent: 27, ended_reason: 'expired' })).label).toBe('Expired');
    expect(sessionStatus(session({ state: 'Ended', tokens_spent: null, ended_reason: 'ended' })).label).toBe('Ended');
    expect(sessionStatus(session({ state: 'Ended', tokens_spent: 0, invocations_spent: 0, ended_reason: 'credential_rejected' }))).toEqual({ label: 'Credential rejected', tone: 'danger' });
  });

  it('the route of a model: the upstream the gateway names, else local when no member of the pool serves it', () => {
    const members = [member({ model: 'pooled@1' })];
    expect(routeOf({ name: 'a', version: '1', upstream: 'local' }, members)).toBe('local');
    expect(routeOf({ name: 'pooled', version: '1', upstream: 'hosted' }, members)).toBe('hosted');
    expect(routeOf({ name: 'pooled', version: '1' }, members)).toBe('hosted');
    expect(routeOf({ name: 'other', version: '1' }, members)).toBe('local');
    expect(routeOf({ name: 'other', version: '1' }, undefined)).toBeUndefined();
  });

  it('one curl request per model to the configured gateway, quoted for a POSIX shell', () => {
    expect(curlRequest('http://127.0.0.1:8400', { name: 'qwen2.5', version: '1.5b' })).toBe(
      "curl -sS http://127.0.0.1:8400/invoke \\\n  -H 'Content-Type: application/json' \\\n  -d '{\"model\": \"qwen2.5\", \"version\": \"1.5b\", \"input\": \"Say hello in one short sentence.\"}'",
    );
    expect(curlRequest('http://gw.example.test:9000/', { name: "it's", version: '1' })).toContain("http://gw.example.test:9000/invoke");
    expect(curlRequest('http://gw.example.test:9000/', { name: "it's", version: '1' })).toContain(`"model": "it'\\''s"`);
  });

  it('times: seconds since the epoch in UTC, none for 0 or null', () => {
    expect(epochText(4070908800)).toBe('2099-01-01 00:00 UTC');
    expect(epochText(0)).toBe('—');
    expect(epochText(null)).toBe('—');
  });

  it('the counters of GET /stats: the minutes with a request, newest first, per route and status class', () => {
    const stats = statsOf(GATEWAY_STATS)!;
    expect(stats).toBeDefined();
    expect(stats.windowMinutes).toBe(15);
    expect([stats.inFlight, stats.queued, stats.p50, stats.p95]).toEqual([1, 0, 412, 1830]);
    expect(stats.totals).toEqual({ requests: 5, success: 3, client_error: 0, throttled: 1, server_error: 1, timeouts: 1 });
    expect([stats.durationP50, stats.durationP95, stats.latencyP99, stats.firstTokenLatencyP99]).toEqual([412, 30000, 30000, null]);
    expect(minuteRows(stats)).toEqual([
      { minute: STATS_MINUTE, route: 'hosted', success: 2, client_error: 0, throttled: 1, server_error: 0, total: 3 },
      { minute: STATS_MINUTE, route: 'local', success: 1, client_error: 0, throttled: 0, server_error: 0, total: 1 },
      { minute: STATS_MINUTE - 180, route: 'hosted', success: 0, client_error: 0, throttled: 0, server_error: 1, total: 1 },
    ]);
    expect(stats.recent.map((r) => [r.status, r.route, r.member])).toEqual([[429, 'hosted', 'rec-member-9'], [200, 'local', null], [200, 'hosted', 'rec-member-9'], [200, 'hosted', 'rec-member-9'], [504, 'hosted', 'rec-member-9']]);
    // The field names are those of the gateway's GET /stats, kept in one place.
    expect(Object.values(STATS_FIELDS).sort()).toEqual(Object.keys(GATEWAY_STATS).sort());
    // ... and those of the gateway itself (model_gateway.rs, `stats_fields`), the model_endpoint KPI names.
    const gateway = readFileSync(fileURLToPath(new URL('../../cloud/crates/weft-testkit/src/model_gateway.rs', import.meta.url)), 'utf8');
    const block = gateway.slice(gateway.indexOf('pub mod stats_fields {'));
    const served = [...block.slice(0, block.indexOf('\n}')).matchAll(/pub const \w+: &str = "(\w+)";/g)].map((m) => m[1]).sort();
    expect(served).toHaveLength(18);
    expect(Object.values(STATS_FIELDS).sort()).toEqual(served);
    // No time to first byte before the first request; a body that is no counters is none.
    expect(statsOf({ ...GATEWAY_STATS, time_to_first_byte_p50: null, time_to_first_byte_p95: null, recent: [] })!.p50).toBeNull();
    expect(statsOf({ error: 'not_found' })).toBeUndefined();
    expect(statsOf(null)).toBeUndefined();
  });

  it('a probe: its status, route, member and duration in one line, the refusal when it failed', () => {
    expect(probeText(GATEWAY_PROBES['rec-hosted-large@7'])).toBe('200 · Provider through the pool · member rec-member-9 · 389 ms');
    expect(probeText(GATEWAY_PROBES['rec-local-chat@3'])).toBe('200 · Local runtime · 1,205 ms');
    expect(probeText({ model: 'x@1', status: 404, refusal: 'model_unknown', attempts: 0, ttfb_ms: 1, duration_ms: 1 })).toBe('404 model_unknown · no route · 1 ms');
    expect(probeText({ status: 502, error: 'pool_failed' })).toBe('502 pool_failed · no route');
    expect(probeBody({ name: 'rec-hosted-large', version: '7' })).toBe('{"model":"rec-hosted-large","version":"7"}');
    expect(clockText(STATS_MINUTE + 42)).toBe('08:00:42 UTC');
    expect(clockText(null)).toBe('—');
  });

  it('rows: the pool answers a JSON list, a view of the control host {"rows": [...]}', () => {
    expect(rowsOf([{ a: 1 }])).toEqual([{ a: 1 }]);
    expect(rowsOf({ rows: [{ a: 2 }] })).toEqual([{ a: 2 }]);
    expect(rowsOf({ error: 'x' })).toBeUndefined();
  });
});

describe('the servers of the consoles', () => {
  it('WEFT_GATEWAY_URL and WEFT_POOL_URL name the services; unset or empty, none', () => {
    expect(servicesFromEnv({})).toEqual({});
    expect(servicesFromEnv({ WEFT_GATEWAY_URL: '', WEFT_POOL_URL: ' ' })).toEqual({});
    const s = servicesFromEnv({ WEFT_GATEWAY_URL: 'http://127.0.0.1:8400', WEFT_POOL_URL: 'http://127.0.0.1:8401/' });
    expect(s.gateway?.url.origin).toBe('http://127.0.0.1:8400');
    expect(s.gateway?.path).toBe(SERVICE_PATHS.gateway);
    expect(s.pool?.url.origin).toBe('http://127.0.0.1:8401');
    expect(s.pool?.path).toBe(SERVICE_PATHS.pool);
    expect(() => servicesFromEnv({ WEFT_GATEWAY_URL: 'not a url' })).toThrow(/WEFT_GATEWAY_URL/);
    expect(() => servicesFromEnv({ WEFT_POOL_URL: 'ftp://127.0.0.1/' })).toThrow(/WEFT_POOL_URL/);
  });

  it('each page gets the services config: the proxied path and the address to show, escaped', () => {
    const s = servicesFromEnv({ WEFT_GATEWAY_URL: 'http://127.0.0.1:8400/</script>', WEFT_POOL_URL: 'http://127.0.0.1:8401' });
    const html = injectServices('<html><head><title>t</title></head><body></body></html>', s);
    const m = new RegExp(`<script type="application/json" id="${SERVICES_CONFIG_ID}">([^<]*)</script></head>`).exec(html);
    expect(m).not.toBeNull();
    expect(parseServices(m![1])).toEqual({
      gateway: { base: SERVICE_PATHS.gateway, address: 'http://127.0.0.1:8400/%3C/script%3E' },
      pool: { base: SERVICE_PATHS.pool, address: 'http://127.0.0.1:8401' },
    });
    expect(injectServices('<head></head>', {})).toBe('<head></head>');
    expect(parseServices(null)).toBeUndefined();
    expect(parseServices('not json')).toBeUndefined();
  });

  describe('the proxy of /gateway/ and /pool/', () => {
    let gateway: ServiceStub;
    let pool: ServiceStub;
    let proxy: Server;
    let at: string;
    const listen = (s: Server) => new Promise<string>((r) => s.listen(0, '127.0.0.1', () => r(`http://127.0.0.1:${(s.address() as AddressInfo).port}`)));
    beforeAll(async () => {
      gateway = await startGatewayStub();
      pool = await startPoolStub();
      const down = `http://127.0.0.1:${await closedPort()}`;
      const s = servicesFromEnv({ WEFT_GATEWAY_URL: gateway.url, WEFT_POOL_URL: pool.url });
      const d = servicesFromEnv({ WEFT_POOL_URL: down });
      proxy = createServer((req, res) => {
        if (req.url?.startsWith('/down/')) { req.url = req.url.slice('/down'.length); proxyToService(req, res, d.pool!); return; }
        const svc = req.url?.startsWith(SERVICE_PATHS.gateway) ? s.gateway! : s.pool!;
        proxyToService(req, res, svc);
      });
      at = await listen(proxy);
    });
    afterAll(async () => {
      await new Promise((r) => proxy.close(r));
      await gateway.close();
      await pool.close();
    });

    it('forwards a GET without the prefix and answers what the service answers', async () => {
      const models = await fetch(`${at}/gateway/models`);
      expect(models.status).toBe(200);
      expect(await models.json()).toEqual(GATEWAY_MODELS);
      expect(gateway.seen.at(-1)).toEqual({ method: 'GET', path: '/models' });
      expect(await (await fetch(`${at}/pool/views/Members`)).json()).toEqual(POOL_MEMBERS);
      expect(await (await fetch(`${at}/pool/views/Sessions`)).json()).toEqual(POOL_SESSIONS);
      expect(await (await fetch(`${at}/pool/views/Capacity`)).json()).toEqual(POOL_CAPACITY);
      expect(pool.seen.at(-1)).toEqual({ method: 'GET', path: '/views/Capacity' });
    });

    it('refuses every other method with 405 and sends nothing on: the console never changes the pool', async () => {
      const before = pool.seen.length;
      const res = await fetch(`${at}/pool/commands/AddMember`, { method: 'POST', body: '{}' });
      expect(res.status).toBe(405);
      expect(res.headers.get('allow')).toBe('GET, HEAD');
      const invoke = await fetch(`${at}/gateway/invoke`, { method: 'POST', body: '{}' });
      expect(invoke.status).toBe(405);
      expect(pool.seen.length).toBe(before);
      expect(gateway.seen.some((s) => s.method !== 'GET')).toBe(false);
    });

    it('forwards a POST to /gateway/probe with its body, the only POST it forwards; any other method there is 405', async () => {
      const res = await fetch(`${at}/gateway/probe`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: '{"model":"rec-hosted-large","version":"7"}' });
      expect(res.status).toBe(200);
      expect(await res.json()).toEqual(GATEWAY_PROBES['rec-hosted-large@7']);
      expect(gateway.seen.at(-1)).toEqual({ method: 'POST', path: '/probe', body: '{"model":"rec-hosted-large","version":"7"}' });
      const before = gateway.seen.length;
      for (const [method, path] of [['PUT', '/gateway/probe'], ['DELETE', '/gateway/probe'], ['POST', '/gateway/probe/x'], ['POST', '/gateway/probe?x=1'], ['POST', '/gateway/invoke'], ['POST', '/gateway/stats'], ['POST', '/pool/probe']]) {
        const refused = await fetch(`${at}${path}`, { method, body: '{}' });
        expect(refused.status, `${method} ${path}`).toBe(405);
      }
      const put = await fetch(`${at}/gateway/probe`, { method: 'PUT', body: '{}' });
      expect(put.headers.get('allow')).toBe('GET, HEAD, POST');
      const other = await fetch(`${at}/gateway/invoke`, { method: 'POST', body: '{}' });
      expect(other.headers.get('allow')).toBe('GET, HEAD');
      expect(gateway.seen.length).toBe(before);
      expect(await (await fetch(`${at}/gateway/stats`)).json()).toEqual(GATEWAY_STATS);
    });

    it('answers 502, marked unreachable, with the address when the service cannot be reached', async () => {
      const res = await fetch(`${at}/down/pool/views/Members`);
      expect(res.status).toBe(502);
      expect(res.headers.get('x-weft-unreachable')).toBe('1');
      expect(await res.text()).toMatch(/^The pool at http:\/\/127\.0\.0\.1:\d+ cannot be reached: /);
    });
  });

  it('the vite dev server proxies /gateway/ and /pool/ and puts the services config into each page', async () => {
    const gateway = await startGatewayStub();
    const pool = await startPoolStub();
    const before = { g: process.env.WEFT_GATEWAY_URL, p: process.env.WEFT_POOL_URL };
    process.env.WEFT_GATEWAY_URL = gateway.url;
    process.env.WEFT_POOL_URL = pool.url;
    const server = await createViteServer({ configFile: join(CONSOLE, 'vite.config.ts'), root: CONSOLE, server: { host: '127.0.0.1', port: 0, strictPort: false, watch: null }, optimizeDeps: { noDiscovery: true }, logLevel: 'silent' });
    try {
      await server.listen();
      const base = server.resolvedUrls!.local[0].replace(/\/$/, '');
      const html = await (await fetch(`${base}/operator/`)).text();
      const cfg = parseServices(new RegExp(`id="${SERVICES_CONFIG_ID}">([^<]*)<`).exec(html)?.[1]);
      expect(cfg).toEqual({ gateway: { base: SERVICE_PATHS.gateway, address: gateway.url }, pool: { base: SERVICE_PATHS.pool, address: pool.url } });
      expect(await (await fetch(`${base}/gateway/models`)).json()).toEqual(GATEWAY_MODELS);
      expect(await (await fetch(`${base}/pool/views/Members`)).json()).toEqual(POOL_MEMBERS);
    } finally {
      await server.close();
      for (const [k, v] of [['WEFT_GATEWAY_URL', before.g], ['WEFT_POOL_URL', before.p]] as const) {
        if (v === undefined) delete process.env[k];
        else process.env[k] = v;
      }
      await gateway.close();
      await pool.close();
    }
  });
});
