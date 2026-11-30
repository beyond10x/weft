// The model gateway page (story console-model-gateway-page): `npm run preview` (e2e/server.mjs)
// started with WEFT_CONTROL_URL, WEFT_GATEWAY_URL and WEFT_POOL_URL forwards /weft/, /gateway/ and
// /pool/ to them, and the operator console's page model_gateway reads the gateway's models, the
// pool's members and sessions and the control host's providers. Gateway and pool are the recorded
// stubs of e2e/gateway-stub.ts, the control host the one of e2e/live-stub.ts. A second console
// points the pool at a loopback port nothing listens on: that part shows its address as
// unreachable and the rest of the page still shows. A third points it at a pool from before
// cloudspec a910c53, which has no view Capacity: the page computes the capacity from its members.

import { expect, test } from '@playwright/test';
import type { Page } from '@playwright/test';
import { spawn } from 'node:child_process';
import type { ChildProcess } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { closedPort, startControlStub } from './live-stub.ts';
import type { ControlStub } from './live-stub.ts';
import { SECRET_VALUES, startGatewayStub, startOlderPoolStub, startPoolStub } from './gateway-stub.ts';
import type { ServiceStub } from './gateway-stub.ts';

const CONSOLE = fileURLToPath(new URL('..', import.meta.url));
const DIST = fileURLToPath(new URL('../../../target/console/dist', import.meta.url));
const PAGE = '/operator/#/model_gateway';

/** Starts `node e2e/server.mjs` on a free port with `env`; resolves with its base URL once it serves. */
async function serveConsole(env: Record<string, string>): Promise<{ url: string; proc: ChildProcess }> {
  const port = await closedPort();
  const proc = spawn(process.execPath, ['e2e/server.mjs', String(port), DIST], { cwd: CONSOLE, env: { ...process.env, ...env }, stdio: ['ignore', 'pipe', 'pipe'] });
  let out = '';
  proc.stdout!.on('data', (d) => { out += String(d); });
  proc.stderr!.on('data', (d) => { out += String(d); });
  const url = `http://127.0.0.1:${port}`;
  for (let i = 0; i < 100; i++) {
    if (proc.exitCode !== null) throw new Error(`console server exited ${proc.exitCode}: ${out}`);
    if (await fetch(`${url}/`).then((r) => r.ok, () => false)) return { url, proc };
    await new Promise((r) => setTimeout(r, 50));
  }
  proc.kill();
  throw new Error(`console server did not serve within 5 s: ${out}`);
}

let control: ControlStub;
let gateway: ServiceStub;
let pool: ServiceStub;
let live: Awaited<ReturnType<typeof serveConsole>>;
let poolDown: Awaited<ReturnType<typeof serveConsole>>;
let older: ServiceStub;
let olderPool: Awaited<ReturnType<typeof serveConsole>>;
let downAddress: string;

test.beforeAll(async () => {
  [control, gateway, pool, older] = await Promise.all([startControlStub(), startGatewayStub(), startPoolStub(), startOlderPoolStub()]);
  downAddress = `http://127.0.0.1:${await closedPort()}`;
  // The console's server holds the credential values in its environment, as a host might; the
  // page must not show one.
  live = await serveConsole({ ...SECRET_VALUES, WEFT_CONTROL_URL: control.url, WEFT_GATEWAY_URL: gateway.url, WEFT_POOL_URL: pool.url });
  poolDown = await serveConsole({ WEFT_CONTROL_URL: control.url, WEFT_GATEWAY_URL: gateway.url, WEFT_POOL_URL: downAddress });
  olderPool = await serveConsole({ WEFT_CONTROL_URL: control.url, WEFT_GATEWAY_URL: gateway.url, WEFT_POOL_URL: older.url });
});

test.afterAll(async () => {
  live?.proc.kill();
  poolDown?.proc.kill();
  olderPool?.proc.kill();
  await Promise.all([control?.close(), gateway?.close(), pool?.close(), older?.close()]);
});

async function settled(page: Page) {
  await expect(page.locator('#page-title')).toHaveText('Model gateway');
  await expect(page.locator('[aria-busy="true"], .skeleton')).toHaveCount(0);
}

const region = (page: Page, name: string) => page.getByRole('region', { name });
const row = (page: Page, table: string, name: string) => region(page, table).getByRole('row').filter({ hasText: name });

