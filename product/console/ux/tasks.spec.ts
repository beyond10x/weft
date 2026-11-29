// L3, the screen-only user: every task at each gating viewport in each theme, from its start route.
// Gates 3 and 4: the user reaches the task's truth (its route, with its text in view) using only
// controls in view and not covered, found by role and name (`ux/bot.ts`). The worst actions, looks
// and layout shift of each task go to the ratchet.

import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { expect, test } from '@playwright/test';
import { GATING, OUT, TASKS, THEMES } from './adapter.ts';
import { play } from './bot.ts';
import { MEASURE } from './reporter.ts';
import { hermetic } from './page.ts';

test.beforeEach(async ({ context, baseURL }) => hermetic(context, baseURL!));

for (const task of TASKS) {
  for (const theme of THEMES) {
    for (const viewport of GATING) {
      test(`L3 ${task.id} ${viewport.name} ${theme.name}`, async ({ page, baseURL }) => {
        const run = await play(page, baseURL!, task, viewport, theme);
        const id = `${task.id}--${viewport.name}--${theme.name}`;
        mkdirSync(join(OUT, 'plays'), { recursive: true });
        mkdirSync(MEASURE, { recursive: true });
        writeFileSync(join(OUT, 'plays', `${id}.json`), JSON.stringify(run, null, 1));
        writeFileSync(
          join(MEASURE, `task-${id}.json`),
          JSON.stringify({ [task.id]: { 'screen_only.actions': run.actions, 'screen_only.looks': run.looks, layout_shift: run.layout_shift } }),
        );
        expect(run.reached, `"${task.question}" not reached: ${run.stuck ?? 'no reason'}; path: ${run.path.join(' → ') || '(none)'}`).toBe(true);
      });
    }
  }
}
