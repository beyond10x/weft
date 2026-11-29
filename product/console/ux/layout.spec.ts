// L2, the layout contract: every page of both consoles, loaded fresh at each gating viewport in each
// theme and read at its top and at its end: hard gate 1 (no horizontal page scroll, nothing past its
// box, no text cut off without its full value in a title, a box that scrolls sideways shows a cue
// and takes a Tab stop), gate 2 (the always-visible elements fully in view, not covered) and gate 5
// (axe-core, the WCAG tags of ui-iteration-loop § 4: no serious or critical violation). One test per
// page, four fresh loads. The measured-only viewports are read at the top of the 1280x720 light page
// resized, recorded in `target/console/ux/pages/`, not gated. The page's moderate and minor axe nodes
// (the worst viewport and theme) go to the ratchet as `page.<app>-<page>`.

import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { expect, test as base } from '@playwright/test';
import type { BrowserContext, Page } from '@playwright/test';
import { GATING, MEASURED, NOT_READY, OUT, PAGES, READY, THEMES, alwaysVisible } from './adapter.ts';
import type { Theme, Viewport } from './adapter.ts';
import { MEASURE } from './reporter.ts';
import { assertTheme, axe, gatesHere, hermetic, nodesOf, prepare, serious, settle } from './page.ts';
import type { AxeViolation } from './page.ts';

const WAIT = { ready: READY, notReady: NOT_READY };

/**
 * One browser tab per worker that loads every page the worker runs, as a user goes from page to
 * page: the browser keeps what it compiled of the console's scripts and of axe-core between pages.
 * Every page is loaded fresh (`goto`) at each gating viewport, and every document starts with its
 * storage cleared, as in a new context, so no page sees a theme another page left behind.
 */
const test = base.extend<{ page: Page; origin: string }, { tab: Page }>({
  tab: [
    async ({ browser }, use, workerInfo) => {
      const { deviceScaleFactor, locale, timezoneId, baseURL } = workerInfo.project.use;
      const context: BrowserContext = await browser.newContext({ deviceScaleFactor, locale, timezoneId });
      await hermetic(context, baseURL!);
      await context.addInitScript(() => {
        try {
          window.localStorage.clear();
          window.sessionStorage.clear();
        } catch {
          // a document without storage (about:blank) has nothing to clear
        }
      });
      await use(await context.newPage());
      await context.close();
    },
    { scope: 'worker' },
  ],
  page: async ({ tab }, use) => use(tab),
  origin: async ({ baseURL }, use) => use(baseURL!),
});

/** Gates 1 and 2 at the page's top or end, one line per failure. */
async function read(page: Page, where: string, viewport: Viewport, state: 'top' | 'end'): Promise<string[]> {
  const { layout, visibility } = await gatesHere(page, alwaysVisible(viewport), state);
  return [...layout.map((f) => `${where} ${state}: gate 1 ${f}`), ...visibility.map((f) => `${where} ${state}: gate 2 ${f}`)];
}

/** The page loaded fresh at one gating viewport in one theme: gate 5, then gates 1 and 2 at its top and at its end. */
async function gatesAt(page: Page, url: string, viewport: Viewport, theme: Theme): Promise<{ failures: string[]; violations: AxeViolation[] }> {
  const where = `${viewport.name} ${theme.name}`;
  await prepare(page, viewport, theme);
  // A hash route of the page already open would not load the document again.
  await page.goto('about:blank');
  const response = await page.goto(url);
  expect(response?.status(), `${url} answers`).toBe(200);
  await settle(page, WAIT);
  await assertTheme(page, theme);
  const violations = await axe(page);
  const failures = serious(violations).map(
    (v) => `${where}: gate 5 ${v.impact} ${v.id} (${v.help}) at ${v.nodes.length} node(s): ${v.nodes.slice(0, 3).join(', ')}`,
  );
  failures.push(...(await read(page, where, viewport, 'top')));
  failures.push(...(await read(page, where, viewport, 'end')));
  return { failures, violations };
}

for (const p of PAGES) {
  test(`L2 ${p.name}`, async ({ page, origin }) => {
    const errors: string[] = [];
    const onError = (e: Error) => errors.push(String(e));
    page.on('pageerror', onError);
    const gating: string[] = [];
    const violations: AxeViolation[][] = [];
    const measured: Record<string, string[]> = {};
    try {
      for (const viewport of GATING) {
        // The light theme last at the first gating viewport: the measured-only viewports resize that page.
        for (const theme of viewport === GATING[0] ? [...THEMES].reverse() : THEMES) {
          const at = await gatesAt(page, `${origin}${p.path}`, viewport, theme);
          gating.push(...at.failures);
          violations.push(at.violations);
        }
        if (viewport === GATING[0]) {
          for (const m of MEASURED) {
            await page.setViewportSize({ width: m.width, height: m.height });
            measured[m.name] = await read(page, m.name, m, 'top');
          }
        }
      }
    } finally {
      page.off('pageerror', onError);
    }
    const worst = (impact: string) => Math.max(0, ...violations.map((v) => nodesOf(v, impact)));
    mkdirSync(join(OUT, 'pages'), { recursive: true });
    mkdirSync(MEASURE, { recursive: true });
    writeFileSync(join(OUT, 'pages', `${p.name}.json`), JSON.stringify({ page: p.name, path: p.path, gating, measured, axe: violations }, null, 1));
    writeFileSync(join(MEASURE, `page-${p.name}.json`), JSON.stringify({ [`page.${p.name}`]: { 'axe.moderate': worst('moderate'), 'axe.minor': worst('minor') } }));
    expect(errors, 'errors in the page').toEqual([]);
    expect(gating).toEqual([]);
  });
}
