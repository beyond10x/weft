// A static file server for the built consoles (`dist/`): what the Playwright run and `npm run
// preview` serve. Usage: node e2e/server.mjs <port> <dir>
// With WEFT_CONTROL_URL set, it forwards /weft/ to that control host and puts the live config into
// each page, so the consoles read from it (build/control-host.ts); unset, it serves the files as
// they are.

import { createServer } from 'node:http';
import { readFile, stat } from 'node:fs/promises';
import { extname, join, normalize, resolve } from 'node:path';
import { CONTROL_PATH, controlHostFromEnv, injectLive, proxyToControl } from '../build/control-host.ts';

const port = Number(process.argv[2] ?? 4417);
const root = resolve(process.argv[3] ?? 'dist');
const control = controlHostFromEnv();
const TYPES = {
  '.html': 'text/html; charset=utf-8',
  '.js': 'text/javascript; charset=utf-8',
  '.css': 'text/css; charset=utf-8',
  '.svg': 'image/svg+xml',
  '.json': 'application/json',
  '.png': 'image/png',
};

createServer(async (req, res) => {
  if (control && (req.url ?? '').startsWith(CONTROL_PATH)) { proxyToControl(req, res, control); return; }
  try {
    const path = decodeURIComponent(new URL(req.url ?? '/', 'http://x').pathname);
    let file = normalize(join(root, path));
    if (!file.startsWith(root)) { res.writeHead(403).end(); return; }
    const s = await stat(file).catch(() => undefined);
    if (s?.isDirectory()) {
      if (!path.endsWith('/')) { res.writeHead(301, { location: `${path}/` }).end(); return; }
      file = join(file, 'index.html');
    }
    let body = await readFile(file);
    if (control && extname(file) === '.html') body = Buffer.from(injectLive(body.toString('utf8'), control));
    res.writeHead(200, { 'content-type': TYPES[extname(file)] ?? 'application/octet-stream', 'cache-control': 'no-store' });
    res.end(body);
  } catch {
    res.writeHead(404, { 'content-type': 'text/plain' }).end('not found');
  }
}).listen(port, '127.0.0.1', () => console.log(`serving ${root} on http://127.0.0.1:${port}/${control ? `, reads from the control host ${control.url.origin} (proxied under ${CONTROL_PATH})` : ''}`));
