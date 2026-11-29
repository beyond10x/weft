// The consoles on a control host (story console-live-control-host): `npm run preview`
// (e2e/server.mjs) started with WEFT_CONTROL_URL proxies /weft/ to the control host, and the
// pages read their views from it, each request naming the page's actor in X-Weft-Caller. The
// control host is the recorded stub of e2e/live-stub.ts on loopback; a second console points at
// a loopback port nothing listens on and shows the failed state, never the fixture rows.

import { expect, test } from '@playwright/test';
import type { Page } from '@playwright/test';
import { spawn } from 'node:child_process';
import type { ChildProcess } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { LIVE_CALLER, LIVE_FORMATION, LIVE_LINK, LIVE_NODE, LIVE_SPARE, closedPort, startControlStub } from './live-stub.ts';
import type { ControlStub } from './live-stub.ts';

const CONSOLE = fileURLToPath(new URL('..', import.meta.url));
const DIST = fileURLToPath(new URL('../../../target/console/dist', import.meta.url));
/** The short id of a fixture node (ui/fixtures/operator/infrastructure.yaml), shown on the fixture Nodes page. */
const FIXTURE_NODE = '531fdf41';

/** Starts `node e2e/server.mjs` on a free port with `env`; resolves with its base URL once it serves. */
async function serveConsole(env: Record<string, string>): Promise<{ url: string; proc: ChildProcess; log: () => string }> {
  const port = await closedPort();
  const proc = spawn(process.execPath, ['e2e/server.mjs', String(port), DIST], { cwd: CONSOLE, env: { ...process.env, ...env }, stdio: ['ignore', 'pipe', 'pipe'] });
  let out = '';
  proc.stdout!.on('data', (d) => { out += String(d); });
  proc.stderr!.on('data', (d) => { out += String(d); });
  const url = `http://127.0.0.1:${port}`;
  for (let i = 0; i < 100; i++) {
    if (proc.exitCode !== null) throw new Error(`console server exited ${proc.exitCode}: ${out}`);
    const ok = await fetch(`${url}/`).then((r) => r.ok, () => false);
    if (ok) return { url, proc, log: () => out };
    await new Promise((r) => setTimeout(r, 50));
  }
  proc.kill();
  throw new Error(`console server did not serve within 5 s: ${out}`);
}

let stub: ControlStub;
let live: Awaited<ReturnType<typeof serveConsole>>;
let down: Awaited<ReturnType<typeof serveConsole>>;

test.beforeAll(async () => {
  stub = await startControlStub();
  live = await serveConsole({ WEFT_CONTROL_URL: stub.url, WEFT_CONTROL_CALLER: JSON.stringify(LIVE_CALLER) });
  down = await serveConsole({ WEFT_CONTROL_URL: `http://127.0.0.1:${await closedPort()}` });
});

test.afterAll(async () => {
  live?.proc.kill();
  down?.proc.kill();
  await stub?.close();
});

async function settled(page: Page) {
  await expect(page.locator('#page-title')).toBeVisible();
  await expect(page.locator('[aria-busy="true"], .skeleton')).toHaveCount(0);
}

const viewRequests = (last: string) => stub.seen.filter((s) => s.path === `/weft/views/${last}`);

test('operator nodes: the rows the control host returns, not the fixture rows', async ({ page }) => {
  await page.goto(`${live.url}/operator/#/nodes`);
  await settled(page);
  // The list shows a node by its short id, zone and pool (ui/operator.ui.yaml, page nodes).
  const table = page.locator('main table').first();
  await expect(table).toContainText(LIVE_NODE.slice(0, 8));
  await expect(table).toContainText('live-zone');
  await expect(table).toContainText('live-pool');
  await expect(table.locator('tbody tr')).toHaveCount(2);
  await expect(page.locator('main')).not.toContainText(FIXTURE_NODE);
  await expect(page.locator('main')).not.toContainText('zone-a');
  await expect(page.locator('.topbar-env')).toHaveText('Control host');
  const nodes = viewRequests('Nodes');
  expect(nodes.length).toBeGreaterThan(0);
  expect(nodes[0].caller).toEqual({ actor: 'weft.actors.ClusterOperator', caller: {} });
});

