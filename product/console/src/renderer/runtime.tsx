// The runtime of the renderer: the app context (document, fixtures, actor, route, shell state,
// notifications, commands), the page context (page state, section results, overlays) and the read
// hook every section, choice and label uses.

import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState, useSyncExternalStore } from 'react';
import type { ComponentType } from 'react';
import { FixtureServer, NoFixture } from './fixtures.ts';
import type { ReadResult } from './fixtures.ts';
import { callerHeader, commandActor, liveCommand, liveRead, readLiveConfig, readerActor } from './live.ts';
import { values } from './expr.ts';
import type { Scope } from './expr.ts';
import { grantsOf, pageAllowed as allowedPage } from './grants.ts';
import type { Grants } from './grants.ts';
import type { Bundle, Doc, Json, ModelMeta, Obj, Page, Reads, Tone } from './types.ts';
import type { Route } from './route.ts';

export interface HostProps {
  /** The slot node as the document writes it (`host`, `reason`, `reads`, `commands`, field keys). */
  slot: Obj;
  /** The row of a field-scope slot; the rows of a section-scope slot's `reads`. */
  row?: Json;
  rows?: Json[];
  value?: Json;
  label?: string;
  /** Host data of fixture mode (`fixtures/<app>/hosts/<Host>.yaml`); none in live mode (live.ts). */
  data?: Json;
  /** What a section-scope slot reports as the section's rows (`header.total`), for a host marked `reportsRows`. */
  report?: (r: { status: ReadStatus; rows: Json[]; total: number }) => void;
}
/** A host component; `reportsRows`: it reports the rows it shows itself, not the rows of the slot's `reads`. */
export type HostComponent = ComponentType<HostProps> & { reportsRows?: boolean };

export interface ConfirmOptions {
  title: string;
  body?: string;
  confirmLabel?: string;
  danger?: boolean;
}

export interface CommandRecord {
  command: string;
  input: Record<string, Json>;
  at: string;
}

export interface AppCtx {
  bundle: Bundle;
  doc: Doc;
  server: FixtureServer;
  /** Reads come from a control host (live.ts), not from the fixtures. */
  live: boolean;
  actor: Obj;
  route: Route;
  go: (href: string) => void;
  setQuery: (q: Record<string, Json>) => void;
  shell: Record<string, Json>;
  setShell: (name: string, v: Json) => void;
  notify: (tone: Tone, title: string, body?: string) => void;
  runCommand: (command: string, input: Record<string, Json>) => void;
  /** Counts the commands the control host accepted; every read of a section is asked again when it moves. */
  revision: number;
  confirm: (o: ConfirmOptions) => Promise<boolean>;
  hosts: Record<string, HostComponent>;
  readView: (view: string, params: Record<string, Json>) => Promise<ReadResult>;
  peekView: (view: string, params: Record<string, Json>) => ReadResult | undefined;
  /** The model actors the signed-in actor holds and the commands they grant (grants.ts). */
  grants: Grants;
  /** `actor.may(<command>)`. */
  may: (command: string) => boolean;
  /** A page shows for this actor (`navigation.visibility: by_actor_grants`). */
  pageAllowed: (page: string) => boolean;
}

/** The signed-in actor of fixture mode: `actor.yaml`, or `actors/<name>.yaml` chosen with `?actor=<name>`. */
export function fixtureActor(bundle: Bundle, search: string): Obj {
  const name = new URLSearchParams(search).get('actor');
  return (name && bundle.actors?.[name]) || bundle.actor;
}

export const App = createContext<AppCtx | null>(null);
export function useApp(): AppCtx {
  const a = useContext(App);
  if (!a) throw new Error('no app context');
  return a;
}

// ── Section results: what `header.total`, `title_from` and `section.<name>.row` read ────────

export interface SectionResult {
  status: ReadStatus;
  rows: Json[];
  total: number;
  selection?: Json;
}

