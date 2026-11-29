import { defineConfig } from '@playwright/test';
import { execFileSync } from 'node:child_process';
import { join } from 'node:path';
import { DIST, OUT } from './ux/adapter.ts';
import { pinnedFonts } from './ux/fonts.ts';

// The UX harness of the consoles (`ux/`, ui-iteration-loop fast loop): layout contract (L2),
// screen-only user (L3) and the baseline ratchet, against the build in target/console/dist served
// by e2e/server.mjs. One port per run, chosen in the main process by binding to port 0; workers
// inherit it through the environment. `npm run ux` wraps the run in `timeout 120`; the run stops
// itself before that, so a run over its budget still prints the ten slowest tests. The browser
// sees only the fonts committed in `ux/fonts/` (`ux/fonts.ts`), so text is measured the same on
// every machine.
process.env.CONSOLE_UX_PORT ??= execFileSync(process.execPath, [
  '-e',
  'const s=require("node:net").createServer();s.listen(0,"127.0.0.1",()=>{process.stdout.write(String(s.address().port));s.close();});',
]).toString();
const port = Number(process.env.CONSOLE_UX_PORT);

export default defineConfig({
  testDir: 'ux',
  testMatch: '*.spec.ts',
  outputDir: `${OUT}/test-results`,
  fullyParallel: true,
  workers: 2,
  timeout: 60_000,
  globalTimeout: 105_000,
  forbidOnly: true,
  retries: 0,
  reporter: [['list'], ['./e2e/slowest.ts'], ['./ux/reporter.ts']],
  use: {
    baseURL: `http://127.0.0.1:${port}`,
    browserName: 'chromium',
    headless: true,
    deviceScaleFactor: 1,
    locale: 'en-GB',
    timezoneId: 'UTC',
    reducedMotion: 'reduce',
    launchOptions: { env: pinnedFonts(join(OUT, 'fontconfig')) },
  },
  webServer: {
    command: `node e2e/server.mjs ${port} ${DIST}`,
    url: `http://127.0.0.1:${port}/`,
    reuseExistingServer: false,
    // Fixture data, whatever the shell sets: no control host (build/control-host.ts).
    env: { WEFT_CONTROL_URL: '' },
    timeout: 15_000,
  },
});
