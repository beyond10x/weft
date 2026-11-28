// The run's ratchet reporter: clears the measurements at the start, and at the end merges every
// test's measurements into `target/console/ux/measured.json` (the worst value per key) and holds
// them against `ux/baseline.json` (`ux/ratchet.ts`, with the decision check against `origin/main`).
// A violation fails the run. `UX_RATCHET=0` skips the ratchet for a partial run (`--grep`); a run
// that runs no test (`--list`) or fails skips it too. It prints the findings at the measured-only
// viewports, which gate nothing. The ten slowest tests are printed by `e2e/slowest.ts`, the
// console's own reporter.

import { existsSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import type { FullResult, Reporter } from '@playwright/test/reporter';
import { OUT, UX } from './adapter.ts';
import { baselineAt, checkAll, read, report } from './ratchet.ts';
import type { Measured } from './ratchet.ts';

export const MEASURE = join(OUT, 'measure');

/** Merges measurement fragments: the worst (highest) value per key; a missing (null) value stays missing. */
export function merge(fragments: readonly Measured[]): Measured {
  const out: Measured = {};
  for (const fragment of fragments) {
    for (const [scenario, keys] of Object.entries(fragment)) {
      const into = (out[scenario] ??= {});
      for (const [key, value] of Object.entries(keys)) {
        const before = into[key];
        if (value === null || before === null) into[key] = null as unknown as number;
        else into[key] = before === undefined ? value : Math.max(before, value);
      }
    }
  }
  return out;
}

export default class RatchetReporter implements Reporter {
  private ran = 0;

  onBegin(): void {
    for (const dir of [MEASURE, join(OUT, 'pages'), join(OUT, 'plays')]) rmSync(dir, { recursive: true, force: true });
    mkdirSync(MEASURE, { recursive: true });
  }

  onTestEnd(): void {
    this.ran += 1;
  }

  async onEnd(result: FullResult): Promise<{ status?: FullResult['status'] } | undefined> {
    if (this.ran === 0) return undefined;
    // The measured-only viewports: reported, not gated (ui-iteration-loop § 1).
    const pages = join(OUT, 'pages');
    if (existsSync(pages)) {
      const found = readdirSync(pages)
        .filter((f) => f.endsWith('.json'))
        .flatMap((f) => Object.values((JSON.parse(readFileSync(join(pages, f), 'utf8')) as { measured?: Record<string, string[]> }).measured ?? {}).flat());
      console.log(`measured-only viewports: ${found.length} finding(s)${found.length ? `, the first: ${found.slice(0, 3).join('; ')}` : ''} (${pages})`);
    }
    if (process.env.UX_RATCHET === '0' || result.status !== 'passed') {
      console.log(`ratchet: not run (${process.env.UX_RATCHET === '0' ? 'UX_RATCHET=0' : `the run ${result.status}`})`);
      return undefined;
    }
    const fragments = existsSync(MEASURE)
      ? readdirSync(MEASURE)
          .filter((f) => f.endsWith('.json'))
          .sort()
          .map((f) => JSON.parse(readFileSync(join(MEASURE, f), 'utf8')) as Measured)
      : [];
    const measured = merge(fragments);
    writeFileSync(join(OUT, 'measured.json'), `${JSON.stringify(measured, null, 2)}\n`);
    const baselinePath = join(UX, 'baseline.json');
    const { violations, note } = checkAll(read(baselinePath), measured, baselineAt(baselinePath, 'origin/main'));
    for (const line of report(violations)) console.log(line);
    console.log(`ratchet: ${Object.keys(measured).length} scenarios measured against ux/baseline.json, ${violations.length} violation(s); ${note}`);
    return violations.length ? { status: 'failed' } : undefined;
  }
}
