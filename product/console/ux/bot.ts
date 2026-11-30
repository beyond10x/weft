// The screen-only user (ui-iteration-loop § 7, task variant): deterministic code, no model. It uses
// only controls fully inside the viewport and not covered at their centre, found by accessible role
// and name (Playwright's `getByRole`, which reads the accessibility tree); a click, a key press or
// one screen of scrolling is one action.
//
// From the task's start route it looks for each step's control in turn. When no such control is on
// the page it opens a control that reveals hidden navigation (once per step); when one is there but
// out of view to the right of a box that scrolls sideways (a wide table), it scrolls that box by most
// of its width (a swipe); else it scrolls the page one screen down. After the last step it scrolls
// until the truth's text is in view on the truth's route. Each action notes a look: 1 for a control
// in a navigation region, 2 elsewhere in view, 3 for a screen of scrolling. `looks` is their sum.
// `layout_shift` sums, over every page the task loads (its start, and each click after which a page
// draws its loading state), the shift from the loading state to the settled page (`loadShift` in
// `ux/probe.ts`).

import type { Locator, Page } from '@playwright/test';
import { CLICK_FAILED, NAVIGATION, NOT_READY, READY, REVEAL, taskPath } from './adapter.ts';
import type { Control, Task, Theme, Viewport } from './adapter.ts';
import { assertTheme, prepare, quiet, settle } from './page.ts';
import { loadShift, loadingRecorder, textGlance, usable } from './probe.ts';
import type { Usable } from './probe.ts';

/** Most actions one task may take. */
export const MAX_ACTIONS = 25;

export interface Play {
  task: string;
  viewport: string;
  theme: string;
  reached: boolean;
  actions: number;
  looks: number;
  layout_shift: number;
  path: string[];
  stuck: string | null;
}

const WAIT = { ready: READY, notReady: NOT_READY };

/** Most time the user waits on the truth's route for the truth's text, or for a sign that the click failed, in ms. */
export const RESULT_WITHIN = 10_000;

/**
 * In-page: where the truth's text is (`textGlance`: 1 or 2 in view, 3 on the page), else the text of
 * what shows that a click failed (`CLICK_FAILED`), else 0, so a wait on it goes on.
 */
const resultGlance = (text: string): string =>
  `(() => {
    const textGlance = ${textGlance.toString()};
    const at = textGlance(${JSON.stringify({ text, navigation: NAVIGATION })});
    if (at) return at;
    const failed = document.querySelector(${JSON.stringify(CLICK_FAILED)});
    return failed ? ((failed instanceof HTMLElement ? failed.innerText : failed.textContent) || '').replace(/\\s+/g, ' ').trim().slice(0, 200) || 'no text' : 0;
  })()`;

const named = (c: Control): string => `${c.role} "${c.name instanceof RegExp ? c.name.source : c.name}"`;

/** Every element with the control's role and accessible name, with what the user can do with it. */
async function find(page: Page, c: Control): Promise<{ at: Locator; u: Usable }[]> {
  const all = await page.getByRole(c.role, { name: c.name, exact: typeof c.name === 'string' }).all();
  const out: { at: Locator; u: Usable }[] = [];
  for (const at of all) {
    const u = await at.evaluate(usable, NAVIGATION).catch(() => null);
    if (u) out.push({ at, u });
  }
  return out;
}

