// The secrets list of the account console (story claude-member-secrets; the host slot
// `secrets/sections/rows` of ui/account.ui.yaml). It draws the collection the slot stands in for
// (the rows of weft.secrets.Secrets with the grants of a secret on expand and the row actions
// version and grant) and adds what ess-ui/1 cannot: a secret a provider manages is hidden until
// "Show managed secrets" is on. Which provider manages a secret is the field `managed_by` of the
// rows of weft.secrets.Secrets (story cloudspec-pin-5535eb3), shown in the column Managed by.

import { useCallback, useMemo, useState } from 'react';
import { usePage } from '../renderer/runtime.tsx';
import type { HostComponent } from '../renderer/runtime.tsx';
import { Collection } from '../renderer/nodes/Collection.tsx';
import type { Json, Obj } from '../renderer/types.ts';
import { hiddenCount, secretRows } from './secrets-data.ts';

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

const SecretList: HostComponent = (p) => {
  const page = usePage();
  const [show, setShow] = useState(false);
  const node = useMemo(() => listNode(p.slot), [p.slot]);
  const pick = useCallback((rows: Json[]) => secretRows(rows, show), [show]);
  const hidden = show ? 0 : hiddenCount(p.rows ?? []);
  return (
    <>
      <div className="section-bar secrets-bar">
        <label className="filter-choice">
          <input type="checkbox" className="toggle" checked={show} onChange={(e) => setShow(e.target.checked)} />
          <span>Show managed secrets</span>
        </label>
        {hidden > 0 && <span className="muted">{hidden === 1 ? '1 secret managed by a provider is hidden.' : `${hidden} secrets managed by a provider are hidden.`}</span>}
      </div>
      <Collection node={node} scope={page.scope} title="Secrets" report={p.report} pick={pick} />
    </>
  );
};
SecretList.reportsRows = true;

export const secretHosts: Record<string, HostComponent> = { SecretList };
