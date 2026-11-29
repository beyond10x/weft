// The host components of the operator console's page model_gateway (story
// console-model-gateway-page): how to call the model gateway, its models and their route, the
// capacity per model, the credential pool's members and sessions, and the providers of the control
// host. ess-ui/1 reads views of the ESS model through the control host; the gateway and the pool
// are services of a formation with their own HTTP answers (GET /models, GET /views/<View>), so
// each section is a host slot. The console's server forwards them (build/services.ts); a part that
// is not configured or does not answer shows so, with its address, and the other parts still show.
// In fixture mode every answer comes from ui/fixtures/operator/hosts/ModelGateway.yaml.
//
// A table is a list of columns (label and cell). Since cloudspec a910c53 a member shows its state
// and rejected_reason, a session its ended_reason, and the capacity comes from the pool's view
// Capacity (computed from Members for an older pool that answers it 404). A member shows the
// provider that contributed it (provider_id, story provider-members-in-pool), — for none.

import { useEffect, useMemo, useState } from 'react';
import type { ReactNode } from 'react';
import { useApp } from '../renderer/runtime.tsx';
import type { HostComponent } from '../renderer/runtime.tsx';
import { callerHeader, readLiveConfig } from '../renderer/live.ts';
import { Badge, EmptyState, ScrollRegion, Skeleton } from '../ui/kit.tsx';
import { Icon } from '../ui/Icon.tsx';
import * as fmt from '../renderer/format.ts';
import type { Json } from '../renderer/types.ts';
import { SERVICES_CONFIG_ID, capacity, capacityOfView, curlRequest, epochIso, epochText, memberStatus, modelKey, parseServices, routeOf, rowsOf, sessionStatus } from './gateway-data.ts';
import type { CapacityRow, CapacityViewRow, GatewayModel, Member, ServicesConfig, Session } from './gateway-data.ts';

type Part = 'gateway' | 'pool' | 'control';

const PART_NAME: Record<Part, string> = { gateway: 'The gateway', pool: 'The pool', control: 'The control host' };
const PART_VARIABLE: Record<Part, string> = { gateway: 'WEFT_GATEWAY_URL', pool: 'WEFT_POOL_URL', control: 'WEFT_CONTROL_URL' };
/** The actor GET /weft/providers answers (weft-bin's providers.rs). */
const PROVIDER_READER = 'weft.actors.ClusterOperator';

type Answer =
  | { state: 'loading'; address?: string }
  | { state: 'ready'; address?: string; body: Json }
  | { state: 'unconfigured' }
  | { state: 'failed'; address?: string; status: number; unreachable: boolean; detail: string };

type Fetched = { ok: true; body: Json } | { ok: false; status: number; unreachable: boolean; detail: string };

/** The same GET in flight is asked once (Capacity and Pool members both read Members). */
const inFlight = new Map<string, Promise<Fetched>>();

function fetchJson(url: string, headers: Record<string, string>): Promise<Fetched> {
  const key = `${url}|${JSON.stringify(headers)}`;
  const known = inFlight.get(key);
  if (known) return known;
  const next = (async (): Promise<Fetched> => {
    let res: Response;
    try {
      res = await fetch(url, { headers: { accept: 'application/json', ...headers } });
    } catch (e) {
      return { ok: false, status: 0, unreachable: true, detail: String((e as Error)?.message ?? e) };
    }
    const text = await res.text();
    if (!res.ok) return { ok: false, status: res.status, unreachable: res.headers.get('x-weft-unreachable') === '1', detail: text.trim().slice(0, 300) };
    try {
      return { ok: true, body: JSON.parse(text) };
    } catch {
      return { ok: false, status: res.status, unreachable: false, detail: 'The answer is not JSON.' };
    }
  })().finally(() => inFlight.delete(key));
  inFlight.set(key, next);
  return next;
}

function readServices(): ServicesConfig | undefined {
  if (typeof document === 'undefined') return undefined;
  return parseServices(document.getElementById(SERVICES_CONFIG_ID)?.textContent);
}