test('operator node detail: the devices of the node from the control host', async ({ page }) => {
  await page.goto(`${live.url}/operator/#/nodes/detail/${LIVE_NODE}`);
  await settled(page);
  // Only the NodeDevices row carries the class gpu-live and the model accel-live.
  await expect(page.locator('main')).toContainText('gpu-live');
  await expect(page.locator('main')).toContainText('accel-live');
  await expect(page.locator('main')).not.toContainText('accel-80g');
  const asked = viewRequests('NodeDevices');
  expect(asked.length).toBeGreaterThan(0);
  expect(asked[0].query).toEqual({ node_id: LIVE_NODE });
});

test('operator overview: the counts of the control host', async ({ page }) => {
  await page.goto(`${live.url}/operator/#/overview`);
  await settled(page);
  const tile = (label: string) => page.locator('.metric', { has: page.locator('.metric-label', { hasText: new RegExp(`^${label}$`) }) }).locator('.metric-value');
  await expect(tile('Nodes')).toHaveText('2');
  await expect(tile('Node pools')).toHaveText('1');
  await expect(tile('Tenants')).toHaveText('0');
});

test('account formations and workloads: the caller scope of the signed-in actor', async ({ page }) => {
  await page.goto(`${live.url}/account/#/formations`);
  await settled(page);
  await expect(page.locator('main')).toContainText('live-formation');
  await expect(page.locator('main')).not.toContainText('storefront');
  const formations = viewRequests('Formations');
  expect(formations.length).toBeGreaterThan(0);
  expect(formations.at(-1)!.query).toEqual({ scope_id: LIVE_CALLER.scope_id });
  expect(formations.map((f) => f.caller?.actor)).toContain('weft.actors.AccountAdmin');
  const admin = formations.find((f) => f.caller?.actor === 'weft.actors.AccountAdmin')!;
  expect(admin.caller?.caller).toEqual(LIVE_CALLER);

  await page.goto(`${live.url}/account/#/workloads`);
  await settled(page);
  await expect(page.locator('main')).toContainText('live-formation/production/live-web');
  await expect(page.locator('main')).not.toContainText('storefront/production/api');
  const workloads = viewRequests('WorkloadList');
  expect(workloads.length).toBeGreaterThan(0);
  // weft.actors.Deployer declares principal_id, tenant_id and scope_id, not account_id.
  const deployer = { principal_id: LIVE_CALLER.principal_id, tenant_id: LIVE_CALLER.tenant_id, scope_id: LIVE_CALLER.scope_id };
  expect(workloads.at(-1)!.caller).toEqual({ actor: 'weft.actors.Deployer', caller: deployer });
});

test('an unreachable control host: the failed state, never the fixture rows', async ({ page }) => {
  await page.goto(`${down.url}/operator/#/nodes`);
  await expect(page.locator('#page-title')).toBeVisible();
  const failed = page.getByRole('alert').filter({ hasText: 'This section could not load' });
  await expect(failed.first()).toBeVisible();
  await expect(failed.first()).toContainText('weft.infrastructure.Nodes');
  await expect(failed.first()).toContainText('cannot be reached');
  await expect(page.locator('main')).not.toContainText(FIXTURE_NODE);
  await expect(page.locator('main')).not.toContainText('zone-a');
  await expect(page.locator('.topbar-env')).toHaveText('Control host');
});

// ── The formation pages on a control host (story formation-edit-commands) ────────────────────

/** The section titled `title` on the page. */
const section = (page: Page, title: string) => page.locator('section.card', { has: page.getByRole('heading', { name: new RegExp(`^${title}`) }) });

/** The caller attributes weft.actors.Deployer declares, as the console sends them. */
const DEPLOYER = { actor: 'weft.actors.Deployer', caller: { principal_id: LIVE_CALLER.principal_id, tenant_id: LIVE_CALLER.tenant_id, scope_id: LIVE_CALLER.scope_id } };

