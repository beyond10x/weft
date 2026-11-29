// What the model gateway page computes from its three sources (story console-model-gateway-page):
// the model gateway's `GET /models`, the credential pool's views Members and Sessions
// (product/cloud/crates/weft-testkit/src/credential_pool.rs; timestamps in seconds since the epoch)
// and the control host's `GET /weft/providers`. No React here: test/gateway.test.ts tests it.
// Capacity comes from the pool's view Capacity (cloudspec a910c53); a pool that does not serve it
// (an older one answers 404) has it computed from Members, over the Active members only. The
// gateway's counters (`GET /stats`) and its probe (`POST /probe`) since story
// gateway-probe-and-counters.

import type { Json, Tone } from '../renderer/types.ts';

/** The id of the config element the console's server writes (build/services.ts). */
export const SERVICES_CONFIG_ID = 'weft-services';

export interface ServiceConfig {
  /** The path the page's server forwards to the service, such as `/gateway/`. */
  base: string;
  /** The service's own address, shown on the page and used in the curl requests. */
  address: string;
}

export interface ServicesConfig {
  gateway?: ServiceConfig;
  pool?: ServiceConfig;
}

/** The services config of the element's text; undefined for none or a broken one. */
export function parseServices(text: string | null | undefined): ServicesConfig | undefined {
  if (!text) return undefined;
  try {
    const v = JSON.parse(text);
    if (!v || typeof v !== 'object') return undefined;
    const out: ServicesConfig = {};
    for (const k of ['gateway', 'pool'] as const) {
      const s = v[k];
      if (s && typeof s.base === 'string' && typeof s.address === 'string') out[k] = { base: s.base.endsWith('/') ? s.base : `${s.base}/`, address: s.address };
    }
    return out;
  } catch {
    return undefined;
  }
}

/** A model of `GET /models`; `upstream` is `local` or `hosted` (absent from an older gateway). */
export interface GatewayModel {
  name: string;
  version: string;
  upstream?: string;
}

/**
 * A row of the pool's view Members. `state` (`Active`, `Rejected`, `Retired`), `rejected_reason`
 * and `rejected_at` since cloudspec a910c53, `LoginRequired` and `login_retry_at` since 7cc0c24; an
 * older pool sends none, and its members count as Active.
 */
export interface Member {
  member_id: string;
  secret: string;
  model: string;
  live: number;
  cap: number;
  remaining: number;
  resets_at: number;
  state?: string;
  rejected_reason?: string | null;
  rejected_at?: number | null;
  /** The provider that contributed the member (story provider-members-in-pool); null for none. */
  provider_id?: string | null;
  [field: string]: Json;
}

/** A row of the pool's view Sessions; `ended_reason` since cloudspec a910c53. */
export interface Session {
  session_id: string;
  model: string;
  member_id: string | null;
  held_until: number | null;
  used_at: number | null;
  tokens_spent: number | null;
  invocations_spent: number | null;
  state: string;
  ended_reason?: string | null;
  [field: string]: Json;
}

/** A row of the pool's view Capacity: one per model over its Active members. */
export interface CapacityViewRow {
  model: string;
  members_active: number;
  live: number;
  cap: number;
  free: number;
  remaining: number;
  next_reset: number | null;
  [field: string]: Json;
}

export interface Status {
  label: string;
  tone: Tone;
}

/** `<name>@<version>`, the form of a member's `model`. */
export const modelKey = (m: GatewayModel): string => (m.version ? `${m.name}@${m.version}` : m.name);

/** The rows of an answer: the pool answers a JSON list, the control host `{"rows": [...]}`. */
export function rowsOf(body: Json): Json[] | undefined {
  if (Array.isArray(body)) return body;
  if (body && typeof body === 'object' && Array.isArray(body.rows)) return body.rows;
  return undefined;
}

const pad = (n: number) => String(n).padStart(2, '0');

/** Seconds since the epoch as `YYYY-MM-DD HH:MM UTC`; `—` for none (null, 0). */
export function epochText(sec: number | null | undefined): string {
  if (sec === null || sec === undefined || !Number.isFinite(sec) || sec === 0) return '—';
  const d = new Date(sec * 1000);
  return `${d.getUTCFullYear()}-${pad(d.getUTCMonth() + 1)}-${pad(d.getUTCDate())} ${pad(d.getUTCHours())}:${pad(d.getUTCMinutes())} UTC`;
}

