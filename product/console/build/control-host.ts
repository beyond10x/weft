// The live data source at dev and preview time (website/docs/run/consoles.md, "Read from a
// control host"). With WEFT_CONTROL_URL set, the server of the consoles (`vite` dev, and
// `npm run preview`, which is e2e/server.mjs) forwards every request under /weft/ to that control
// host, so the browser calls only its own origin, and puts a config element into each page that
// turns the console's reads to the control host (src/renderer/live.ts). WEFT_CONTROL_CALLER, a JSON
// object of caller attributes (principal_id, tenant_id, account_id, scope_id), signs the console in
// as that caller; without it the fixture actor's attributes are used. Without WEFT_CONTROL_URL
// nothing changes: no proxy, no element, the fixtures answer. Node runs this file directly
// (e2e/server.mjs imports it), so it uses only syntax Node can strip.

import { request as httpRequest } from 'node:http';
import type { IncomingMessage, ServerResponse } from 'node:http';
import { request as httpsRequest } from 'node:https';
import type { Plugin } from 'vite';

/** The path the servers forward to the control host: its routes `/weft/views/…` and `/weft/commands/…`. */
export const CONTROL_PATH = '/weft/';
/** The id of the element that carries the live config into a page (src/renderer/live.ts reads it). */
export const LIVE_CONFIG_ID = 'weft-control';

export interface ControlHost {
  url: URL;
  caller: Record<string, string>;
}

/** The control host from WEFT_CONTROL_URL and WEFT_CONTROL_CALLER; undefined when the URL is unset or empty. */
export function controlHostFromEnv(env: Record<string, string | undefined> = process.env): ControlHost | undefined {
  const raw = env.WEFT_CONTROL_URL?.trim();
  if (!raw) return undefined;
  let url: URL;
  try {
    url = new URL(raw);
  } catch {
    throw new Error(`WEFT_CONTROL_URL is not a URL: ${raw}`);
  }
  if (url.protocol !== 'http:' && url.protocol !== 'https:') throw new Error(`WEFT_CONTROL_URL must be http:// or https://, not ${url.protocol}`);
  const caller: Record<string, string> = {};
  const rawCaller = env.WEFT_CONTROL_CALLER?.trim();
  if (rawCaller) {
    let parsed: unknown;
    try {
      parsed = JSON.parse(rawCaller);
    } catch {
      throw new Error('WEFT_CONTROL_CALLER is not JSON');
    }
    if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) throw new Error('WEFT_CONTROL_CALLER must be a JSON object of caller attributes');
    for (const [k, v] of Object.entries(parsed)) {
      if (typeof v !== 'string') throw new Error(`WEFT_CONTROL_CALLER: the attribute ${k} must be a string`);
      caller[k] = v;
    }
  }
  return { url, caller };
}

/** `html` with the live config element before `</head>`. `<` is escaped, so no value can end the element. */
export function injectLive(html: string, host: ControlHost): string {
  const json = JSON.stringify({ base: CONTROL_PATH, caller: host.caller }).replace(/</g, '\\u003c');
  const tag = `<script type="application/json" id="${LIVE_CONFIG_ID}">${json}</script>`;
  return html.includes('</head>') ? html.replace('</head>', `${tag}</head>`) : `${tag}${html}`;
}

const HOP_BY_HOP = new Set(['connection', 'keep-alive', 'proxy-connection', 'transfer-encoding', 'upgrade', 'te', 'trailer']);

/** Forwards one request to the control host and streams its answer back; 502 with the reason when it cannot be reached. */
export function proxyToControl(req: IncomingMessage, res: ServerResponse, host: ControlHost): void {
  forward(req, res, host.url, req.url ?? '/', `The control host at ${host.url.origin}`);
}

/**
 * Forwards one request to `path` below `base` and streams the answer back. When `base` cannot be
 * reached: 502 with `<label> cannot be reached: <reason>` and the header `x-weft-unreachable: 1`,
 * which tells the page that the service did not answer (not that it answered 502).
 */
export function forward(req: IncomingMessage, res: ServerResponse, base: URL, path: string, label: string): void {
  const prefix = base.pathname.replace(/\/+$/, '');
  const target = new URL(`${prefix}${path}`, base.origin);
  const headers: Record<string, string | string[]> = {};
  for (const [k, v] of Object.entries(req.headers)) if (v !== undefined && !HOP_BY_HOP.has(k) && k !== 'host') headers[k] = v;
  const send = target.protocol === 'https:' ? httpsRequest : httpRequest;
  const upstream = send(target, { method: req.method, headers }, (answer) => {
    const out: Record<string, string | string[]> = {};
    for (const [k, v] of Object.entries(answer.headers)) if (v !== undefined && !HOP_BY_HOP.has(k)) out[k] = v;
    res.writeHead(answer.statusCode ?? 502, out);
    answer.pipe(res);
  });
  upstream.setTimeout(30_000, () => upstream.destroy(new Error('no answer within 30 s')));
  upstream.on('error', (e: NodeJS.ErrnoException) => {
    if (!res.headersSent) res.writeHead(502, { 'content-type': 'text/plain; charset=utf-8', 'x-weft-unreachable': '1' });
    res.end(`${label} cannot be reached: ${e.code ?? e.message}`);
  });
  req.pipe(upstream);
}

/** The Vite dev server's side: the proxy of /weft/ and the config element in each page. No effect on `vite build`. */
export function controlHostPlugin(env: Record<string, string | undefined> = process.env): Plugin {
  let host: ControlHost | undefined;
  return {
    name: 'weft-control-host',
    apply: 'serve',
    configResolved() {
      host = controlHostFromEnv(env);
    },
    configureServer(server) {
      const to = host;
      if (!to) return;
      server.middlewares.use((req, res, next) => (req.url?.startsWith(CONTROL_PATH) ? proxyToControl(req, res, to) : next()));
      server.httpServer?.once('listening', () => server.config.logger.info(`  reads from the control host ${to.url.origin} (proxied under ${CONTROL_PATH})`));
    },
    transformIndexHtml(html) {
      return host ? injectLive(html, host) : html;
    },
  };
}
