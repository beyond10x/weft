// The services the model gateway page reads besides the control host (website/docs/run/consoles.md,
// "The model gateway page"): the model gateway (WEFT_GATEWAY_URL, its `GET /models`) and the
// credential pool (WEFT_POOL_URL, its `GET /views/<View>`). The server of the consoles (`vite`
// dev, and `npm run preview`, which is e2e/server.mjs) forwards `/gateway/…` and `/pool/…` to
// them without the prefix, so the browser calls only its own origin, and puts a config element
// into each page with the proxied path and the address to show (src/hosts/gateway-data.ts reads
// it). The proxy forwards GET and HEAD only: the console reads and never changes the pool or
// invokes a model. Without either variable nothing changes. Node runs this file directly
// (e2e/server.mjs imports it), so it uses only syntax Node can strip.

import type { IncomingMessage, ServerResponse } from 'node:http';
import type { Plugin } from 'vite';
import { forward } from './control-host.ts';

/** The path each service is forwarded under. */
export const SERVICE_PATHS = { gateway: '/gateway/', pool: '/pool/' } as const;
/** The id of the element that carries the services config into a page. */
export const SERVICES_CONFIG_ID = 'weft-services';

export type ServiceName = keyof typeof SERVICE_PATHS;

export interface Service {
  name: ServiceName;
  url: URL;
  /** The path the console's server forwards to it, such as `/gateway/`. */
  path: string;
}

export type Services = Partial<Record<ServiceName, Service>>;

const VARIABLES: Record<ServiceName, string> = { gateway: 'WEFT_GATEWAY_URL', pool: 'WEFT_POOL_URL' };

/** The services from WEFT_GATEWAY_URL and WEFT_POOL_URL; a variable unset or empty names none. */
export function servicesFromEnv(env: Record<string, string | undefined> = process.env): Services {
  const out: Services = {};
  for (const name of Object.keys(VARIABLES) as ServiceName[]) {
    const variable = VARIABLES[name];
    const raw = env[variable]?.trim();
    if (!raw) continue;
    let url: URL;
    try {
      url = new URL(raw);
    } catch {
      throw new Error(`${variable} is not a URL: ${raw}`);
    }
    if (url.protocol !== 'http:' && url.protocol !== 'https:') throw new Error(`${variable} must be http:// or https://, not ${url.protocol}`);
    out[name] = { name, url, path: SERVICE_PATHS[name] };
  }
  return out;
}

/** The address a page shows for a service: its URL without a trailing slash. */
export const addressOf = (s: Service): string => s.url.href.replace(/\/+$/, '');

/** `html` with the services config element before `</head>`; unchanged when no service is named. */
export function injectServices(html: string, services: Services): string {
  const config: Record<string, { base: string; address: string }> = {};
  for (const s of Object.values(services)) if (s) config[s.name] = { base: s.path, address: addressOf(s) };
  if (!Object.keys(config).length) return html;
  const json = JSON.stringify(config).replace(/</g, '\\u003c');
  const tag = `<script type="application/json" id="${SERVICES_CONFIG_ID}">${json}</script>`;
  return html.includes('</head>') ? html.replace('</head>', `${tag}</head>`) : `${tag}${html}`;
}

/** The service a request path goes to; undefined for every other path. */
export function serviceFor(services: Services, path: string | undefined): Service | undefined {
  return Object.values(services).find((s) => s && path?.startsWith(s.path));
}

/** Forwards one GET or HEAD to the service without its prefix; 405 for any other method, nothing sent. */
export function proxyToService(req: IncomingMessage, res: ServerResponse, service: Service): void {
  if (req.method !== 'GET' && req.method !== 'HEAD') {
    res.writeHead(405, { allow: 'GET, HEAD', 'content-type': 'text/plain; charset=utf-8' });
    res.end(`The console reads the ${service.name} and sends it no ${req.method}.`);
    return;
  }
  const rest = (req.url ?? '/').slice(service.path.length - 1);
  forward(req, res, service.url, rest, `The ${service.name} at ${addressOf(service)}`);
}

/** The Vite dev server's side: the proxy of each named service and the config element. No effect on `vite build`. */
export function servicesPlugin(env: Record<string, string | undefined> = process.env): Plugin {
  let services: Services = {};
  return {
    name: 'weft-services',
    apply: 'serve',
    configResolved() {
      services = servicesFromEnv(env);
    },
    configureServer(server) {
      if (!Object.keys(services).length) return;
      server.middlewares.use((req, res, next) => {
        const s = serviceFor(services, req.url);
        if (s) proxyToService(req, res, s);
        else next();
      });
      server.httpServer?.once('listening', () => {
        for (const s of Object.values(services)) if (s) server.config.logger.info(`  reads the ${s.name} at ${addressOf(s)} (proxied under ${s.path})`);
      });
    },
    transformIndexHtml(html) {
      return injectServices(html, services);
    },
  };
}