/** The ISO form of seconds since the epoch, for a `<time dateTime>`; undefined for none. */
export function epochIso(sec: number | null | undefined): string | undefined {
  if (sec === null || sec === undefined || !Number.isFinite(sec) || sec === 0) return undefined;
  return new Date(sec * 1000).toISOString();
}

/**
 * The route of a model: `local` (the local runtime) or `hosted` (the provider through the pool).
 * The gateway names it in `upstream`; an older gateway does not, and then a model no member of the
 * pool serves is local (the gateway lists only the members' models and its local routes), one a
 * member serves is taken as hosted. Undefined when neither is known.
 */
export function routeOf(model: GatewayModel, members: Member[] | undefined): 'local' | 'hosted' | undefined {
  if (model.upstream === 'local' || model.upstream === 'hosted') return model.upstream;
  if (!members) return undefined;
  return members.some((m) => m.model === modelKey(model)) ? 'hosted' : 'local';
}

export interface CapacityRow {
  model: string;
  members: number;
  live: number;
  cap: number;
  /** cap - live, each member counted from 0 up. */
  free: number;
  /** The tokens left, each member counted from 0 up. */
  remaining: number;
  /** The earliest reset still ahead; null when none is. */
  next_reset: number | null;
  /** Members with no tokens left whose window has not reset yet. */
  exhausted: number;
}

const exhausted = (m: Member, now: number) => m.remaining <= 0 && m.resets_at > now;

/** A member the pool binds sessions to: `Active`, or of an older pool that names no state. */
export const isActive = (m: Member): boolean => m.state === undefined || m.state === null || m.state === 'Active';

/** Capacity per model from the Active members, ordered by model (for a pool without the view). */
export function capacity(members: Member[], now: number): CapacityRow[] {
  const by = new Map<string, CapacityRow>();
  for (const m of members.filter(isActive)) {
    const r = by.get(m.model) ?? { model: m.model, members: 0, live: 0, cap: 0, free: 0, remaining: 0, next_reset: null, exhausted: 0 };
    r.members += 1;
    r.live += m.live;
    r.cap += m.cap;
    r.free += Math.max(m.cap - m.live, 0);
    r.remaining += Math.max(m.remaining, 0);
    if (m.resets_at > now && (r.next_reset === null || m.resets_at < r.next_reset)) r.next_reset = m.resets_at;
    if (exhausted(m, now)) r.exhausted += 1;
    by.set(m.model, r);
  }
  return [...by.values()].sort((a, b) => a.model.localeCompare(b.model));
}

/**
 * Capacity per model from the rows of the pool's view Capacity, ordered by model; `exhausted`
 * counts the Active members of the model whose quota is spent until a reset ahead, from the
 * members when they are known.
 */
export function capacityOfView(rows: CapacityViewRow[], members: Member[] | undefined, now: number): CapacityRow[] {
  return rows
    .map((r) => ({
      model: r.model,
      members: r.members_active,
      live: r.live,
      cap: r.cap,
      free: r.free,
      remaining: r.remaining,
      next_reset: r.next_reset ?? null,
      exhausted: (members ?? []).filter((m) => m.model === r.model && isActive(m) && exhausted(m, now)).length,
    }))
    .sort((a, b) => a.model.localeCompare(b.model));
}

/**
 * A member's state: Rejected with the provider's reason, Retired, or LoginRequired (cloudspec
 * 7cc0c24) with the instant of the next try; an Active member as the pool binds it: exhausted until its reset, full, reset, or available.
 */
export function memberStatus(m: Member, now: number): Status {
  if (m.state === 'Rejected') return { label: m.rejected_reason ? `Rejected: ${m.rejected_reason}` : 'Rejected', tone: 'danger' };
  if (m.state === 'Retired') return { label: 'Retired', tone: 'neutral' };
  if (m.state === 'LoginRequired') return { label: typeof m.login_retry_at === 'number' ? `Login required, retry ${epochText(m.login_retry_at)}` : 'Login required', tone: 'warning' };
  if (exhausted(m, now)) return { label: `Exhausted until ${epochText(m.resets_at)}`, tone: 'danger' };
  if (m.live >= m.cap) return { label: 'Full', tone: 'warning' };
  if (m.remaining <= 0) return { label: 'Window reset', tone: 'info' };
  return { label: 'Available', tone: 'success' };
}

/**
 * A session's state. An ended session's `ended_reason` (cloudspec a910c53): `ended` by its
 * caller, `expired` idle, or `credential_rejected` when its member was rejected. An older pool
 * sends none: `EndSession` records the tokens spent and `ExpireSession` (idle 30 minutes) does
 * not, so an ended session without tokens spent was expired.
 */
