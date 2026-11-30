// The UX harness's adapter for the two consoles (ui-iteration-loop § 1): the pages, the viewports,
// the themes, the always-visible elements and the screen-only user's tasks. It is the only file of
// the harness that knows the consoles; the rest (probe, page, bot, ratchet, reporter) imports from
// here and nothing from the console's source (`ux/selftest.spec.ts` holds that). No guidance cue
// and no protected focus: L0 and gate 6 do not apply; a task is done when its truth is in view.
//
// Pages come from the documents (`ui/<app>.ui.yaml`), the ids of detail pages from the fixtures
// (`ui/fixtures/<app>/`): a page with params is opened with the first fixture row of a collection
// whose row action navigates to it, as a user reaches it.

import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { parse } from 'yaml';

export interface Viewport {
  name: string;
  width: number;
  height: number;
}

export interface Theme {
  name: 'light' | 'dark';
}

export type App = 'operator' | 'account';

/** One page of a console, opened on fixture data. */
export interface ConsolePage {
  app: App;
  page: string;
  /** `<app>-<page>`, the page's id in test titles and the ratchet. */
  name: string;
  /** Below the origin: `/<app>/?latency=0#/<route>`. */
  path: string;
}

/** One always-visible element. */
export interface Required {
  name: string;
  selector: string;
  /** Only on pages that have it. */
  onlyWhere?: string;
}

/** A control found by its accessible role and name only. */
export interface Control {
  role: 'link' | 'button' | 'menuitem' | 'menuitemradio' | 'tab';
  /** The accessible name: the exact text, or a pattern. */
  name: string | RegExp;
}

export interface Task {
  id: string;
  app: App;
  question: string;
  /** The route the user starts on (after `#/`). */
  start: string;
  /** The controls the user looks for and uses, in order. */
  steps: Control[];
  /** Where the answer is: the route (after `#/`, a prefix) and a text that must be in view there. */
  truth: { route: string; text: string };
}

export const UX = dirname(fileURLToPath(import.meta.url));
export const CONSOLE = join(UX, '..');
const UI = join(CONSOLE, 'ui');
export const OUT = process.env.UX_OUT ?? join(CONSOLE, '..', '..', 'target', 'console', 'ux');
export const DIST = process.env.UX_DIST ?? join(CONSOLE, '..', '..', 'target', 'console', 'dist');

/** The sidebar becomes a drawer at 900 px and below (styles/app.css). */
const DRAWER_MAX = 900;

export const GATING: Viewport[] = [
  { name: '1280x720', width: 1280, height: 720 },
  { name: '390x844', width: 390, height: 844 },
];

export const MEASURED: Viewport[] = [
  { name: '1440x900', width: 1440, height: 900 },
  { name: '768x1024', width: 768, height: 1024 },
];

export const THEMES: Theme[] = [{ name: 'light' }, { name: 'dark' }];

export const APPS: App[] = ['operator', 'account'];

export function alwaysVisible(viewport: Viewport): Required[] {
  const common: Required[] = [
    { name: 'app header', selector: 'header.topbar' },
    { name: 'account menu', selector: 'header.topbar .topbar-end button[aria-haspopup="menu"]' },
  ];
  return viewport.width > DRAWER_MAX
    ? [...common, { name: 'navigation', selector: 'aside.sidebar[aria-label="Navigation"]' }]
    : [...common, { name: 'navigation drawer button', selector: 'header.topbar button[aria-label="Open navigation"]' }];
}

/** Navigation regions: a control in one is a look of 1. */
export const NAVIGATION = ['header.topbar', 'aside.sidebar'];

/** Controls that reveal hidden navigation, tried once per page when no control on screen matches. */
export const REVEAL: Control[] = [{ role: 'button', name: 'Open navigation' }];

/** A selector present while a page is still loading its reads. */
export const NOT_READY = '[aria-busy="true"], .skeleton';

/** A selector present once a page has drawn its title. */
export const READY = '#page-title';

/** A selector present when a click's result shows it failed: the toast of a refused or failed command, a test request's answer that is not a success. */
export const CLICK_FAILED = '.toast.tone-danger, .gw-probe-bad';

type Obj = Record<string, unknown>;

const yaml = (file: string): Obj => parse(readFileSync(file, 'utf8'), { maxAliasCount: -1 }) as Obj;

/** Every object in a document tree, depth first. */
function* objects(v: unknown): Generator<Obj> {
  if (Array.isArray(v)) for (const x of v) yield* objects(x);
  else if (v && typeof v === 'object') {
    yield v as Obj;
    for (const x of Object.values(v)) yield* objects(x);
  }
}

/** The fixture rows of a view of one app (its own rows, or the rows of the view it is derived from). */
function fixtureRows(app: App): (view: string) => Obj[] {
  const dir = join(UI, 'fixtures', app);
  const index = yaml(join(dir, 'index.yaml')) as { views?: Record<string, string>; derived?: Record<string, { same_as?: string; by_id_from?: string }> };
  const files = new Map<string, Obj>();
  const rows = (view: string, depth = 0): Obj[] => {
    const file = index.views?.[view];
    if (file) {
      if (!files.has(file)) files.set(file, yaml(join(dir, file)));
      const views = (files.get(file)!.views ?? {}) as Record<string, { rows?: Obj[] }>;
      return views[view]?.rows ?? [];
    }
    const d = index.derived?.[view];
    const from = d?.same_as ?? d?.by_id_from;
    return from && depth < 8 ? rows(from, depth + 1) : [];
  };
  return rows;
}