test('the page shows how to use the gateway, its models, capacity, members, sessions and providers', async ({ page }) => {
  await page.goto(`${live.url}${PAGE}`);
  await settled(page);
  const main = page.locator('main');

  // The gateway's address and one curl request each for a local and a remote model.
  await expect(main).toContainText(gateway.url);
  const local = page.getByRole('region', { name: 'curl request for the local model rec-local-chat@3' });
  await expect(local).toContainText(`curl -sS ${gateway.url}/invoke`);
  await expect(local).toContainText('"model": "rec-local-chat", "version": "3"');
  const remote = page.getByRole('region', { name: 'curl request for the remote model rec-hosted-large@7' });
  await expect(remote).toContainText(`curl -sS ${gateway.url}/invoke`);
  await expect(remote).toContainText('"model": "rec-hosted-large", "version": "7"');

  // Two models with their route.
  await expect(row(page, 'Models', 'rec-local-chat')).toContainText('Local runtime');
  await expect(row(page, 'Models', 'rec-hosted-large')).toContainText('Provider through the pool');

  // Capacity from the pool's view Capacity (cloudspec a910c53): 5 of 6 free, 51,000 tokens and
  // the next reset of the exhausted member, the view's row and not a sum over Members.
  const cap = row(page, 'Capacity', 'rec-hosted-large@7');
  await expect(cap).toContainText('5 of 6 free');
  await expect(cap).toContainText('51,000');
  await expect(cap).toContainText('2099-01-01 01:00 UTC');
  expect(pool.seen.some((s) => s.path === '/views/Capacity')).toBe(true);

  // Members: the secret's name, the exhausted member with its reset time, the rejected member with
  // its state and reason.
  await expect(row(page, 'Pool members', 'rec-member-1')).toContainText('REC_CREDENTIAL_ONE');
  // The provider that contributed a member (story provider-members-in-pool).
  await expect(row(page, 'Pool members', 'rec-member-1')).toContainText('rec-provider');
  await expect(row(page, 'Pool members', 'rec-member-2')).not.toContainText('rec-provider');
  await expect(row(page, 'Pool members', 'rec-member-2')).toContainText('Exhausted until 2099-01-01 01:00 UTC');
  const rejected = row(page, 'Pool members', 'rec-member-3');
  await expect(rejected).toContainText('Rejected: unauthorized');
  await expect(rejected.getByRole('cell').last()).toContainText('unauthorized');

  // Sessions: the expired one and the ended one are listed, each with its ended_reason.
  await expect(row(page, 'Sessions', 'rec-session-expired')).toContainText('Expired');
  await expect(row(page, 'Sessions', 'rec-session-expired').getByRole('cell').last()).toHaveText('expired');
  await expect(row(page, 'Sessions', 'rec-session-ended')).toContainText('Ended');
  await expect(row(page, 'Sessions', 'rec-session-held')).toContainText('Held');
  const ended = row(page, 'Sessions', 'rec-session-rejected');
  await expect(ended).toContainText('Credential rejected');
  await expect(ended.getByRole('cell').last()).toHaveText('credential_rejected');

  // Providers: the one whose secret does not resolve, with state, reason and contributions.
  const missing = row(page, 'Providers', 'rec-gpu-cloud');
  await expect(missing).toContainText('Registered');
  await expect(missing).toContainText('secret-missing');
  await expect(missing).toContainText('machines, offerings');
  await expect(row(page, 'Providers', 'rec-ready-cloud')).toContainText('rec-offering');
  const asked = control.seen.filter((s) => s.path === '/weft/providers');
  expect(asked.length).toBeGreaterThan(0);
  expect(asked.at(-1)!.caller?.actor).toBe('weft.actors.ClusterOperator');

  // No value of a secret anywhere in the page.
  const html = await page.content();
  for (const value of Object.values(SECRET_VALUES)) expect(html).not.toContain(value);
  // Nothing was sent to the gateway or the pool but a GET.
  expect([...gateway.seen, ...pool.seen].filter((s) => s.method !== 'GET')).toEqual([]);
});

// story runpod-model-presets, Acceptance 2. A control stub and a console of this test's own, so
// the start it sends is not seen by the other tests.
test('Start a model on Runpod: the provider, the model with its cost, then OK sends the start of that preset only', async ({ page }) => {
  const own = await startControlStub();
  const consoleServer = await serveConsole({ WEFT_CONTROL_URL: own.url, WEFT_GATEWAY_URL: gateway.url, WEFT_POOL_URL: pool.url });
  try {
    await page.goto(`${consoleServer.url}${PAGE}`);
    await settled(page);
    const section = page.getByRole('region', { name: 'Start a model on Runpod' });
    await section.getByRole('combobox', { name: 'Provider' }).selectOption('rec-preset-cloud');
    const models = section.getByRole('group', { name: 'Model' });
    await expect(models).toContainText('0.59 USD/hr on rec-gpu-48');
    // A preset with no GPU type in stock at or under its ceiling cannot be picked.
    await expect(models).toContainText('No GPU type in stock at or under 2.00 USD/hr');
    await expect(models.getByRole('radio', { name: /rec-large@fp8/ })).toBeDisabled();
    const ok = section.getByRole('button', { name: 'OK' });
    await expect(ok).toBeDisabled();
    await models.getByRole('radio', { name: /rec-chat@fp8/ }).check();
    await expect(section).toContainText('Starts one pod of rec-chat@fp8 on rec-gpu-48 at 0.59 USD/hr');
    expect(own.seen.filter((s) => s.method === 'POST')).toEqual([]);
    await ok.click();
    await expect(section.getByRole('status')).toHaveText('Started pod rec-pod-7 on rec-gpu-48 at 0.59 USD/hr; rec-chat@fp8 is a pod of rec-preset-cloud');
    expect(own.seen.filter((s) => s.method === 'POST')).toEqual([
      { method: 'POST', path: '/weft/providers/rec-preset-cloud/start', query: {}, caller: expect.objectContaining({ actor: 'weft.actors.ClusterOperator' }), body: { preset: 'rec-preset-a' } },
    ]);
  } finally {
    consoleServer.proc.kill();
    await own.close();
  }
});