export async function play(page: Page, origin: string, task: Task, viewport: Viewport, theme: Theme): Promise<Play> {
  await prepare(page, viewport, theme);
  await page.addInitScript(loadingRecorder, NOT_READY);
  const record: Play = { task: task.id, viewport: viewport.name, theme: theme.name, reached: false, actions: 0, looks: 0, layout_shift: 0, path: [], stuck: null };
  const note = (look: number, what: string) => {
    record.actions += 1;
    record.looks += look;
    record.path.push(what);
  };
  const route = () => decodeURIComponent(new URL(page.url()).hash.replace(/^#\/?/, '').split('?')[0]!);
  let shift = 0;
  /** Waits until the page has settled and adds the layout shift of the loading state it drew, if any. */
  const settled = async () => {
    await settle(page, WAIT);
    shift += await page.evaluate(loadShift);
  };
  const click = async (u: Usable, what: string) => {
    await page.mouse.click(u.box.x + u.box.width / 2, u.box.y + u.box.height / 2);
    // A finger leaves no hover behind.
    await page.mouse.move(0, 0);
    note(u.navigation ? 1 : 2, what);
    await settled();
  };
  const scrollPage = async (): Promise<boolean> => {
    const y = await page.evaluate(() => window.scrollY);
    await page.mouse.wheel(0, Math.round(viewport.height * 0.85));
    await quiet(page);
    if ((await page.evaluate(() => window.scrollY)) <= y) return false;
    note(3, 'scroll');
    return true;
  };
  try {
    await page.goto(`${origin}${taskPath(task)}`);
    await settled();
    await assertTheme(page, theme);
    for (const step of task.steps) {
      let revealed = false;
      let done = false;
      while (!done && record.actions < MAX_ACTIONS) {
        const found = await find(page, step);
        const ready = found.find((f) => f.u.inView && !f.u.covered);
        if (ready) {
          await click(ready.u, named(step));
          done = true;
          break;
        }
        if (!revealed && found.length === 0) {
          const reveal = (await Promise.all(REVEAL.map((r) => find(page, r)))).flat().find((f) => f.u.inView && !f.u.covered);
          if (reveal) {
            revealed = true;
            await click(reveal.u, `${named(REVEAL[0]!)} (reveal)`);
            continue;
          }
        }
        const sideways = found.find((f) => f.u.scroller >= 0 && f.u.box.y >= 0 && f.u.box.y + f.u.box.height <= viewport.height);
        if (sideways) {
          await page.evaluate((i) => {
            const box = document.querySelectorAll('*')[i] as HTMLElement;
            box.scrollBy({ left: box.clientWidth * 0.85, behavior: 'instant' });
          }, sideways.u.scroller);
          await quiet(page);
          note(3, 'scroll sideways');
          continue;
        }
        if (await scrollPage()) continue;
        const seen = found.length ? found.map((f) => (f.u.inView ? 'covered' : `out of view at ${Math.round(f.u.box.x)},${Math.round(f.u.box.y)}`)).join(', ') : 'none on the page';
        record.stuck = `no usable ${named(step)} on ${route()} (${seen})`;
        break;
      }
      if (record.stuck) break;
      if (!done) {
        record.stuck = `not done after ${MAX_ACTIONS} actions, at ${named(step)}`;
        break;
      }
    }
    while (!record.stuck && record.actions <= MAX_ACTIONS) {
      if (route().startsWith(task.truth.route)) {
        // A result (a toast, a test request's answer) may draw after the click that caused it: the
        // user waits for it, or for a sign that the click failed. A read before then would take a
        // path that depends on how fast the result is drawn.
        const g = await page
          .waitForFunction(resultGlance(task.truth.text), undefined, { timeout: RESULT_WITHIN, polling: 100 })
          .then((h) => h.jsonValue() as Promise<number | string>)
          .catch((error: unknown) => {
            if (error instanceof Error && error.name === 'TimeoutError') throw new Error(`"${task.truth.text}" is not on ${route()} after ${RESULT_WITHIN / 1000} s, and nothing shows that a click failed (${CLICK_FAILED})`);
            throw error;
          });
        if (typeof g === 'string') {
          record.stuck = `the click failed: "${g}" on ${route()}, not "${task.truth.text}"`;
          break;
        }
        if (g === 1 || g === 2) {
          record.reached = true;
          break;
        }
      } else {
        record.stuck = `on ${route()}, not on ${task.truth.route}`;
        break;
      }
      if (!(await scrollPage())) {
        record.stuck = `"${task.truth.text}" not in view at the end of ${route()}`;
        break;
      }
    }
    if (!record.reached && !record.stuck) record.stuck = `not there after ${MAX_ACTIONS} actions`;
    record.layout_shift = Math.round(shift * 1000) / 1000;
  } catch (error) {
    record.stuck = error instanceof Error ? error.message.split('\n')[0]! : String(error);
  }
  return record;
}
