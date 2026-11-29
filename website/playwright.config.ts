// The UX harness of the documentation site (`ux/`): layout, accessibility and screen-only user checks
// against the built site (`build/`), served on 127.0.0.1 by `ux/server.ts`. The site is built once,
// before the run (`npm run build`), and every test reads the same served build. `npm run ux` wraps
// the run in `timeout 120`.

import { defineConfig } from '@playwright/test';
import { BUILD, PORT } from './ux/adapter.ts';

// Workers: UX_WORKERS, else 2 (the forge's job, `pages.yml`). `tools/docs-site.sh` sets 6 outside
// CI: on a loaded build node 2 workers took 96 to 104 s, 6 took 51 to 52 s.
const workers = Number(process.env.UX_WORKERS ?? 2);
if (!Number.isInteger(workers) || workers < 1) throw new Error(`UX_WORKERS must be a positive integer, got ${process.env.UX_WORKERS}`);

export default defineConfig({
  testDir: './ux',
  testMatch: '*.spec.ts',
  // Run output (`ux/.out`) holds no spec of the run (`ux/collect.spec.ts`).
  testIgnore: '**/.out/**',
  outputDir: './ux/.out/test-results',
  fullyParallel: true,
  workers,
  timeout: 60_000,
  // The run stops itself before the outer `timeout 120` kills it, so a run over its budget still
  // fails with the ten slowest tests printed.
  globalTimeout: 105_000,
  forbidOnly: true,
  retries: 0,
  reporter: [['list'], ['./ux/reporter.ts']],
  use: {
    browserName: 'chromium',
    headless: true,
    deviceScaleFactor: 1,
    locale: 'en-US',
    timezoneId: 'UTC',
  },
  webServer: {
    command: `node ux/server.ts ${PORT} ${BUILD}`,
    url: `http://127.0.0.1:${PORT}/__ux/health`,
    reuseExistingServer: false,
    timeout: 30_000,
  },
});
