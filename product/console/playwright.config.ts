import { defineConfig, devices } from '@playwright/test';
import { execFileSync } from 'node:child_process';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { pinnedFonts } from './ux/fonts.ts';

// The browser sees only the fonts committed in `ux/fonts/` (`ux/fonts.ts`): the overflow check at
// 390 px measures text the same on every machine, as the UX harness does.
const fontconfig = join(dirname(fileURLToPath(import.meta.url)), '..', '..', 'target', 'console', 'fontconfig');

// One port per run, chosen once in the main process; workers inherit it through the environment.
// The system picks a free port (bind to port 0) so parallel runs on a shared build node do not
// collide, as a random pick in 20000-39999 did twice on 2026-11-28 (EADDRINUSE).
process.env.CONSOLE_E2E_PORT ??= execFileSync(process.execPath, [
  '-e',
  'const s=require("node:net").createServer();s.listen(0,"127.0.0.1",()=>{process.stdout.write(String(s.address().port));s.close();});',
]).toString();
const port = Number(process.env.CONSOLE_E2E_PORT);

export default defineConfig({
  testDir: 'e2e',
  testMatch: ['consoles.spec.ts', 'live.spec.ts', 'gateway.spec.ts'],
  timeout: 60_000,
  globalTimeout: 100_000,
  expect: { timeout: 10_000 },
  fullyParallel: true,
  workers: 2,
  retries: 0,
  reporter: [['list'], ['./e2e/slowest.ts']],
  outputDir: '../../target/console/test-results',
  use: {
    baseURL: `http://127.0.0.1:${port}`,
    ...devices['Desktop Chrome'],
    reducedMotion: 'reduce',
    timezoneId: 'UTC',
    locale: 'en-GB',
    launchOptions: { env: pinnedFonts(fontconfig) },
  },
  webServer: {
    command: `node e2e/server.mjs ${port} ../../target/console/dist`,
    url: `http://127.0.0.1:${port}/`,
    reuseExistingServer: false,
    // Fixture data, whatever the shell sets: no control host (build/control-host.ts).
    env: { WEFT_CONTROL_URL: '' },
    timeout: 15_000,
  },
});
