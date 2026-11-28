// The ratchet (ui-iteration-loop § 6): every key lower-is-better, the measured values of a run held
// against `ux/baseline.json`. It fails on a value worse than its baseline beyond the tolerance, on
// an improvement not written into the baseline in the same change, on a missing value (a key on one
// side only), on a baseline entry whose value is not a number or whose tolerance is not the
// harness's own (`TOLERANCES`: the tolerance is never read from the file being checked), and on a
// baseline value made worse than the one on `origin/main` without a decision id (`decision`) beside
// it. Copied from the documentation site's harness (`website/ux/ratchet.ts`), with the last check
// added.
//
//   node ux/ratchet.ts [check] [--baseline <file>] [--measured <file>] [--main <ref>]   exit 1 on any violation
//   node ux/ratchet.ts update  [--baseline <file>] [--measured <file>]                 write the measured values in
//
// `--measured` defaults to `target/console/ux/measured.json`, which the reporter (`ux/reporter.ts`)
// writes; `--main` to `origin/main`. Without that revision in the repository (a clone with no
// remote) or without the file at it (the change that adds it), the decision check has nothing to
// compare and says so.

import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join, relative, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

export interface Entry {
  value: number;
  tolerance: number;
  /** The decision id that accepted a value worse than the one on `origin/main`. */
  decision?: string;
}

export interface Baseline {
  about: string;
  scenarios: Record<string, Record<string, Entry>>;
  tolerances: typeof TOLERANCES;
}

/** Per task (or `page.<name>`), per key, the measured value. */
export type Measured = Record<string, Record<string, number>>;

export interface Violation {
  kind: 'worse' | 'improved-not-taken' | 'missing' | 'bad-baseline' | 'worse-without-decision';
  scenario: string;
  key: string;
  detail: string;
}

export const TOLERANCES = { counts: 0, layout_shift: 0.01 } as const;

export const tolerance = (key: string): number => (key === 'layout_shift' ? TOLERANCES.layout_shift : TOLERANCES.counts);

export const ABOUT =
  'UX ratchet of the consoles (product/console/ux/). Scenarios: each screen-only user task (screen_only.actions, screen_only.looks, layout_shift: the shift from the loading state of each page to its settled layout, summed over the pages of the task; the worst over the gating viewports and themes) and each page as page.<app>-<page> (axe.moderate and axe.minor: violation nodes of that impact, the worst over the gating viewports and themes). Every key is lower-is-better. Tolerances: counts 0, layout_shift 0.01. A value worse than on origin/main carries a decision id. Write an improvement in with `node ux/ratchet.ts update` after a full run.';

const EPSILON = 1e-9;

export function check(baseline: Baseline, measured: Measured): Violation[] {
  const out: Violation[] = [];
  const scenarios = new Set([...Object.keys(baseline.scenarios), ...Object.keys(measured)]);
  for (const scenario of [...scenarios].sort()) {
    const base = baseline.scenarios[scenario] ?? {};
    const now = measured[scenario] ?? {};
    for (const key of [...new Set([...Object.keys(base), ...Object.keys(now)])].sort()) {
      const entry = base[key];
      const value = now[key];
      // The tolerance is the harness's own, never the one written in the file it checks.
      const allowed = tolerance(key);
      if (entry !== undefined && entry.tolerance !== allowed) {
        out.push({ kind: 'bad-baseline', scenario, key, detail: `tolerance ${entry.tolerance} in baseline.json, the harness's is ${allowed}` });
      }
      if (entry === undefined) {
        out.push({ kind: 'missing', scenario, key, detail: `no baseline value (measured ${value})` });
      } else if (typeof entry.value !== 'number' || !Number.isFinite(entry.value)) {
        out.push({ kind: 'bad-baseline', scenario, key, detail: `baseline value ${entry.value} is not a number` });
      } else if (value === undefined || value === null || !Number.isFinite(value)) {
        out.push({ kind: 'missing', scenario, key, detail: `no measured value (baseline ${entry.value})` });
      } else if (value > entry.value + allowed + EPSILON) {
        out.push({ kind: 'worse', scenario, key, detail: `${value} > ${entry.value} (tolerance ${allowed})` });
      } else if (value < entry.value - allowed - EPSILON) {
        out.push({ kind: 'improved-not-taken', scenario, key, detail: `${value} < ${entry.value}: write it into baseline.json in this change` });
      }
    }
  }
  return out;
}