test('account formation pages: the workloads, links and border of the control host', async ({ page }) => {
  await page.goto(`${live.url}/account/#/formations/detail/${LIVE_FORMATION}`);
  await settled(page);
  await expect(page.getByText('This section could not load')).toHaveCount(0);
  await expect(section(page, 'Workloads')).toContainText('live-web');
  expect(viewRequests('FormationWorkloads').at(-1)!.query).toEqual({ formation_id: LIVE_FORMATION });

  await page.goto(`${live.url}/account/#/formations/network/${LIVE_FORMATION}`);
  await settled(page);
  await expect(page.getByText('This section could not load')).toHaveCount(0);
  await expect(section(page, 'Links between components')).toContainText('live-store');
  await expect(section(page, 'Border routes')).toContainText('live.example.test');
  expect(viewRequests('FormationLinks').at(-1)!.query).toEqual({ formation_id: LIVE_FORMATION });
  expect(viewRequests('FormationBorder').at(-1)!.query).toEqual({ formation_id: LIVE_FORMATION });
});

/** A control host and a console of this test's own: a command changes only their rows. */
async function own(): Promise<{ stub: ControlStub; console: Awaited<ReturnType<typeof serveConsole>>; close: () => Promise<void> }> {
  const s = await startControlStub();
  const c = await serveConsole({ WEFT_CONTROL_URL: s.url, WEFT_CONTROL_CALLER: JSON.stringify(LIVE_CALLER) });
  return { stub: s, console: c, close: async () => { c.proc.kill(); await s.close(); } };
}

/** Opens the row menu of the row labelled `row` in `of`, chooses Remove and confirms it. */
async function removeRow(page: Page, of: ReturnType<typeof section>, row: string) {
  await of.getByRole('button', { name: new RegExp(`^Actions for ${row}`) }).click();
  await page.getByRole('menuitem', { name: 'Remove' }).click();
  await page.getByRole('dialog').getByRole('button', { name: 'Remove' }).click();
}

test('account formation network: Remove on a link removes it on the control host and the list no longer shows it', async ({ page }) => {
  const o = await own();
  try {
    await page.goto(`${o.console.url}/account/#/formations/network/${LIVE_FORMATION}`);
    await settled(page);
    const links = section(page, 'Links between components');
    await expect(links).toContainText('live-store');
    await removeRow(page, links, 'live-web');
    await expect(links).toContainText('No component calls another.');
    await expect(links).not.toContainText('live-store');
    expect(o.stub.seen.filter((s) => s.method === 'POST')).toEqual([
      { method: 'POST', path: '/weft/commands/RemoveLink', query: {}, caller: DEPLOYER, body: { formation_id: LIVE_FORMATION, scope_id: LIVE_CALLER.scope_id, link_id: LIVE_LINK } },
    ]);
  } finally {
    await o.close();
  }
});

test('account formation detail: Remove on a component removes it on the control host; a linked one is refused and stays', async ({ page }) => {
  const o = await own();
  try {
    await page.goto(`${o.console.url}/account/#/formations/detail/${LIVE_FORMATION}`);
    await settled(page);
    const components = section(page, 'Components');
    await expect(components).toContainText('live-spare');
    await removeRow(page, components, 'live-spare');
    await expect(components).not.toContainText('live-spare');
    await removeRow(page, components, 'live-web');
    await expect(page.locator('.toast').filter({ hasText: 'linked' })).toBeVisible();
    await expect(components).toContainText('live-web');
    const sent = o.stub.seen.filter((s) => s.method === 'POST');
    expect(sent.map((s) => [s.path, s.body?.component_id])).toEqual([
      ['/weft/commands/RemoveComponent', LIVE_SPARE],
      ['/weft/commands/RemoveComponent', expect.any(String)],
    ]);
    expect(sent.map((s) => s.caller)).toEqual([DEPLOYER, DEPLOYER]);
  } finally {
    await o.close();
  }
});
