// What the model gateway page computes from its three sources (story console-model-gateway-page):
// the model gateway's `GET /models`, the credential pool's views Members and Sessions
// (product/cloud/crates/weft-testkit/src/credential_pool.rs; timestamps in seconds since the epoch)
// and the control host's `GET /weft/providers`. No React here: test/gateway.test.ts tests it.
// Capacity is computed from Members until cloudspec's view cloud.credentials.Capacity lands.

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

/** A row of the pool's view Members. More fields may come (cloudspec: state, rejected_reason). */
export interface Member {
  member_id: string;
  secret: string;
  model: string;
  live: number;
  cap: number;
  remaining: number;
  resets_at: number;
  [field: string]: Json;
}

/** A row of the pool's view Sessions. More fields may come (cloudspec: ended_reason). */
export interface Session {
  session_id: string;
  model: string;
  member_id: string | null;
  held_until: number | null;
  used_at: number | null;
  tokens_spent: number | null;
  invocations_spent: number | null;
  state: string;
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

/** Capacity per model from the members, ordered by model. */
export function capacity(members: Member[], now: number): CapacityRow[] {
  const by = new Map<string, CapacityRow>();
  for (const m of members) {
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

/** A member's state as the pool binds: exhausted until its reset, full, reset, or available. */
export function memberStatus(m: Member, now: number): Status {
  if (exhausted(m, now)) return { label: `Exhausted until ${epochText(m.resets_at)}`, tone: 'danger' };
  if (m.live >= m.cap) return { label: 'Full', tone: 'warning' };
  if (m.remaining <= 0) return { label: 'Window reset', tone: 'info' };
  return { label: 'Available', tone: 'success' };
}

/**
 * A session's state. The pool's `Ended` covers both ends: `EndSession` records the tokens spent,
 * `ExpireSession` (idle 30 minutes) does not; so an ended session without tokens spent was
 * expired. `ended_reason`, which cloudspec adds later, wins.
 */
export function sessionStatus(s: Session): Status {
  if (s.state === 'Ended') {
    const reason = typeof s.ended_reason === 'string' ? s.ended_reason : s.tokens_spent === null || s.tokens_spent === undefined ? 'expired' : 'ended';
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