/** Every baseline value worse than the one on `origin/main` beyond its tolerance, without a decision id beside it. */
export function checkAgainstMain(baseline: Baseline, main: Baseline): Violation[] {
  const out: Violation[] = [];
  for (const scenario of Object.keys(baseline.scenarios).sort()) {
    for (const [key, entry] of Object.entries(baseline.scenarios[scenario]!).sort(([a], [b]) => a.localeCompare(b))) {
      const before = main.scenarios[scenario]?.[key];
      if (!before || typeof before.value !== 'number' || typeof entry.value !== 'number') continue;
      if (entry.value > before.value + tolerance(key) + EPSILON && !(typeof entry.decision === 'string' && entry.decision.trim())) {
        out.push({ kind: 'worse-without-decision', scenario, key, detail: `baseline ${entry.value} > ${before.value} on origin/main without a decision id ("decision")` });
      }
    }
  }
  return out;
}

/** The baseline file at a revision, or the reason there is none. */
export function baselineAt(file: string, ref: string): Baseline | string {
  try {
    const dir = dirname(file);
    const top = execFileSync('git', ['-C', dir, 'rev-parse', '--show-toplevel'], { encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] }).trim();
    execFileSync('git', ['-C', top, 'rev-parse', '--verify', '-q', `${ref}^{commit}`], { stdio: 'ignore' });
    const path = relative(top, resolve(file));
    try {
      return JSON.parse(execFileSync('git', ['-C', top, 'show', `${ref}:${path}`], { encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] })) as Baseline;
    } catch {
      return `${path} is not on ${ref}`;
    }
  } catch {
    return `no revision ${ref} in this repository`;
  }
}

/** `check`, and `checkAgainstMain` when the baseline on the revision exists; the note says what was compared. */
export function checkAll(baseline: Baseline, measured: Measured, main: Baseline | string): { violations: Violation[]; note: string } {
  const violations = check(baseline, measured);
  if (typeof main === 'string') return { violations, note: `decision check: nothing to compare (${main})` };
  violations.push(...checkAgainstMain(baseline, main));
  return { violations, note: 'decision check: compared with the baseline on origin/main' };
}

/** The baseline that holds exactly the measured values; a decision id stays beside a value it still accepts. */
export function update(measured: Measured, before?: Baseline): Baseline {
  const scenarios: Baseline['scenarios'] = {};
  for (const scenario of Object.keys(measured).sort()) {
    const keys = measured[scenario]!;
    scenarios[scenario] = Object.fromEntries(
      Object.keys(keys)
        .sort()
        .map((key) => {
          const decision = before?.scenarios[scenario]?.[key]?.decision;
          const entry: Entry = { value: keys[key]!, tolerance: tolerance(key) };
          return [key, decision ? { ...entry, decision } : entry];
        }),
    );
  }
  return { about: ABOUT, scenarios, tolerances: TOLERANCES };
}

export const report = (violations: readonly Violation[]): string[] => violations.map((v) => `ratchet: ${v.kind} ${v.scenario} ${v.key}: ${v.detail}`);

export const read = (file: string): Baseline => (existsSync(file) ? (JSON.parse(readFileSync(file, 'utf8')) as Baseline) : { about: ABOUT, scenarios: {}, tolerances: TOLERANCES });

function main(argv: string[]): number {
  const ux = dirname(fileURLToPath(import.meta.url));
  const command = argv[0] && !argv[0].startsWith('--') ? argv[0] : 'check';
  const rest = argv[0] === command ? argv.slice(1) : argv;
  const option = (name: string, fallback: string) => {
    const at = rest.indexOf(name);
    return at >= 0 && rest[at + 1] ? rest[at + 1]! : fallback;
  };
  const baselinePath = resolve(option('--baseline', join(ux, 'baseline.json')));
  const measuredPath = resolve(option('--measured', join(ux, '..', '..', '..', 'target', 'console', 'ux', 'measured.json')));
  const ref = option('--main', 'origin/main');
  if (command !== 'check' && command !== 'update') {
    console.error('usage: node ux/ratchet.ts [check|update] [--baseline <file>] [--measured <file>] [--main <ref>]');
    return 2;
  }
  if (!existsSync(measuredPath)) {
    console.error(`ratchet: ${measuredPath} is missing; run the harness first (npm --prefix product/console run ux)`);
    return 1;
  }
  const measured = JSON.parse(readFileSync(measuredPath, 'utf8')) as Measured;
  if (command === 'update') {
    writeFileSync(baselinePath, `${JSON.stringify(update(measured, read(baselinePath)), null, 2)}\n`);
    console.log(`ratchet: wrote ${baselinePath}`);
    return 0;
  }
  // The revision is read for the committed baseline's path, whichever file is checked.
  const { violations, note } = checkAll(read(baselinePath), measured, baselineAt(join(ux, 'baseline.json'), ref));
  for (const line of report(violations)) console.log(line);
  console.log(`ratchet: ${Object.keys(measured).length} scenarios measured, ${violations.length} violation(s); ${note}`);
  return violations.length ? 1 : 0;
}

if (/ratchet\.ts$/.test(process.argv[1] ?? '')) process.exit(main(process.argv.slice(2)));