/** Each page param's value: from the first fixture row of a collection whose row action opens a page with it. */
function paramValues(app: App, doc: Obj): Map<string, string> {
  const rows = fixtureRows(app);
  const out = new Map<string, string>();
  for (const o of objects(doc)) {
    const view = (o.reads as Obj | undefined)?.view;
    if (typeof view !== 'string' || !Array.isArray(o.row_actions)) continue;
    const first = rows(view)[0];
    if (!first) continue;
    for (const a of o.row_actions as Obj[]) {
      const params = ((a.navigate as Obj | undefined)?.params ?? {}) as Record<string, string>;
      for (const [k, expr] of Object.entries(params)) {
        const field = typeof expr === 'string' && expr.startsWith('row.') ? expr.slice(4) : undefined;
        const value = field ? first[field] : undefined;
        if (!out.has(k) && (typeof value === 'string' || typeof value === 'number')) out.set(k, String(value));
      }
    }
  }
  return out;
}

/** Every page of one console, in document order. */
export function pagesOf(app: App): ConsolePage[] {
  const doc = yaml(join(UI, `${app}.ui.yaml`));
  const values = paramValues(app, doc);
  return Object.entries(doc.pages as Record<string, Obj>).map(([page, p]) => {
    const params = Object.keys((p.params as Obj | undefined) ?? {}).map((k) => {
      const v = values.get(k);
      if (!v) throw new Error(`${app} page ${page}: no fixture row gives its param ${k} (no row action of a collection with fixture rows opens a page with it)`);
      return v;
    });
    return { app, page, name: `${app}-${page}`, path: `/${app}/?latency=0#/${[...page.split('.'), ...params].join('/')}` };
  });
}

export const PAGES: ConsolePage[] = APPS.flatMap(pagesOf);

/**
 * The fixture reads of a task answer after this many milliseconds: every page then draws its loading
 * state first, as over a network, so the layout shift it causes is measured on every run. Answered
 * at once (`latency=0`), the first paint raced the reads, and a run that painted no loading state
 * measured no shift (`loadShift` in `ux/probe.ts` takes the layout of that state).
 */
export const TASK_LATENCY_MS = 100;

/** Below the origin: where a task starts. */
export const taskPath = (task: Task): string => `/${task.app}/?latency=${TASK_LATENCY_MS}#/${task.start}`;

/** The screen-only user's tasks over the fixture data. */
export const TASKS: Task[] = [
  {
    id: 'open-service',
    app: 'account',
    question: 'Open the managed service orders-db from account home',
    start: 'home',
    steps: [
      { role: 'link', name: 'Managed services' },
      { role: 'link', name: 'orders-db' },
    ],
    truth: { route: 'managed/detail/24d5994f-bdc3-4f08-ae40-2b08b8cd2576', text: 'orders-db' },
  },
  {
    id: 'firing-alert',
    app: 'account',
    question: 'Find the alert rule that fired for the API workload and is still firing',
    start: 'home',
    steps: [],
    truth: { route: 'home', text: 'API p99 latency over 5 s' },
  },
  {
    id: 'row-action',
    app: 'account',
    question: 'Back up the managed service orders-db and see that the backup was sent',
    start: 'home',
    steps: [
      { role: 'link', name: 'Managed services' },
      { role: 'button', name: 'Actions for orders-db' },
      { role: 'menuitem', name: 'Back up' },
    ],
    truth: { route: 'managed', text: 'BackupServiceInstance sent' },
  },
  {
    id: 'find-host',
    app: 'operator',
    question: 'Find the host 531fdf41 and its accelerators on the operator console',
    start: 'overview',
    steps: [
      { role: 'link', name: 'Nodes' },
      { role: 'link', name: /^531fdf41/ },
    ],
    truth: { route: 'nodes/detail/531fdf41-b814-464f-a3d8-0b4f9ed7bce8', text: 'accel-80g' },
  },
  {
    id: 'gateway-curl',
    app: 'operator',
    question: 'Find how to call the model gateway with curl, starting on the operator overview',
    start: 'overview',
    steps: [
      { role: 'link', name: 'Platform' },
      { role: 'link', name: 'Model gateway' },
    ],
    truth: { route: 'model_gateway', text: 'curl -sS http://127.0.0.1:8400/invoke' },
  },
  {
    id: 'gateway-probe',
    app: 'operator',
    question: 'Send a test request to the hosted model assistant-large@2 and see its status, route and member',
    start: 'overview',
    steps: [
      { role: 'link', name: 'Platform' },
      { role: 'link', name: 'Model gateway' },
      { role: 'button', name: 'Send test request to assistant-large@2' },
    ],
    truth: { route: 'model_gateway', text: '200 · Provider through the pool · member member-a · 640 ms' },
  },
];