/** The answer of `part` to `GET <path>`: from the fixture in fixture mode, else through the console's server. */
function useAnswer(part: Part, path: string): Answer {
  const app = useApp();
  const services = useMemo(readServices, []);
  const fixture = !app.live && !services;
  const fixtureAnswer = useMemo((): Answer | undefined => {
    if (!fixture) return undefined;
    const p = app.bundle.hosts?.ModelGateway?.[part];
    const body = p?.answers?.[path];
    if (body === undefined) return { state: 'failed', address: p?.address, status: 0, unreachable: true, detail: `No fixture answers ${path}.` };
    return { state: 'ready', address: p.address, body };
  }, [fixture, app.bundle, part, path]);
  const request = useMemo((): { url: string; headers: Record<string, string>; address?: string } | undefined => {
    if (fixture) return undefined;
    if (part === 'control') {
      const live = readLiveConfig();
      if (!live) return undefined;
      return { url: `${live.base}${path.replace(/^\//, '')}`, headers: { 'X-Weft-Caller': callerHeader(app.bundle.model, PROVIDER_READER, app.actor) } };
    }
    const s = services?.[part];
    return s ? { url: `${s.base}${path.replace(/^\//, '')}`, headers: {}, address: s.address } : undefined;
  }, [fixture, part, path, services, app.bundle, app.actor]);
  const [answer, setAnswer] = useState<Answer>(() => fixtureAnswer ?? (request ? { state: 'loading', address: request.address } : { state: 'unconfigured' }));
  useEffect(() => {
    if (fixtureAnswer) { setAnswer(fixtureAnswer); return; }
    if (!request) { setAnswer({ state: 'unconfigured' }); return; }
    let on = true;
    fetchJson(request.url, request.headers).then((r) => {
      if (!on) return;
      setAnswer(r.ok ? { state: 'ready', address: request.address, body: r.body } : { state: 'failed', address: request.address, status: r.status, unreachable: r.unreachable, detail: r.detail });
    });
    return () => { on = false; };
  }, [fixtureAnswer, request]);
  return answer;
}

/** The answer drawn: a skeleton, the part as not configured or failed with its address, or `children`. */
function Answered({ part, path, answer, children }: { part: Part; path: string; answer: Answer; children: (body: Json) => ReactNode }) {
  if (answer.state === 'loading') return <Skeleton rows={3} />;
  if (answer.state === 'unconfigured') return <EmptyState title="Not configured" message={`${PART_NAME[part]} has no address: start the console's server with ${PART_VARIABLE[part]}.`} />;
  if (answer.state === 'failed') {
    const where = answer.address ? `${PART_NAME[part]} at ${answer.address}` : PART_NAME[part];
    return (
      <div className="error-state" role="alert">
        <Icon name="alert" size={20} />
        <div>
          <p className="error-title">{answer.unreachable ? `${where} is unreachable` : `${where} answered ${answer.status}`}</p>
          <p className="error-message">GET {path}{answer.detail ? `: ${answer.detail}` : ''}</p>
        </div>
      </div>
    );
  }
  return <>{children(answer.body)}</>;
}

interface Column<R> {
  label: string;
  cell: (row: R) => ReactNode;
  num?: boolean;
}

/** A table of rows in a box that scrolls sideways with a cue; the first column heads each row. */
function RowsTable<R>({ label, columns, rows, rowKey }: { label: string; columns: Column<R>[]; rows: R[]; rowKey: (row: R) => string }) {
  return (
    <ScrollRegion className="table-wrap" label={label}>
      <table className="table">
        <caption className="sr-only">{label}</caption>
        <thead>
          <tr>{columns.map((c) => <th key={c.label} scope="col" className={c.num ? 'cell-num' : undefined}>{c.label}</th>)}</tr>
        </thead>
        <tbody>
          {rows.map((r) => (
            <tr key={rowKey(r)}>
              {columns.map((c, i) => (i === 0
                ? <th key={c.label} scope="row" className={c.num ? 'cell-num' : undefined}>{c.cell(r)}</th>
                : <td key={c.label} className={c.num ? 'cell-num' : undefined}>{c.cell(r)}</td>))}
            </tr>
          ))}
        </tbody>
      </table>
    </ScrollRegion>
  );
}

const nowSeconds = () => Math.floor(Date.now() / 1000);
const num = (v: Json) => (v === null || v === undefined ? '—' : fmt.number(v));
const mono = (v: Json) => (v === null || v === undefined || v === '' ? <span className="muted">—</span> : <code className="gw-code">{String(v)}</code>);
const When = ({ at }: { at: number | null | undefined }) => {
  const iso = epochIso(at);
  return iso ? <time dateTime={iso} title={iso}>{epochText(at)}</time> : <span className="muted">—</span>;
};
const ROUTE_TEXT = { local: 'Local runtime', hosted: 'Provider through the pool' } as const;

function modelsOf(body: Json): GatewayModel[] {
  const list = Array.isArray(body?.models) ? body.models : [];
  return list.filter((m: Json) => m && typeof m.name === 'string').map((m: Json) => ({ name: m.name, version: String(m.version ?? ''), upstream: typeof m.upstream === 'string' ? m.upstream : undefined }));
}

