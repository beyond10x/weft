// Self-tests of the harness, on fixed shapes, no console: the gate probes find what they exist for,
// the one-call read gives what the separate checks give, the browser sees only the committed fonts
// (`fonts.ts`), the load shift follows its formula, the ratchet fails on each of its cases, and the
// core imports nothing from the console's source (only the adapter knows the consoles,
// ui-iteration-loop § 1).

import { readFileSync, readdirSync } from 'node:fs';
import { join } from 'node:path';
import { expect, test } from '@playwright/test';
import type { Required } from './adapter.ts';
import { UX } from './adapter.ts';
import { axe, gatesHere, layoutFailures, visibilityFailures } from './page.ts';
import { loadShift, loadingRecorder } from './probe.ts';
import { TOLERANCES, check, checkAgainstMain, update } from './ratchet.ts';
import type { Baseline } from './ratchet.ts';

const SHAPES: { name: string; width: number; height: number; html: string; required: Required[]; expect: RegExp[] }[] = [
  {
    name: 'a fixed-width box wider than the screen',
    width: 390,
    height: 844,
    html: '<body style="margin:0"><main><div id="wide" style="width:420px">a fixed-width box</div></main></body>',
    required: [],
    expect: [/^document /, /^viewport div#wide/],
  },
  {
    name: 'text cut off without its full value, and the same text with a title',
    width: 390,
    height: 844,
    html:
      '<body style="margin:0;font:16px/20px sans-serif"><main>' +
      '<div id="bare" style="width:80px;overflow:hidden;white-space:nowrap;text-overflow:ellipsis">orders-db-replica-east</div>' +
      '<div id="titled" title="orders-db-replica-east" style="width:80px;overflow:hidden;white-space:nowrap;text-overflow:ellipsis">orders-db-replica-east</div>' +
      '</main></body>',
    required: [],
    expect: [/^cut div#bare/],
  },
  {
    name: 'a table that scrolls sideways with no cue and no Tab stop',
    width: 390,
    height: 844,
    html:
      '<body style="margin:0"><main><div id="bare" style="overflow-x:auto;scrollbar-width:none;width:300px"><table><tr><td style="white-space:nowrap">' +
      'a row much wider than its box, wider than three hundred pixels for sure</td></tr></table></div>' +
      '<div id="cued" data-overflow="end" tabindex="0" style="overflow-x:auto;scrollbar-width:none;width:300px"><table><tr><td style="white-space:nowrap">' +
      'a row much wider than its box, wider than three hundred pixels for sure</td></tr></table></div></main></body>',
    required: [],
    expect: [/^scroll div#bare.*no visible cue/, /^scroll div#bare.*not reachable by keyboard/],
  },
  {
    name: 'an account menu covered, one outside, one shown',
    width: 400,
    height: 300,
    html:
      '<body style="margin:0"><header style="position:sticky;top:0;height:48px">' +
      '<button id="covered" style="position:absolute;top:8px;left:300px">Account</button>' +
      '<div style="position:absolute;top:0;left:280px;width:120px;height:48px;background:#fff"></div>' +
      '<button id="out" style="position:absolute;top:310px;left:10px">Out</button>' +
      '<button id="shown" style="position:absolute;top:8px;left:10px">Menu</button></header></body>',
    required: ['covered', 'out', 'shown'].map((id) => ({ name: id, selector: `#${id}` })),
    expect: [/^covered covered at/, /^out outside the viewport/],
  },
];

for (const shape of SHAPES) {
  test(`L2 self-test: ${shape.name}`, async ({ page }) => {
    await page.setViewportSize({ width: shape.width, height: shape.height });
    await page.setContent(shape.html);
    for (const scroll of [null, 'end', 'top'] as const) {
      const one = await gatesHere(page, shape.required, scroll);
      expect(one, `scroll ${scroll}: the one-call read gives what the separate checks give`).toEqual({
        layout: await layoutFailures(page),
        visibility: await visibilityFailures(page, shape.required),
      });
      const lines = [...one.layout, ...one.visibility];
      for (const want of shape.expect) expect(lines.some((l) => want.test(l)), `scroll ${scroll}: ${want} in ${JSON.stringify(lines)}`).toBe(true);
      expect(lines.length, `scroll ${scroll}: nothing else in ${JSON.stringify(lines)}`).toBe(shape.expect.length);
    }
  });
}

test('L2 self-test: gate 5 finds a colour pair that fails contrast', async ({ page }) => {
  await page.setContent('<!doctype html><html lang="en"><head><title>t</title></head><body><main><h1>Title</h1><p style="color:#bbb;background:#fff">faint text</p></main></body></html>');
  const ids = (await axe(page)).filter((v) => v.impact === 'serious' || v.impact === 'critical').map((v) => v.id);
  expect(ids).toContain('color-contrast');
});

test('fonts self-test: the browser renders every family with the committed fonts only, the same on every machine', async ({ page }) => {
  // A family installed on one machine only (Inter here, not on the forge), the generic families,
  // and a family no machine has: each resolves to a committed font, never to a system font.
  const families = ['Inter', 'system-ui', 'sans-serif', 'serif', 'Roboto', 'no such family', 'monospace', "'JetBrains Mono', ui-monospace, monospace"];
  await page.setContent(
    `<body>${families.map((f, i) => `<p id="f${i}" style="font-family:${f.replace(/"/g, '&quot;')}">1,088.64 Width</p>`).join('')}</body>`,
  );
  const cdp = await page.context().newCDPSession(page);
  await cdp.send('DOM.enable');
  await cdp.send('CSS.enable');
  const { root } = await cdp.send('DOM.getDocument');
  const used: string[] = [];
  for (let i = 0; i < families.length; i += 1) {
    const { nodeId } = await cdp.send('DOM.querySelector', { nodeId: root.nodeId, selector: `#f${i}` });
    const { fonts } = await cdp.send('CSS.getPlatformFontsForNode', { nodeId });
    used.push(`${families[i]}: ${fonts.map((f) => f.familyName).join(', ')}`);
  }
  const mono = new Set([6, 7]);
  expect(used).toEqual(families.map((f, i) => `${f}: ${mono.has(i) ? 'DejaVu Sans Mono' : 'DejaVu Sans'}`));
});

test('L3 self-test: the load shift is the moved share of the viewport times the farthest move, from the loading state', async ({ page }) => {
  await page.setViewportSize({ width: 400, height: 300 });
  await page.setContent('<body style="margin:0"><div id="s" class="skeleton" style="height:50px"></div><p id="p" style="margin:0;height:50px;width:400px">row</p></body>');
  expect(await page.evaluate(loadShift), 'no loading state recorded').toBe(0);
  await page.evaluate(loadingRecorder, '.skeleton');
  await page.waitForFunction(() => !!(window as unknown as { __uxLoading?: unknown }).__uxLoading);
  await page.evaluate(() => {
    const s = document.getElementById('s')!;
    s.className = '';
    s.style.height = '150px';
  });
  // The paragraph moved 100 px down: 6 + 6 of 37 grid rows before and after, times 100 / 400.
  expect(await page.evaluate(loadShift)).toBe(Math.round((12 / 37) * (100 / 400) * 1000) / 1000);
  expect(await page.evaluate(loadShift), 'read once').toBe(0);
});

const entry = (value: number, key = 'screen_only.actions') => ({ value, tolerance: key === 'layout_shift' ? TOLERANCES.layout_shift : TOLERANCES.counts });
const baseline = (value: number, extra: Record<string, unknown> = {}): Baseline => ({
  about: '',
  scenarios: { task: { 'screen_only.actions': { ...entry(value), ...extra } } },
  tolerances: TOLERANCES,
});

test('ratchet self-test: worse, improved and not taken, missing, worse than origin/main without a decision', () => {
  expect(check(baseline(3), { task: { 'screen_only.actions': 3 } })).toEqual([]);
  expect(check(baseline(3), { task: { 'screen_only.actions': 4 } }).map((v) => v.kind)).toEqual(['worse']);
  expect(check(baseline(3), { task: { 'screen_only.actions': 2 } }).map((v) => v.kind)).toEqual(['improved-not-taken']);
  expect(check(baseline(3), { task: {} }).map((v) => v.kind)).toEqual(['missing']);
  expect(check(baseline(3), { task: { 'screen_only.actions': 3, 'screen_only.looks': 5 } }).map((v) => v.kind)).toEqual(['missing']);
  expect(check({ ...baseline(3), scenarios: { task: { 'screen_only.actions': { value: 3, tolerance: 2 } } } }, { task: { 'screen_only.actions': 3 } }).map((v) => v.kind)).toEqual(['bad-baseline']);
  expect(checkAgainstMain(baseline(4), baseline(3)).map((v) => v.kind)).toEqual(['worse-without-decision']);
  expect(checkAgainstMain(baseline(4, { decision: 'R-01' }), baseline(3))).toEqual([]);
  expect(checkAgainstMain(baseline(3), baseline(4))).toEqual([]);
  expect(update({ task: { 'screen_only.actions': 4 } }, baseline(4, { decision: 'R-01' })).scenarios.task!['screen_only.actions']).toEqual({ ...entry(4), decision: 'R-01' });
});

test('the core imports nothing from the console: only the adapter reads the console, and only its documents and fixtures', () => {
  const offenders: string[] = [];
  for (const file of readdirSync(UX).filter((f) => f.endsWith('.ts'))) {
    const source = readFileSync(join(UX, file), 'utf8');
    for (const m of source.matchAll(/^import[^'"]*['"]([^'"]+)['"]/gm)) {
      const from = m[1]!;
      if (from.startsWith('.') && !from.startsWith('./')) offenders.push(`${file}: imports ${from}`);
    }
    // This file names the directories in the pattern below, and only there.
    if (file !== 'adapter.ts' && file !== 'selftest.spec.ts' && /\.\.\/(src|build|ui)\b|'ui'|"ui"/.test(source)) offenders.push(`${file}: names the console's src, build or ui directory`);
  }
  expect(offenders).toEqual([]);
});