export function sessionStatus(s: Session): Status {
  if (s.state === 'Ended') {
    const reason = typeof s.ended_reason === 'string' ? s.ended_reason : s.tokens_spent === null || s.tokens_spent === undefined ? 'expired' : 'ended';
    if (reason === 'credential_rejected') return { label: 'Credential rejected', tone: 'danger' };
    return reason.toLowerCase().startsWith('expire') ? { label: 'Expired', tone: 'warning' } : { label: 'Ended', tone: 'neutral' };
  }
  const tone: Record<string, Tone> = { Bound: 'success', Held: 'warning', Pending: 'info' };
  return { label: s.state, tone: tone[s.state] ?? 'neutral' };
}

const shellQuote = (s: string) => `'${s.replace(/'/g, `'\\''`)}'`;

/** A copy-paste curl request that invokes `model` at the gateway's `address`. */
export function curlRequest(address: string, model: GatewayModel): string {
  const body = `{"model": ${JSON.stringify(model.name)}, "version": ${JSON.stringify(model.version)}, "input": "Say hello in one short sentence."}`;
  return [`curl -sS ${address.replace(/\/+$/, '')}/invoke \\`, `  -H 'Content-Type: application/json' \\`, `  -d ${shellQuote(body)}`].join('\n');
}

// ── The gateway's probe and counters (story gateway-probe-and-counters) ─────────────────────────

/**
 * The field names of the gateway's `GET /stats` (model_gateway.rs, `stats_fields`), in this one
 * place. The counts and times are named by the KPIs of the contract model_endpoint (cloudspec
 * 7cc0c24), each id without its prefix `model_endpoint.`; `queued` by `credential_pool.queued`.
 */
export const STATS_FIELDS = {
  windowMinutes: 'window_minutes',
  perMinute: 'per_minute',
  byRoute: 'by_route',
  requests: 'requests',
  success: 'success',
  clientError: 'client_error',
  throttled: 'throttled',
  serverError: 'server_error',
  timeouts: 'timeouts',
  inFlight: 'in_flight',
  queued: 'queued',
  p50: 'time_to_first_byte_p50',
  p95: 'time_to_first_byte_p95',
  durationP50: 'duration_p50',
  durationP95: 'duration_p95',
  latencyP99: 'latency_p99',
  firstTokenLatencyP99: 'first_token_latency_p99',
  recent: 'recent',
} as const;

/** The routes of the counters: `none` for a request that took no route. */
export const STAT_ROUTES = ['hosted', 'local', 'none'] as const;
/** The status classes of the counters (model_endpoint KPIs): throttled (429) is not a client error. */
export const STATUS_CLASSES = ['success', 'client_error', 'throttled', 'server_error'] as const;

export type StatRoute = (typeof STAT_ROUTES)[number];
export type StatusClass = (typeof STATUS_CLASSES)[number];
export type ClassCounts = Record<StatusClass, number>;

/** The counts over the window: the requests, each status class, and the timeouts. */
export interface StatsTotals extends ClassCounts {
  requests: number;
  timeouts: number;
}

/** One request of the gateway's last ones. */
export interface RecentRequest {
  at: number;
  route: string | null;
  member: string | null;
  model: string | null;
  status: number;
  attempts: number;
  duration_ms: number;
}

/** The gateway's counters, read from `GET /stats`. */
export interface GatewayStats {
  windowMinutes: number;
  minutes: { minute: number; counts: Record<StatRoute, ClassCounts> }[];
  inFlight: number;
  queued: number;
  /** Time to first byte, p50 and p95 over the window, in milliseconds. */
  p50: number | null;
  p95: number | null;
  totals: StatsTotals;
  durationP50: number | null;
  durationP95: number | null;
  /** The duration of the requests other than streaming ones, p99. */
  latencyP99: number | null;
  /** The time to first byte of the streaming requests, p99. */
  firstTokenLatencyP99: number | null;
  recent: RecentRequest[];
}

/** A row of the requests per minute: one minute and route with a request. */
export interface MinuteRow extends ClassCounts {
  minute: number;
  route: StatRoute;
  total: number;
}

const count = (v: Json): number => (typeof v === 'number' && Number.isFinite(v) ? v : 0);
const numberOrNull = (v: Json): number | null => (typeof v === 'number' && Number.isFinite(v) ? v : null);
const textOrNull = (v: Json): string | null => (typeof v === 'string' && v ? v : null);

function classCounts(v: Json): ClassCounts {
  const out = {} as ClassCounts;
  for (const c of STATUS_CLASSES) out[c] = count(v?.[c]);
  return out;
}

/** The counters of an answer of `GET /stats`; undefined for a body that is none. */
export function statsOf(body: Json): GatewayStats | undefined {
  if (!body || typeof body !== 'object' || !Array.isArray(body[STATS_FIELDS.perMinute])) return undefined;
  const minutes = (body[STATS_FIELDS.perMinute] as Json[]).filter((m) => m && typeof m.minute === 'number').map((m) => {
    const counts = {} as Record<StatRoute, ClassCounts>;
    for (const r of STAT_ROUTES) counts[r] = classCounts(m[r]);
    return { minute: m.minute as number, counts };
  });
  const recent = (Array.isArray(body[STATS_FIELDS.recent]) ? body[STATS_FIELDS.recent] : []).filter((r: Json) => r && typeof r.status === 'number').map((r: Json): RecentRequest => ({
    at: count(r.at),
    route: textOrNull(r.route),
    member: textOrNull(r.member),
    model: textOrNull(r.model),
    status: r.status,
    attempts: count(r.attempts),
    duration_ms: count(r.duration_ms),
  }));
  return {
    windowMinutes: count(body[STATS_FIELDS.windowMinutes]),
    minutes,
    inFlight: count(body[STATS_FIELDS.inFlight]),
    queued: count(body[STATS_FIELDS.queued]),
    p50: numberOrNull(body[STATS_FIELDS.p50]),
    p95: numberOrNull(body[STATS_FIELDS.p95]),
    totals: {
      requests: count(body[STATS_FIELDS.requests]),
      success: count(body[STATS_FIELDS.success]),
      client_error: count(body[STATS_FIELDS.clientError]),
      throttled: count(body[STATS_FIELDS.throttled]),
      server_error: count(body[STATS_FIELDS.serverError]),
      timeouts: count(body[STATS_FIELDS.timeouts]),
    },
    durationP50: numberOrNull(body[STATS_FIELDS.durationP50]),
    durationP95: numberOrNull(body[STATS_FIELDS.durationP95]),
    latencyP99: numberOrNull(body[STATS_FIELDS.latencyP99]),
    firstTokenLatencyP99: numberOrNull(body[STATS_FIELDS.firstTokenLatencyP99]),
    recent,
  };
}

/** The minutes and routes with a request, newest minute first, hosted before local before none. */
export function minuteRows(stats: GatewayStats): MinuteRow[] {
  const rows: MinuteRow[] = [];
  for (const m of [...stats.minutes].sort((a, b) => b.minute - a.minute)) {
    for (const route of STAT_ROUTES) {
      const c = m.counts[route];
      const total = STATUS_CLASSES.reduce((sum, k) => sum + c[k], 0);
      if (total) rows.push({ minute: m.minute, route, ...c, total });
    }
  }
  return rows;
}

/** Seconds since the epoch as `HH:MM:SS UTC`; `—` for none. */
export function clockText(sec: number | null | undefined): string {
  if (sec === null || sec === undefined || !Number.isFinite(sec) || sec === 0) return '—';
  const d = new Date(sec * 1000);
  return `${pad(d.getUTCHours())}:${pad(d.getUTCMinutes())}:${pad(d.getUTCSeconds())} UTC`;
}

/** The gateway's answer to `POST /probe` (model_gateway.rs). */
export interface ProbeAnswer {
  model?: string;
  route?: string;
  status: number;
  ttfb_ms?: number;
  member?: string;
  attempts?: number;
  duration_ms?: number;
  refusal?: string;
  error?: string;
  [field: string]: Json;
}

const ROUTE_WORDS: Record<string, string> = { local: 'Local runtime', hosted: 'Provider through the pool' };
const thousands = new Intl.NumberFormat('en-GB');

/** A probe in one line: the status (and the refusal or error), the route, the member, the duration. */
export function probeText(p: ProbeAnswer): string {
  const code = p.refusal ?? p.error;
  const parts = [code ? `${p.status} ${code}` : String(p.status), p.route ? ROUTE_WORDS[p.route] ?? p.route : 'no route'];
  if (p.member) parts.push(`member ${p.member}`);
  if (typeof p.duration_ms === 'number') parts.push(`${thousands.format(p.duration_ms)} ms`);
  return parts.join(' · ');
}

/** The body of `POST /probe` for `model`. */
export const probeBody = (model: GatewayModel): string => JSON.stringify({ model: model.name, version: model.version });