// story gateway-probe-and-counters, Acceptance 3. A gateway stub and a console of this test's own,
// so the POSTs it sends are not seen by the other tests, which check that nothing but GET is sent.
test('"Send test request" shows the probe\'s route, status and member; the Requests section shows the counters; a POST to any other path is 405', async ({ page, request }) => {
  const own = await startGatewayStub();
  const consoleServer = await serveConsole({ WEFT_CONTROL_URL: control.url, WEFT_GATEWAY_URL: own.url, WEFT_POOL_URL: pool.url });
  try {
    await page.goto(`${consoleServer.url}${PAGE}`);
    await settled(page);

    // The Requests section from GET /stats: in flight, queued, the model_endpoint KPIs, the minutes and the recent requests.
    const requests = page.getByRole('region', { name: 'Requests', exact: true });
    await expect(requests).toContainText('In flight');
    await expect(requests).toContainText('412 ms');
    await expect(requests).toContainText('1,830 ms');
    await expect(requests).toContainText('Throttled');
    await expect(requests).toContainText('Latency p99');
    await expect(requests).toContainText('30,000 ms');
    const minute = row(page, 'Requests per minute', 'Provider through the pool').first();
    await expect(minute).toContainText('08:00 UTC');
    await expect(minute.getByRole('cell').nth(1)).toHaveText('2');
    await expect(minute.getByRole('cell').nth(3)).toHaveText('1');
    const recent = row(page, 'Recent requests', '08:00:42 UTC');
    await expect(recent).toContainText('429');
    await expect(recent).toContainText('rec-member-9');

    // The action, through the console's server, shows the recorded answer.
    expect(own.seen.filter((s) => s.method === 'POST')).toEqual([]);
    await page.getByRole('button', { name: 'Send test request to rec-hosted-large@7' }).click();
    const answer = row(page, 'Models', 'rec-hosted-large').getByRole('status');
    await expect(answer).toHaveText('200 · Provider through the pool · member rec-member-9 · 389 ms');
    expect(own.seen.filter((s) => s.method === 'POST')).toEqual([{ method: 'POST', path: '/probe', body: '{"model":"rec-hosted-large","version":"7"}' }]);
    await page.getByRole('button', { name: 'Send test request to rec-local-chat@3' }).click();
    await expect(row(page, 'Models', 'rec-local-chat').getByRole('status')).toHaveText('200 · Local runtime · 1,205 ms');
    // The page read the counters again after each probe.
    await expect.poll(() => own.seen.filter((s) => s.path === '/stats').length).toBeGreaterThanOrEqual(3);

    // The console's server forwards no other POST: 405, and nothing reaches the gateway or the pool.
    const posts = own.seen.filter((s) => s.method === 'POST').length;
    const poolPosts = () => pool.seen.filter((s) => s.method !== 'GET').length;
    const poolSeen = poolPosts();
    for (const path of ['/gateway/invoke', '/gateway/invoke_streaming', '/gateway/models', '/gateway/stats', '/gateway/probe/again', '/pool/commands/AddMember', '/pool/probe']) {
      const res = await request.post(`${consoleServer.url}${path}`, { data: { model: 'rec-hosted-large', version: '7', input: 'x' } });
      expect(res.status(), path).toBe(405);
    }
    expect(own.seen.filter((s) => s.method === 'POST').length).toBe(posts);
    expect(poolPosts()).toBe(poolSeen);
  } finally {
    consoleServer.proc.kill();
    await own.close();
  }
});

test('an older pool without the view Capacity has the capacity computed from its members', async ({ page }) => {
  await page.goto(`${olderPool.url}${PAGE}`);
  await settled(page);
  const cap = row(page, 'Capacity', 'rec-hosted-large@7');
  await expect(cap).toContainText('5 of 6 free');
  await expect(cap).toContainText('52,000');
  await expect(cap).toContainText('2099-01-01 00:00 UTC');
  await expect(page.getByRole('alert')).toHaveCount(0);
  expect(older.seen.some((s) => s.path === '/views/Capacity')).toBe(true);
  await expect(row(page, 'Pool members', 'rec-member-1')).toContainText('Available');
});

test('an unreachable pool shows its address as unreachable, and the rest of the page', async ({ page }) => {
  await page.goto(`${poolDown.url}${PAGE}`);
  await settled(page);
  const down = page.getByRole('alert').filter({ hasText: downAddress });
  await expect(down.first()).toBeVisible();
  await expect(down.first()).toContainText('unreachable');
  await expect(page.locator('main')).not.toContainText('rec-member-1');
  // The gateway and the control host still answer.
  await expect(page.getByRole('region', { name: 'curl request for the local model rec-local-chat@3' })).toBeVisible();
  await expect(row(page, 'Models', 'rec-hosted-large')).toBeVisible();
  await expect(row(page, 'Providers', 'rec-gpu-cloud')).toContainText('secret-missing');
});