/** The members of the pool when it answered; undefined otherwise (a route then comes from the gateway only). */
function useMembers(): { answer: Answer; members?: Member[] } {
  const answer = useAnswer('pool', '/views/Members');
  const members = answer.state === 'ready' ? (rowsOf(answer.body) as Member[] | undefined) : undefined;
  return { answer, members };
}

/** The gateway's address and one curl request each for a local and a remote model. */
const GatewayUse: HostComponent = () => {
  const answer = useAnswer('gateway', '/models');
  const { members } = useMembers();
  return (
    <Answered part="gateway" path="/models" answer={answer}>
      {(body) => {
        const address = answer.state === 'ready' ? answer.address ?? '' : '';
        const models = modelsOf(body);
        const first = (route: 'local' | 'hosted') => models.find((m) => routeOf(m, members) === route);
        const examples = [
          { route: 'local' as const, model: first('local'), word: 'local' },
          { route: 'hosted' as const, model: first('hosted'), word: 'remote' },
        ];
        return (
          <div className="gw-use">
            <dl className="props">
              <div className="prop prop-wide"><dt>Address</dt><dd><code className="gw-code">{address}</code></dd></div>
            </dl>
            {examples.map(({ route, model, word }) => (model ? (
              <section key={route} className="gw-curl" aria-label={`curl request for the ${word} model ${modelKey(model)}`}>
                <p className="gw-curl-head">{word === 'local' ? 'A local model' : 'A remote model'}: <code className="gw-code">{modelKey(model)}</code> · {ROUTE_TEXT[route]}</p>
                <pre className="gw-pre">{curlRequest(address, model)}</pre>
              </section>
            ) : (
              <p key={route} className="muted">The gateway serves no {word} model.</p>
            )))}
          </div>
        );
      }}
    </Answered>
  );
};

/** The models of GET /models and the route each takes. */
const GatewayModels: HostComponent = () => {
  const answer = useAnswer('gateway', '/models');
  const { members } = useMembers();
  const columns: Column<GatewayModel>[] = [
    { label: 'Model', cell: (m) => mono(modelKey(m)) },
    { label: 'Route', cell: (m) => { const r = routeOf(m, members); return r ? <Badge tone={r === 'local' ? 'info' : 'neutral'}>{ROUTE_TEXT[r]}</Badge> : <span className="muted">Not stated</span>; } },
  ];
  return (
    <Answered part="gateway" path="/models" answer={answer}>
      {(body) => {
        const models = modelsOf(body);
        return models.length ? <RowsTable label="Models" columns={columns} rows={models} rowKey={modelKey} /> : <EmptyState message="The gateway serves no model." />;
      }}
    </Answered>
  );
};

/**
 * Capacity per model from the pool's view Capacity; an older pool answers it 404, and then the
 * capacity is computed from its members.
 */
const PoolCapacity: HostComponent = () => {
  const view = useAnswer('pool', '/views/Capacity');
  const { answer: membersAnswer, members } = useMembers();
  const older = view.state === 'failed' && view.status === 404;
  const answer = older ? membersAnswer : view;
  const path = older ? '/views/Members' : '/views/Capacity';
  const now = nowSeconds();
  const columns: Column<CapacityRow>[] = [
    { label: 'Model', cell: (r) => mono(r.model) },
    { label: 'Free sessions', cell: (r) => `${fmt.number(r.free)} of ${fmt.number(r.cap)} free` },
    { label: 'Remaining tokens', cell: (r) => fmt.number(r.remaining), num: true },
    { label: 'Next reset', cell: (r) => <When at={r.next_reset} /> },
    { label: 'Members', cell: (r) => (r.exhausted ? `${r.members}, ${r.exhausted} exhausted` : String(r.members)) },
  ];
  return (
    <Answered part="pool" path={path} answer={answer}>
      {(body) => {
        const rows = older ? capacity(members ?? [], now) : capacityOfView((rowsOf(body) ?? []) as CapacityViewRow[], members, now);
        return rows.length ? <RowsTable label="Capacity" columns={columns} rows={rows} rowKey={(r) => r.model} /> : <EmptyState message="The pool has no active member: no remote model has capacity." />;
      }}
    </Answered>
  );
};

