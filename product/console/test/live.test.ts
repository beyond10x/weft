// The live data source (story console-live-control-host): the console's reads against a control
// host (src/renderer/live.ts) and the dev and preview servers' side of it (build/control-host.ts):
// the base URL from WEFT_CONTROL_URL, the config element put into each page, and the proxy of
// /weft/ to the control host. The control host is the recorded stub of e2e/live-stub.ts on
// loopback; nothing here leaves the machine.

import { createServer } from 'node:http';
import type { AddressInfo } from 'node:net';
import type { Server } from 'node:http';
import { join } from 'node:path';
import { createServer as createViteServer } from 'vite';
import { afterAll, beforeAll, describe, expect, it } from 'vitest';
import { CONSOLE } from '../build/bundle.ts';
import { CONTROL_PATH, controlHostFromEnv, controlHostPlugin, injectLive, proxyToControl } from '../build/control-host.ts';
import { ControlHostError, callerHeader, commandActor, liveCommand, liveRead, parseLiveConfig, readerActor } from '../src/renderer/live.ts';
import { grantsOf } from '../src/renderer/grants.ts';
import type { Doc, Json, ModelMeta } from '../src/renderer/types.ts';
import { LIVE_CALLER, LIVE_FORMATION, LIVE_LINK, LIVE_NODE, RECORDED, closedPort, startControlStub } from '../e2e/live-stub.ts';
import type { ControlStub } from '../e2e/live-stub.ts';

const model: ModelMeta = {
  system: 'weft',
  enums: {},
  commands: {},
  views: {
    'weft.infrastructure.Nodes': { params: [], fields: ['node_id', 'name'] },
    'weft.inventory.NodeDevices': { params: ['node_id'], fields: ['device_id', 'node_id'] },
    'weft.metering.CostRollup': { params: ['scope_id'], fields: ['meter', 'cost'] },
  },
  actors: {
    'weft.actors.ClusterOperator': { wire: 'cluster_operator', may: [], attributes: [] },
    'weft.actors.Deployer': { wire: 'deployer', may: [], attributes: ['principal_id', 'tenant_id', 'scope_id'] },
    'weft.actors.AccountAdmin': { wire: 'account_admin', may: [], attributes: ['principal_id', 'tenant_id', 'scope_id', 'account_id'] },
  },
};

let stub: ControlStub;
beforeAll(async () => { stub = await startControlStub(); });
afterAll(async () => { await stub.close(); });

describe('reads from a control host', () => {
  it('reads the rows the control host returns, with the actor and caller in X-Weft-Caller', async () => {
    const header = callerHeader(model, 'weft.actors.ClusterOperator', { principal_id: 'p', tenant_id: null, roles: ['cluster_operator'] });
    const r = await liveRead(`${stub.url}${CONTROL_PATH}`, model, 'weft.infrastructure.Nodes', {}, header);
    expect(r.rows.map((x) => x.name)).toEqual(['live-node-a', 'live-node-b']);
    expect(r.rows).toEqual(RECORDED['weft.infrastructure.Nodes']);
    expect(r.total).toBe(2);
    const seen = stub.seen.at(-1)!;
    expect(seen.path).toBe('/weft/views/Nodes');
    expect(seen.caller).toEqual({ actor: 'weft.actors.ClusterOperator', caller: {} });
  });

  it('sends the params the view declares as query, and keeps rows by the others as fixtures do', async () => {
    const r = await liveRead(`${stub.url}${CONTROL_PATH}`, model, 'weft.inventory.NodeDevices', { node_id: LIVE_NODE }, callerHeader(model, 'weft.actors.ClusterOperator', {}));
    expect(r.rows).toHaveLength(1);
    expect(stub.seen.at(-1)!.query).toEqual({ node_id: LIVE_NODE });
    const kept = await liveRead(`${stub.url}${CONTROL_PATH}`, model, 'weft.infrastructure.Nodes', { name: 'live-node-b', from: '2026-11-01' }, callerHeader(model, 'weft.actors.ClusterOperator', {}));
    expect(stub.seen.at(-1)!.query).toEqual({});
    expect(kept.rows.map((x) => x.name)).toEqual(['live-node-b']);
  });

  it('a status other than 2xx fails the read with the status and the view', async () => {
    const bad = { ...model, views: { ...model.views, 'weft.nope.Missing': { params: [], fields: [] } } };
    const err = await liveRead(`${stub.url}/elsewhere/`, bad, 'weft.nope.Missing', {}, '{}').catch((e) => e);
    expect(err).toBeInstanceOf(ControlHostError);
    expect(err.status).toBe(404);
    expect(err.message).toContain('weft.nope.Missing');
    expect(err.message).toContain('404');
  });

  it('an unreachable control host fails the read; nothing answers in its place', async () => {
    const err = await liveRead(`http://127.0.0.1:${await closedPort()}${CONTROL_PATH}`, model, 'weft.infrastructure.Nodes', {}, '{}').catch((e) => e);
    expect(err).toBeInstanceOf(ControlHostError);
    expect(err.status).toBe(0);
    expect(err.message).toContain('weft.infrastructure.Nodes');
    expect(err.message).toContain('cannot be reached');
  });

  it('the caller carries the attributes the actor declares, from the signed-in actor, without empty ones', () => {
    const actor = { ...LIVE_CALLER, roles: ['deployer', 'account_admin'] };
    expect(JSON.parse(callerHeader(model, 'weft.actors.Deployer', actor))).toEqual({
      actor: 'weft.actors.Deployer',
      caller: { principal_id: LIVE_CALLER.principal_id, tenant_id: LIVE_CALLER.tenant_id, scope_id: LIVE_CALLER.scope_id },
    });
    expect(JSON.parse(callerHeader(model, 'weft.actors.AccountAdmin', { ...actor, account_id: null })).caller).not.toHaveProperty('account_id');
  });

  it("the page's actor reads; a page without one reads as the first model actor the signed-in actor holds", () => {
    const doc = { pages: { a: { name: 'a', actor: 'weft.actors.AccountAdmin', sections: [] }, b: { name: 'b', sections: [] } } } as unknown as Doc;
    const g = grantsOf(model, { roles: ['deployer', 'account_admin'] });
    expect(readerActor(doc, 'a', g)).toBe('weft.actors.AccountAdmin');
    expect(readerActor(doc, 'b', g)).toBe('weft.actors.Deployer');
    expect(readerActor(doc, undefined, g)).toBe('weft.actors.Deployer');
  });
});

