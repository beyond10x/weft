// Reads from a running control host (live mode). The server of the consoles puts a config element
// into the page when WEFT_CONTROL_URL is set (build/control-host.ts) and proxies `<base>` to the
// control host; then every read is `GET <base>views/<View>?<params>`, answered `{"rows": [...]}`
// (the response schema `<view>.Response` of the control host's OpenAPI document), and names the
// reading actor in `X-Weft-Caller: {"actor": "<qualified actor>", "caller": {...}}`. A read the
// control host does not answer fails; nothing answers it from the fixtures. A command is
// `POST <base>commands/<Command>` with its input as the JSON body, named the same way, and is
// answered `{"outcome": "<branch>", "published": [...], "error"?: "<error>"}` with the status the
// contract declares for that branch (2xx for an accepting one).

import { matchParams } from './fixtures.ts';
import type { ReadResult } from './fixtures.ts';
import type { Grants } from './grants.ts';
import type { Doc, Json, ModelMeta, Obj } from './types.ts';

/** The id of the config element (build/control-host.ts writes it). */
export const LIVE_CONFIG_ID = 'weft-control';

export interface LiveConfig {
  /** The path the page's server forwards to the control host, such as `/weft/`. */
  base: string;
  /** Caller attributes that replace the fixture actor's (WEFT_CONTROL_CALLER). */
  caller: Record<string, string>;
}

/** The config of the element's text; undefined for no element or a broken one (the fixtures answer). */
export function parseLiveConfig(text: string | null | undefined): LiveConfig | undefined {
  if (!text) return undefined;
  try {
    const v = JSON.parse(text);
    if (!v || typeof v.base !== 'string' || !v.base) return undefined;
    const caller: Record<string, string> = {};
    for (const [k, x] of Object.entries(v.caller ?? {})) if (typeof x === 'string') caller[k] = x;
    return { base: v.base.endsWith('/') ? v.base : `${v.base}/`, caller };
  } catch {
    return undefined;
  }
}

/** The live config of this page, from its config element. */
export function readLiveConfig(): LiveConfig | undefined {
  if (typeof document === 'undefined') return undefined;
  return parseLiveConfig(document.getElementById(LIVE_CONFIG_ID)?.textContent);
}

export class ControlHostError extends Error {
  view: string;
  /** The HTTP status; 0 when no answer came. */
  status: number;
  constructor(view: string, status: number, message: string) {
    super(message);
    this.view = view;
    this.status = status;
  }
}

/** The actor a read on `page` names: the page's actor, else the first model actor the signed-in actor holds. */
export function readerActor(doc: Doc, page: string | undefined, grants: Grants): string | undefined {
  const own = page ? doc.pages[page]?.actor : undefined;
  return own ?? [...grants.actors][0];
}

const missing = (v: Json) => v === undefined || v === null || v === '';

/** The `X-Weft-Caller` header: the actor and the attributes it declares, taken from the signed-in actor. */
export function callerHeader(model: ModelMeta, actorName: string | undefined, actor: Obj): string {
  const caller: Record<string, string> = {};
  for (const a of (actorName && model.actors[actorName]?.attributes) || []) if (!missing(actor?.[a])) caller[a] = String(actor[a]);
  return JSON.stringify({ actor: actorName ?? '', caller });
}

const queryValue = (v: Json) => (typeof v === 'object' ? JSON.stringify(v) : String(v));

/**
 * The rows of `view` from the control host under `base`. The params the model gives the view go
 * into the query; a param it does not declare keeps the rows whose field of that name equals it,
 * as the fixtures do (matchParams).
 */
export async function liveRead(base: string, model: ModelMeta, view: string, params: Record<string, Json>, header: string, fetchImpl: typeof fetch = fetch): Promise<ReadResult> {
  const declared = model.views[view]?.params;
  const query = new URLSearchParams();
  const rest: Record<string, Json> = {};
  for (const [k, v] of Object.entries(params)) {
    if (declared && !declared.includes(k)) rest[k] = v;
    else if (!missing(v)) query.set(k, queryValue(v));
  }
  const q = query.toString();
  const url = `${base}views/${view.split('.').pop()}${q ? `?${q}` : ''}`;
  let res: Response;
  try {
    res = await fetchImpl(url, { headers: { accept: 'application/json', 'X-Weft-Caller': header } });
  } catch (e) {
    throw new ControlHostError(view, 0, `The control host cannot be reached for ${view}: ${(e as Error)?.message ?? e}`);
  }
  const text = await res.text();
  if (!res.ok) {
    const detail = text.trim().slice(0, 300);
    throw new ControlHostError(view, res.status, `The control host answered ${res.status} for ${view}${detail ? `: ${detail}` : '.'}`);
  }
  let body: Json;
  try {
    body = JSON.parse(text);
  } catch {
    throw new ControlHostError(view, res.status, `The control host answered ${view} with no JSON.`);
  }
  if (!Array.isArray(body?.rows)) throw new ControlHostError(view, res.status, `The control host answered ${view} without rows.`);
  const rows = body.rows.filter((r: Json) => matchParams(r, rest));
  return { rows, total: rows.length };
}

/** The actor a command names: the page's actor when its grants include the command, else the first held actor whose grants do. */
export function commandActor(model: ModelMeta, doc: Doc, page: string | undefined, grants: Grants, command: string): string | undefined {
  const may = (a: string | undefined) => !!a && !!model.actors[a]?.may.includes(command);
  const own = page ? doc.pages[page]?.actor : undefined;
  if (may(own)) return own;
  return [...grants.actors].find(may) ?? own ?? [...grants.actors][0];
}

/** What the control host answered a command: its status, the outcome it took and the declared error of a refusal. */
export interface CommandAnswer {
  status: number;
  outcome: string;
  accepted: boolean;
  error?: string;
}

/**
 * Sends `command` with `input` to the control host under `base`. Resolves with the outcome the
 * control host answered, accepting (2xx) or refusing; rejects with a ControlHostError when no
 * answer came or the answer names no outcome (an unmet obligation, a refused grant).
 */
export async function liveCommand(base: string, command: string, input: Record<string, Json>, header: string, fetchImpl: typeof fetch = fetch): Promise<CommandAnswer> {
  const url = `${base}commands/${command.split('.').pop()}`;
  let res: Response;
  try {
    res = await fetchImpl(url, { method: 'POST', headers: { accept: 'application/json', 'content-type': 'application/json', 'X-Weft-Caller': header }, body: JSON.stringify(input) });
  } catch (e) {
    throw new ControlHostError(command, 0, `The control host cannot be reached for ${command}: ${(e as Error)?.message ?? e}`);
  }
  const text = await res.text();
  let body: Json;
  try {
    body = JSON.parse(text);
  } catch {
    body = undefined;
  }
  if (typeof body?.outcome !== 'string') {
    const detail = text.trim().slice(0, 300);
    throw new ControlHostError(command, res.status, `The control host answered ${res.status} for ${command}${detail ? `: ${detail}` : '.'}`);
  }
  return { status: res.status, outcome: body.outcome, accepted: res.ok, error: typeof body.error === 'string' ? body.error : undefined };
}