export class SectionStore {
  private map = new Map<string, SectionResult>();
  private subs = new Set<() => void>();
  get(name: string): SectionResult | undefined { return this.map.get(name); }
  set(name: string, r: SectionResult) {
    const before = this.map.get(name);
    if (before && before.status === r.status && before.rows === r.rows && before.total === r.total && before.selection === r.selection) return;
    this.map.set(name, r);
    this.subs.forEach((f) => f());
  }
  subscribe = (f: () => void) => { this.subs.add(f); return () => { this.subs.delete(f); }; };
  version = 0;
}

export function useSectionResult(store: SectionStore, name: string | undefined): SectionResult | undefined {
  return useSyncExternalStore(store.subscribe, () => (name ? store.get(name) : undefined));
}

export interface PageCtx {
  page: Page;
  params: Record<string, string>;
  state: Record<string, Json>;
  setState: (name: string, v: Json) => void;
  sections: SectionStore;
  openOverlay: (name: string, handed: Record<string, Json>) => void;
  /** The scope expressions on this page evaluate in (plus row, draft, args where they apply). */
  scope: Scope;
}

export const PageContext = createContext<PageCtx | null>(null);
export function usePage(): PageCtx {
  const p = useContext(PageContext);
  if (!p) throw new Error('no page context');
  return p;
}

// ── Reads ──────────────────────────────────────────────────────────────────────────────────

export type ReadStatus = 'idle' | 'loading' | 'ready' | 'empty' | 'refreshing' | 'failed' | 'forbidden';

export interface ReadState {
  status: ReadStatus;
  rows: Json[];
  total: number;
  error?: string;
  retry: () => void;
  view?: string;
  params: Record<string, Json>;
}

const missing = (v: Json) => v === undefined || v === null || v === '';

/** The view and params of a read in a scope; `params` undefined when a bound param has no value yet. */
export function resolveRead(r: Reads | undefined, scope: Scope): { view?: string; params?: Record<string, Json> } {
  if (!r) return {};
  const view = r.view ?? r.placeholder;
  const params = values(r.params, scope);
  for (const v of Object.values(params)) if (missing(v)) return { view };
  return { view, params };
}

/** Reads a view for a section or a nested node, following the section lifecycle of ess-ui/1. */
export function useRead(r: Reads | undefined, scope: Scope): ReadState {
  const app = useApp();
  const { view, params } = resolveRead(r, scope);
  const key = view && params ? `${view}|${JSON.stringify(params)}` : '';
  const [attempt, setAttempt] = useState(0);
  const peek = view && params ? app.peekView(view, params) : undefined;
  const [st, setSt] = useState<{ key: string; status: ReadStatus; rows: Json[]; total: number; error?: string }>(() =>
    peek ? { key, status: peek.rows.length ? 'ready' : 'empty', rows: peek.rows, total: peek.total } : { key, status: key ? 'loading' : 'idle', rows: [], total: 0 },
  );
  useEffect(() => {
    if (!key || !view || !params) {
      setSt({ key, status: 'idle', rows: [], total: 0 });
      return;
    }
    let live = true;
    setSt((s) => (s.key === key && (s.status === 'ready' || s.status === 'empty') ? s : { key, status: s.rows.length && s.key !== key ? 'refreshing' : 'loading', rows: s.rows, total: s.total }));
    app.readView(view, params).then(
      (res) => live && setSt({ key, status: res.rows.length ? 'ready' : 'empty', rows: res.rows, total: res.total }),
      (err) => live && setSt({ key, status: 'failed', rows: [], total: 0, error: err instanceof NoFixture ? `No fixture answers the view ${err.view}.` : String(err?.message ?? err) }),
    );
    return () => { live = false; };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key, attempt, app.revision]);
  const retry = useCallback(() => setAttempt((a) => a + 1), []);
  const cur = st.key === key ? st : { status: (key ? 'loading' : 'idle') as ReadStatus, rows: [], total: 0, error: undefined };
  return { status: cur.status, rows: cur.rows, total: cur.total, error: cur.error, retry, view, params: params ?? {} };
}

/**
 * The params of a `label_from` read. ess-ui/1 reads a `label_from` view without params (gap 7 of
 * the pull request: it cannot pass them); this renderer's convention binds each param the model
 * gives the view by name, from the signed-in actor first (AlertRules(scope_id) reads the actor's
 * scope), then from the page params. `undefined` when a param has no value: the map is not read.
 */
