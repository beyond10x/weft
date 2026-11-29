// Reads from a running control host (live mode). The server of the consoles puts a config element
// into the page when WEFT_CONTROL_URL is set (build/control-host.ts) and proxies `<base>` to the
// control host; then every read is `GET <base>views/<View>?<params>`, answered `{"rows": [...]}`
// (the response schema `<view>.Response` of the control host's OpenAPI document), and names the
// reading actor in `X-Weft-Caller: {"actor": "<qualified actor>", "caller": {...}}`. A read the
// control host does not answer fails; nothing answers it from the fixtures.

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
