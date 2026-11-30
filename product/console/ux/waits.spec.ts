// Self-tests of the harness's waits on the console: the screen-only user's path is the console's,
// not the machine's load. A page whose reads have not answered is not measured: `settle` throws,
// naming its marks. A result drawn late (a toast, a probe's answer) changes no action, it only takes
// longer. A result that shows the click failed ends the task with that reason. In fixture mode the
// reads and the results are drawn in the page, not fetched, so these hold them back in the page:
// the reads by the console's own `latency` parameter, a result by hiding it from view for a while
// after it is drawn (it is in the document, not on the screen).

import { expect, test } from '@playwright/test';
import type { Browser, Page } from '@playwright/test';
import { GATING, NOT_READY, READY, TASKS, THEMES } from './adapter.ts';
import type { Task } from './adapter.ts';
import { play } from './bot.ts';
import { hermetic, settle } from './page.ts';

test.beforeEach(async ({ context, baseURL }) => hermetic(context, baseURL!));

test('self-test: settle throws, naming its marks, when the page\'s reads have not answered', async ({ page, baseURL }) => {
  // The reads answer after 30 s, past this wait and past the test.
  await page.goto(`${baseURL}/account/?latency=30000#/home`);
  const started = Date.now();
  const error = await settle(page, { ready: READY, notReady: NOT_READY, within: 1000 }).then(
    () => null,
    (e: unknown) => e,
  );
  expect(error, 'settle returned on a page whose reads have not answered').toBeInstanceOf(Error);
  const message = (error as Error).message;
  expect(message).toContain(READY);
  expect(message).toContain(NOT_READY);
  expect(message).toMatch(/not ready after 1 s/);
  expect(Date.now() - started, 'it throws at its bound, not later').toBeLessThan(5000);
});

/** In each new document: every element that comes to show `text` is hidden from view for `ms` after it does. */
function holdBack({ text, ms }: { text: string; ms: number }): void {
  const want = text.replace(/\s+/g, ' ');
  const held = new WeakSet<Element>();
  const shows = (e: Element) => (e.textContent ?? '').replace(/\s+/g, ' ').replace(/​/g, '').includes(want);
  const hold = (e: Element) => {
    if (held.has(e)) return;
    held.add(e);
    (e as HTMLElement).style.setProperty('visibility', 'hidden', 'important');
    setTimeout(() => (e as HTMLElement).style.removeProperty('visibility'), ms);
  };
  new MutationObserver((records) => {
    for (const r of records) {
      const nodes = r.type === 'characterData' ? [r.target] : Array.from(r.addedNodes);
      for (const n of nodes) {
        const e = n.nodeType === Node.ELEMENT_NODE ? (n as Element) : n.parentElement;
        if (e && shows(e)) hold(e);
      }
    }
  }).observe(document, { childList: true, subtree: true, characterData: true });
}

async function playIn(browser: Browser, baseURL: string, use: { deviceScaleFactor?: number; locale?: string; timezoneId?: string }, task: Task, setup: (page: Page) => Promise<void>) {
  const context = await browser.newContext(use);
  try {
    await hermetic(context, baseURL);
    const page = await context.newPage();
    await setup(page);
    return await play(page, baseURL, task, GATING[0]!, THEMES[0]!);
  } finally {
    await context.close();
  }
}

// Each hold is twice the second the user waited for a result before it waited for the result itself.
const LATE_MS = 2000;

for (const id of ['row-action', 'gateway-probe']) {
  test(`self-test: the screen-only user takes the same path with its result drawn ${LATE_MS / 1000} s late (${id} at ${GATING[0]!.name})`, async ({ browser, baseURL }, testInfo) => {
    const task = TASKS.find((t) => t.id === id)!;
    const { deviceScaleFactor, locale, timezoneId } = testInfo.project.use;
    const use = { deviceScaleFactor, locale, timezoneId };
    const plain = await playIn(browser, baseURL!, use, task, async () => undefined);
    const late = await playIn(browser, baseURL!, use, task, async (page) => {
      await page.addInitScript(holdBack, { text: task.truth.text, ms: LATE_MS });
    });
    expect(plain.reached, plain.stuck ?? '').toBe(true);
    expect(late.reached, `drawn late: ${late.stuck ?? 'reached'}`).toBe(true);
    expect(late.path).toEqual(plain.path);
    expect([late.actions, late.looks]).toEqual([plain.actions, plain.looks]);
  });
}

test('self-test: a result that shows the click failed ends the task with that reason, at once', async ({ page, baseURL }) => {
  const task = TASKS.find((t) => t.id === 'row-action')!;
  // The console draws its result as a failure: the toast of a refused command.
  await page.addInitScript(({ text }) => {
    new MutationObserver(() => {
      for (const t of Array.from(document.querySelectorAll('.toast.tone-success'))) {
        if (!(t.textContent ?? '').includes(text)) continue;
        t.className = 'toast tone-danger';
        t.querySelector('.toast-title')!.textContent = 'BackupServiceInstance refused: not permitted';
      }
    }).observe(document, { childList: true, subtree: true });
  }, { text: task.truth.text });
  const started = Date.now();
  const run = await play(page, baseURL!, task, GATING[0]!, THEMES[0]!);
  expect(run.reached).toBe(false);
  expect(run.stuck).toMatch(/failed.*BackupServiceInstance refused: not permitted/);
  expect(Date.now() - started, 'it does not wait out its bound').toBeLessThan(8000);
});