export function labelFromParams(model: ModelMeta, view: string, actor: Obj | undefined, params: Record<string, Json> | undefined): Record<string, Json> | undefined {
  const out: Record<string, Json> = {};
  for (const p of model.views[view]?.params ?? []) {
    const v = missing(actor?.[p]) ? params?.[p] : actor![p];
    if (missing(v)) return undefined;
    out[p] = v;
  }
  return out;
}

/** `label_from`: the rows of a view read once, with the params `labelFromParams` binds, as a map key → label. */
export function useLabelMap(spec: { view: string; field: string; key?: string } | undefined, pageParams?: Record<string, Json>): Map<string, string> | undefined {
  const app = useApp();
  const params = spec ? labelFromParams(app.bundle.model, spec.view, app.actor, pageParams) : undefined;
  const [map, setMap] = useState<Map<string, string> | undefined>(() => (spec && params ? toMap(app.peekView(spec.view, params)?.rows, spec) : undefined));
  const sig = JSON.stringify(params);
  useEffect(() => {
    if (!spec || !params) return;
    let live = true;
    app.readView(spec.view, params).then((r) => live && setMap(toMap(r.rows, spec)), () => undefined);
    return () => { live = false; };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [spec?.view, spec?.field, spec?.key, sig]);
  return map;
}

function toMap(rows: Json[] | undefined, spec: { field: string; key?: string }): Map<string, string> | undefined {
  if (!rows) return undefined;
  const key = spec.key ?? 'id';
  return new Map(rows.map((r) => [String(r?.[key]), String(r?.[spec.field] ?? '')]));
}

// ── The app's own state: reads with a cache and a latency, commands, notifications ─────────

export function useAppRuntime(bundle: Bundle, route: Route, go: (h: string) => void, setQuery: (q: Record<string, Json>) => void, hosts: Record<string, HostComponent>) {
  const server = useMemo(() => new FixtureServer(bundle.fixtures), [bundle]);
  // Live mode (live.ts): the page's server named a control host. The signed-in actor keeps its
  // roles and takes the caller attributes the server was given.
  const live = useMemo(() => readLiveConfig(), []);
  const actor = useMemo(() => ({ ...fixtureActor(bundle, window.location.search), ...live?.caller }), [bundle, live]);
  const grants = useMemo(() => grantsOf(bundle.model, actor), [bundle, actor]);
  const routeRef = useRef(route);
  routeRef.current = route;
  const cache = useRef(new Map<string, ReadResult>());
  const pending = useRef(new Map<string, Promise<ReadResult>>());
  const latency = useMemo(() => {
    const q = new URLSearchParams(window.location.search).get('latency');
    return q === null ? 160 : Number(q);
  }, []);
  // A live read names the current page's actor, so its cache key does too.
  const liveKey = useCallback((view: string, params: Record<string, Json>) => {
    const who = readerActor(bundle.doc, routeRef.current.page, grants);
    return { who, key: `${who ?? ''}|${view}|${JSON.stringify(params)}` };
  }, [bundle, grants]);
  const readView = useCallback((view: string, params: Record<string, Json>) => {
    if (live) {
      // Every read asks the control host again (a page shows the last answer meanwhile, peekView);
      // the same read in flight is asked once.
      const { who, key } = liveKey(view, params);
      const inFlight = pending.current.get(key);
      if (inFlight) return inFlight;
      const next = liveRead(live.base, bundle.model, view, params, callerHeader(bundle.model, who, actor)).then(
        (r) => { pending.current.delete(key); cache.current.set(key, r); return r; },
        (e) => { pending.current.delete(key); cache.current.delete(key); throw e; },
      );
      pending.current.set(key, next);
      return next;
    }
    const key = `${view}|${JSON.stringify(params)}`;
    const hit = cache.current.get(key);
    if (hit) return Promise.resolve(hit);
    const p = pending.current.get(key);
    if (p) return p;
    const next = new Promise<ReadResult>((resolve, reject) => {
      setTimeout(() => {
        pending.current.delete(key);
        try {
          const r = server.read(view, params);
          cache.current.set(key, r);
          resolve(r);
        } catch (e) {
          reject(e);
        }
      }, latency);
    });
    pending.current.set(key, next);
    return next;
  }, [server, latency, live, liveKey, bundle, actor]);
  const peekView = useCallback((view: string, params: Record<string, Json>) => cache.current.get(live ? liveKey(view, params).key : `${view}|${JSON.stringify(params)}`), [live, liveKey]);

  const shellDecl = bundle.doc.shells.app?.state ?? {};
  const storeKey = (n: string) => `weft.${bundle.doc.app}.shell.${n}`;
  const [shell, setShellState] = useState<Record<string, Json>>(() => {
    const out: Record<string, Json> = {};
    for (const [n, d] of Object.entries<Obj>(shellDecl)) {
      const stored = d.store === 'local_storage' ? window.localStorage.getItem(storeKey(n)) : null;
      out[n] = stored !== null ? JSON.parse(stored) : d.default;
    }
    return out;
  });
  const setShell = useCallback((name: string, v: Json) => {
    setShellState((s) => ({ ...s, [name]: v }));
    if (shellDecl[name]?.store === 'local_storage') window.localStorage.setItem(storeKey(name), JSON.stringify(v));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const [toasts, setToasts] = useState<{ id: number; tone: Tone; title: string; body?: string }[]>([]);
  const nextId = useRef(1);
  const notify = useCallback((tone: Tone, title: string, body?: string) => {
    const id = nextId.current++;
    setToasts((t) => [...t.slice(-3), { id, tone, title, body }]);
    setTimeout(() => setToasts((t) => t.filter((x) => x.id !== id)), 6000);
  }, []);
  const dismiss = useCallback((id: number) => setToasts((t) => t.filter((x) => x.id !== id)), []);

  const [revision, setRevision] = useState(0);
  const runCommand = useCallback((command: string, input: Record<string, Json>) => {
    const rec: CommandRecord = { command, input, at: new Date().toISOString() };
    const w = window as unknown as { __weftCommands?: CommandRecord[] };
    (w.__weftCommands ??= []).push(rec);
    const shown = Object.entries(input).map(([k, v]) => `${k}: ${typeof v === 'object' ? JSON.stringify(v) : String(v)}`).join(', ');
    const short = command.split('.').pop();
    if (!live) {
      notify('success', `${short} sent`, `Fixture mode, no backend: ${command}${shown ? ` { ${shown} }` : ''}`);
      return;
    }
    // Live mode: the control host decides. An accepted command makes every section read again.
    const who = commandActor(bundle.model, bundle.doc, routeRef.current.page, grants, command);
    liveCommand(live.base, command, input, callerHeader(bundle.model, who, actor)).then(
      (a) => {
        if (a.accepted) {
          notify('success', `${short}: ${a.outcome}`, `The control host accepted ${command}.`);
          setRevision((r) => r + 1);
        } else {
          notify('danger', `${short} refused: ${a.outcome}`, `The control host answered ${a.status}${a.error ? ` (${a.error})` : ''} for ${command}${shown ? ` { ${shown} }` : ''}.`);
        }
      },
      (e) => notify('danger', `${short} failed`, String((e as Error)?.message ?? e)),
    );
  }, [notify, live, bundle, grants, actor]);

  const [confirmState, setConfirm] = useState<(ConfirmOptions & { resolve: (ok: boolean) => void }) | null>(null);
  const confirm = useCallback((o: ConfirmOptions) => new Promise<boolean>((resolve) => setConfirm({ ...o, resolve })), []);

  const may = useCallback((c: string) => grants.commands.has(c), [grants]);
  const pageAllowed = useCallback((p: string) => allowedPage(bundle.doc, p, grants), [bundle, grants]);

  const app: AppCtx = {
    bundle, doc: bundle.doc, server, live: !!live, actor, route, go, setQuery, shell, setShell, notify, runCommand, revision, confirm, hosts, readView, peekView, grants, may, pageAllowed,
  };
  return { app, toasts, dismiss, confirmState, closeConfirm: (ok: boolean) => { confirmState?.resolve(ok); setConfirm(null); } };
}
