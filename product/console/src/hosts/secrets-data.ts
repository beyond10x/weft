// The secrets list of the account console (story claude-member-secrets): which secrets a provider
// manages, from the control host's `GET /weft/managed-secrets` (weft-bin's member_grants.rs), and
// the rows the list shows. No React here: test/secrets.test.ts tests it.

import type { Json } from '../renderer/types.ts';

/** The control host's list of the secrets its providers manage. */
export const MANAGED_PATH = '/weft/managed-secrets';

/** The provider that manages each secret, by secret name, from the body `{rows: [{name, managed_by}]}`. */
export function managedOf(body: Json): Map<string, string> {
  const out = new Map<string, string>();
  const rows = body && typeof body === 'object' && Array.isArray(body.rows) ? body.rows : [];
  for (const row of rows) {
    if (row && typeof row.name === 'string' && typeof row.managed_by === 'string') out.set(row.name, row.managed_by);
  }
  return out;
}

/**
 * The rows of the list: each row with `managed_by` (the provider, or null). A managed secret is a
 * `Platform` secret of a name the control host lists; it is left out unless `show` is on.
 */
export function secretRows(rows: Json[], managed: Map<string, string>, show: boolean): Json[] {
  const out: Json[] = [];
  for (const row of rows) {
    const by = row?.scope === 'Platform' ? managed.get(String(row?.name ?? '')) : undefined;
    if (by !== undefined && !show) continue;
    out.push({ ...row, managed_by: by ?? null });
  }
  return out;
}

/** How many of `rows` the list hides while `show` is off. */
export function hiddenCount(rows: Json[], managed: Map<string, string>): number {
  return rows.filter((row) => row?.scope === 'Platform' && managed.has(String(row?.name ?? ''))).length;
}