/** The pool's members: each secret by name, never a value. */
const PoolMembers: HostComponent = () => {
  const { answer, members } = useMembers();
  const now = nowSeconds();
  const columns: Column<Member>[] = [
    { label: 'Member', cell: (m) => mono(m.member_id) },
    { label: 'Status', cell: (m) => { const s = memberStatus(m, now); return <Badge tone={s.tone}>{s.label}</Badge>; } },
    { label: 'Secret', cell: (m) => mono(m.secret) },
    { label: 'Model', cell: (m) => mono(m.model) },
    { label: 'Provider', cell: (m) => mono(m.provider_id ?? null) },
    { label: 'Live / cap', cell: (m) => `${num(m.live)} / ${num(m.cap)}`, num: true },
    { label: 'Remaining', cell: (m) => num(m.remaining), num: true },
    { label: 'Resets at', cell: (m) => <When at={m.resets_at} /> },
    { label: 'Rejected', cell: (m) => (m.rejected_reason ? <>{mono(m.rejected_reason)} <When at={m.rejected_at} /></> : <span className="muted">—</span>) },
  ];
  return (
    <Answered part="pool" path="/views/Members" answer={answer}>
      {() => (members?.length ? <RowsTable label="Pool members" columns={columns} rows={members} rowKey={(m) => m.member_id} /> : <EmptyState message="The pool has no member." />)}
    </Answered>
  );
};

/** The pool's sessions, ended and expired ones too. */
const PoolSessions: HostComponent = () => {
  const answer = useAnswer('pool', '/views/Sessions');
  const columns: Column<Session>[] = [
    { label: 'Session', cell: (s) => mono(s.session_id) },
    { label: 'State', cell: (s) => { const st = sessionStatus(s); return <Badge tone={st.tone}>{st.label}</Badge>; } },
    { label: 'Member', cell: (s) => mono(s.member_id) },
    { label: 'Model', cell: (s) => mono(s.model) },
    { label: 'Held until', cell: (s) => <When at={s.held_until} /> },
    { label: 'Used at', cell: (s) => <When at={s.used_at} /> },
    { label: 'Tokens spent', cell: (s) => num(s.tokens_spent), num: true },
    { label: 'Ended reason', cell: (s) => mono(s.ended_reason) },
  ];
  return (
    <Answered part="pool" path="/views/Sessions" answer={answer}>
      {(body) => {
        const sessions = (rowsOf(body) ?? []) as Session[];
        return sessions.length ? <RowsTable label="Sessions" columns={columns} rows={sessions} rowKey={(s) => s.session_id} /> : <EmptyState message="The pool holds no session." />;
      }}
    </Answered>
  );
};

interface ProviderRow {
  name: string;
  adapter?: string;
  contributes?: string[];
  secret?: string;
  state?: string;
  reason?: string | null;
  machines?: Json[];
  offerings?: Json[];
}

const PROVIDER_TONE: Record<string, 'success' | 'warning' | 'danger' | 'neutral'> = { Ready: 'success', Registered: 'warning', Failing: 'danger', Retired: 'neutral' };

function listed(p: ProviderRow): string {
  const parts: string[] = [];
  const offerings = p.offerings ?? [];
  const machines = p.machines ?? [];
  if (offerings.length) parts.push(offerings.map((o) => String(o?.name ?? o?.id ?? '')).join(', '));
  if (machines.length) parts.push(`${machines.length} machine type${machines.length === 1 ? '' : 's'}`);
  return parts.join('; ') || '—';
}

/** The providers of GET /weft/providers with state, reason and what each contributes. */
const GatewayProviders: HostComponent = () => {
  const answer = useAnswer('control', '/providers');
  const columns: Column<ProviderRow>[] = [
    { label: 'Provider', cell: (p) => mono(p.name) },
    { label: 'State', cell: (p) => (p.state ? <Badge tone={PROVIDER_TONE[p.state] ?? 'neutral'}>{p.state}</Badge> : '—') },
    { label: 'Reason', cell: (p) => mono(p.reason) },
    { label: 'Contributes', cell: (p) => (p.contributes?.length ? p.contributes.join(', ') : '—') },
    { label: 'Listed', cell: (p) => listed(p) },
    { label: 'Adapter', cell: (p) => mono(p.adapter) },
    { label: 'Secret', cell: (p) => mono(p.secret) },
  ];
  return (
    <Answered part="control" path="/weft/providers" answer={answer}>
      {(body) => {
        const rows = (rowsOf(body) ?? []) as ProviderRow[];
        return rows.length ? <RowsTable label="Providers" columns={columns} rows={rows} rowKey={(p) => p.name} /> : <EmptyState message="The control host has no provider." />;
      }}
    </Answered>
  );
};

export const gatewayHosts: Record<string, HostComponent> = {
  GatewayUse,
  GatewayModels,
  PoolCapacity,
  PoolMembers,
  PoolSessions,
  GatewayProviders,
};