describe('commands to a control host', () => {
  const header = JSON.stringify({ actor: 'weft.actors.Deployer', caller: { scope_id: LIVE_CALLER.scope_id } });
  const input = { formation_id: LIVE_FORMATION, scope_id: LIVE_CALLER.scope_id, link_id: LIVE_LINK };

  it('posts the input as the body with the caller, and an accepting outcome is accepted', async () => {
    const own = await startControlStub();
    try {
      const a = await liveCommand(`${own.url}${CONTROL_PATH}`, 'weft.architecture.RemoveLink', input, header);
      expect(a).toEqual({ status: 202, outcome: 'removed', accepted: true, error: undefined });
      expect(own.seen.at(-1)).toEqual({ method: 'POST', path: '/weft/commands/RemoveLink', query: {}, caller: JSON.parse(header), body: input });
      // The same command again: the link is gone, so the control host refuses it.
      const again = await liveCommand(`${own.url}${CONTROL_PATH}`, 'weft.architecture.RemoveLink', input, header);
      expect(again).toEqual({ status: 404, outcome: 'unknown-link', accepted: false, error: 'weft.architecture.NoSuchLink' });
    } finally {
      await own.close();
    }
  });

  it('an answer without an outcome fails the command with the status; an unreachable control host fails it with status 0', async () => {
    const err = await liveCommand(`${stub.url}${CONTROL_PATH}`, 'weft.nope.Missing', {}, header).catch((e) => e);
    expect(err).toBeInstanceOf(ControlHostError);
    expect(err.status).toBe(404);
    expect(err.message).toContain('weft.nope.Missing');
    const down = await liveCommand(`http://127.0.0.1:${await closedPort()}${CONTROL_PATH}`, 'weft.architecture.RemoveLink', input, header).catch((e) => e);
    expect(down).toBeInstanceOf(ControlHostError);
    expect(down.status).toBe(0);
    expect(down.message).toContain('cannot be reached');
  });

  it("a command names the page's actor when it is granted the command, else the first held actor that is", () => {
    const granting: ModelMeta = {
      ...model,
      actors: {
        ...model.actors,
        'weft.actors.Deployer': { ...model.actors['weft.actors.Deployer'], may: ['weft.architecture.RemoveLink'] },
        'weft.actors.AccountAdmin': { ...model.actors['weft.actors.AccountAdmin'], may: ['weft.architecture.CreateFormation'] },
      },
    };
    const doc = { pages: { a: { name: 'a', actor: 'weft.actors.AccountAdmin', sections: [] } } } as unknown as Doc;
    const g = grantsOf(granting, { roles: ['deployer', 'account_admin'] });
    expect(commandActor(granting, doc, 'a', g, 'weft.architecture.CreateFormation')).toBe('weft.actors.AccountAdmin');
    expect(commandActor(granting, doc, 'a', g, 'weft.architecture.RemoveLink')).toBe('weft.actors.Deployer');
  });
});

