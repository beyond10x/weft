// The secrets list of the account console (story claude-member-secrets; the host slot
// `secrets/sections/rows` of ui/account.ui.yaml). It draws the collection the slot stands in for
// (the rows of weft.secrets.Secrets with the grants of a secret on expand and the row actions
// version and grant) and adds what ess-ui/1 cannot: a secret a provider manages is hidden until
// "Show managed secrets" is on, and names its provider in the column Managed by. Which secrets a
// provider manages is the control host's `GET /weft/managed-secrets` (fixture mode:
// `fixtures/account/hosts/SecretList.yaml`, the same body), until weft.secrets.Secret has a field
// for it. A refusal (403: the signed-in actor is not of the platform's scope) means no secret of
// this scope is managed; another failure shows every row and says so.

import { useCallback, useEffect, useMemo, useState } from 'react';
import { useApp, usePage } from '../renderer/runtime.tsx';
import type { HostComponent } from '../renderer/runtime.tsx';
import { callerHeader, readLiveConfig, readerActor } from '../renderer/live.ts';
import { Collection } from '../renderer/nodes/Collection.tsx';
import type { Json, Obj } from '../renderer/types.ts';
import { MANAGED_PATH, hiddenCount, managedOf, secretRows } from './secrets-data.ts';

type Managed = { state: 'loading' } | { state: 'ready'; by: Map<string, string> } | { state: 'failed'; detail: string };

/** The collection the slot stands in for, with the column Managed by. */
function listNode(slot: Obj): Obj {
  return {
    name: slot.name,
    component: 'collection',
    reads: { ...slot.reads, filter: 'row contains state.search' },
    columns: [
      { name: 'name', field: 'name', label: 'Secret' },
      { name: 'scope', field: 'scope', as: 'badge', tone: 'info' },
      { name: 'path', field: 'path', label: 'Path' },
      { name: 'backend_id', field: 'backend_id', label: 'Backend', label_from: { view: 'weft.secrets.SecretBackends', field: 'name', key: 'backend_id' } },
      { name: 'state', field: 'state', as: 'badge', tone_by: 'lifecycle' },
      { name: 'managed_by', field: 'managed_by', label: 'Managed by' },
    ],
    expand: {
      component: 'collection',
      reads: { view: 'weft.secrets.SecretGrants', key: 'grant_id', params: { secret_id: 'row.secret_id' } },
      columns: [
        { name: 'identity', field: 'identity', label: 'Workload identity' },
        { name: 'mode', field: 'mode', as: 'badge', tone: 'neutral' },
        { name: 'target', field: 'target' },
        { name: 'pin', field: 'pin', as: 'badge', tone: 'info' },
        { name: 'state', field: 'state', as: 'badge', tone_by: 'lifecycle' },
      ],
    },
    row_actions: [
      { name: 'version', opens: 'version', label: 'New version' },
      { name: 'grant', opens: 'grant', label: 'Grant' },
    ],
  };
}

/** The secrets the control host names as managed: from the fixture, or `GET /weft/managed-secrets`. */
function useManaged(data: Json): Managed {
  const app = useApp();
  const page = usePage();
  const fixture = useMemo((): Managed | undefined => (app.live ? undefined : { state: 'ready', by: managedOf(data?.answer) }), [app.live, data]);
  const [managed, setManaged] = useState<Managed>(fixture ?? { state: 'loading' });
  useEffect(() => {
    if (fixture) { setManaged(fixture); return; }
    const live = readLiveConfig();
    if (!live) { setManaged({ state: 'failed', detail: 'no control host is configured' }); return; }
    const header = callerHeader(app.bundle.model, readerActor(app.doc, page.page.name, app.grants), app.actor);
    let on = true;
    fetch(`${live.base}${MANAGED_PATH.replace(/^\//, '')}`, { headers: { accept: 'application/json', 'X-Weft-Caller': header } }).then(
      async (res) => {
        if (!on) return;
        if (res.status === 403) { setManaged({ state: 'ready', by: new Map() }); return; }
        if (!res.ok) { setManaged({ state: 'failed', detail: `the control host answered ${res.status}` }); return; }
        const body = await res.json().catch(() => undefined);
        if (on) setManaged({ state: 'ready', by: managedOf(body) });
      },
      (e) => on && setManaged({ state: 'failed', detail: String((e as Error)?.message ?? e) }),
    );
    return () => { on = false; };
  }, [fixture, app.bundle, app.doc, app.grants, app.actor, app.revision, page.page.name]);
  return managed;
}

const SecretList: HostComponent = (p) => {
  const page = usePage();
  const managed = useManaged(p.data);
  const [show, setShow] = useState(false);
  const node = useMemo(() => listNode(p.slot), [p.slot]);
  const by = managed.state === 'ready' ? managed.by : undefined;
  const pick = useCallback((rows: Json[]) => secretRows(rows, by ?? new Map(), show), [by, show]);
  const hidden = by && !show ? hiddenCount(p.rows ?? [], by) : 0;
  if (managed.state === 'loading') return null;
  return (
    <>
      <div className="section-bar secrets-bar">
        <label className="filter-choice">
          <input type="checkbox" className="toggle" checked={show} onChange={(e) => setShow(e.target.checked)} />
          <span>Show managed secrets</span>
        </label>
        {hidden > 0 && <span className="muted">{hidden === 1 ? '1 secret managed by a provider is hidden.' : `${hidden} secrets managed by a provider are hidden.`}</span>}
        {managed.state === 'failed' && <span className="muted" role="status">Every secret is shown: the managed secrets are not known ({managed.detail}).</span>}
      </div>
      <Collection node={node} scope={page.scope} title="Secrets" report={p.report} pick={pick} />
    </>
  );
};
SecretList.reportsRows = true;

export const secretHosts: Record<string, HostComponent> = { SecretList };