describe('the dev and preview servers', () => {
  it('WEFT_CONTROL_URL turns the live source on; unset or empty, the fixtures stay', () => {
    expect(controlHostFromEnv({})).toBeUndefined();
    expect(controlHostFromEnv({ WEFT_CONTROL_URL: '' })).toBeUndefined();
    const c = controlHostFromEnv({ WEFT_CONTROL_URL: 'http://127.0.0.1:7480', WEFT_CONTROL_CALLER: JSON.stringify(LIVE_CALLER) })!;
    expect(c.url.origin).toBe('http://127.0.0.1:7480');
    expect(c.caller).toEqual(LIVE_CALLER);
    expect(controlHostFromEnv({ WEFT_CONTROL_URL: 'http://127.0.0.1:7480' })!.caller).toEqual({});
    expect(() => controlHostFromEnv({ WEFT_CONTROL_URL: 'not a url' })).toThrow(/WEFT_CONTROL_URL/);
    expect(() => controlHostFromEnv({ WEFT_CONTROL_URL: 'ftp://127.0.0.1/' })).toThrow(/WEFT_CONTROL_URL/);
    expect(() => controlHostFromEnv({ WEFT_CONTROL_URL: 'http://127.0.0.1:7480', WEFT_CONTROL_CALLER: '[1]' })).toThrow(/WEFT_CONTROL_CALLER/);
  });

  it('each page gets the config the console reads: the proxied path and the caller', () => {
    const c = controlHostFromEnv({ WEFT_CONTROL_URL: 'http://127.0.0.1:7480', WEFT_CONTROL_CALLER: JSON.stringify({ scope_id: '</script><b>' }) })!;
    const html = injectLive('<html><head><title>t</title></head><body></body></html>', c);
    const m = /<script type="application\/json" id="weft-control">([^<]*)<\/script><\/head>/.exec(html);
    expect(m).not.toBeNull();
    expect(parseLiveConfig(m![1])).toEqual({ base: CONTROL_PATH, caller: { scope_id: '</script><b>' } });
    expect(html).not.toContain('7480');
    expect(parseLiveConfig(null)).toBeUndefined();
    expect(parseLiveConfig('not json')).toBeUndefined();
  });

  it('the vite dev server proxies /weft/ and puts the config into each page; without the variable it does neither', async () => {
    const before = process.env.WEFT_CONTROL_URL;
    process.env.WEFT_CONTROL_URL = stub.url;
    const server = await createViteServer({ configFile: join(CONSOLE, 'vite.config.ts'), root: CONSOLE, server: { host: '127.0.0.1', port: 0, strictPort: false, watch: null }, optimizeDeps: { noDiscovery: true }, logLevel: 'silent' });
    try {
      await server.listen();
      const base = server.resolvedUrls!.local[0].replace(/\/$/, '');
      const html = await (await fetch(`${base}/operator/`)).text();
      expect(parseLiveConfig(/id="weft-control">([^<]*)</.exec(html)?.[1])).toEqual({ base: CONTROL_PATH, caller: {} });
      const res = await fetch(`${base}/weft/views/Nodes`, { headers: { 'X-Weft-Caller': '{"actor":"weft.actors.ClusterOperator","caller":{}}' } });
      expect((await res.json()).rows).toEqual(RECORDED['weft.infrastructure.Nodes']);
      expect(stub.seen.at(-1)!.caller).toEqual({ actor: 'weft.actors.ClusterOperator', caller: {} });
    } finally {
      await server.close();
      if (before === undefined) delete process.env.WEFT_CONTROL_URL;
      else process.env.WEFT_CONTROL_URL = before;
    }
    const off = controlHostPlugin({}) as Json;
    off.configResolved();
    expect(off.transformIndexHtml('<head></head>')).toBe('<head></head>');
  });

  describe('the proxy of /weft/', () => {
    let proxy: Server;
    let down: Server;
    let at: string;
    let atDown: string;
    const listen = (s: Server) => new Promise<string>((r) => s.listen(0, '127.0.0.1', () => r(`http://127.0.0.1:${(s.address() as AddressInfo).port}`)));
    beforeAll(async () => {
      const c = controlHostFromEnv({ WEFT_CONTROL_URL: stub.url })!;
      proxy = createServer((req, res) => proxyToControl(req, res, c));
      at = await listen(proxy);
      const d = controlHostFromEnv({ WEFT_CONTROL_URL: `http://127.0.0.1:${await closedPort()}` })!;
      down = createServer((req, res) => proxyToControl(req, res, d));
      atDown = await listen(down);
    });
    afterAll(async () => {
      await new Promise((r) => proxy.close(r));
      await new Promise((r) => down.close(r));
    });

    it('forwards path, query and X-Weft-Caller, and answers what the control host answers', async () => {
      const res = await fetch(`${at}/weft/views/NodeDevices?node_id=${LIVE_NODE}`, { headers: { 'X-Weft-Caller': '{"actor":"weft.actors.ClusterOperator","caller":{}}' } });
      expect(res.status).toBe(200);
      expect((await res.json()).rows).toHaveLength(1);
      const seen = stub.seen.at(-1)!;
      expect(seen.path).toBe('/weft/views/NodeDevices');
      expect(seen.query).toEqual({ node_id: LIVE_NODE });
      expect(seen.caller).toEqual({ actor: 'weft.actors.ClusterOperator', caller: {} });
    });

    it('answers 502 with the reason when the control host cannot be reached', async () => {
      const res = await fetch(`${atDown}/weft/views/Nodes`);
      expect(res.status).toBe(502);
      expect(await res.text()).toMatch(/cannot be reached/);
    });
  });
});
