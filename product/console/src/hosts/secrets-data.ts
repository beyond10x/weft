// The secrets list of the account console (story claude-member-secrets, story
// cloudspec-pin-5535eb3): which secrets a provider manages, from the field `managed_by` of the
// rows of weft.secrets.Secrets (set only by the CreateSecret the control host sends for a
// provider), and the rows the list shows. No React here: test/secrets.test.ts tests it.

import type { Json } from '../renderer/types.ts';

/** Whether a provider manages `row`: its `managed_by` names one (a non-empty string). */
export function isManaged(row: Json): boolean {
  return typeof row?.managed_by === 'string' && row.managed_by !== '';
}

/**
 * The rows of the list, each with `managed_by` (the provider, or null). A managed secret is left
 * out unless `show` is on.
 */
export function secretRows(rows: Json[], show: boolean): Json[] {
  const out: Json[] = [];
  for (const row of rows) {
    const managed = isManaged(row);
    if (managed && !show) continue;
    out.push({ ...row, managed_by: managed ? row.managed_by : null });
  }
  return out;
}

/** How many of `rows` the list hides while `show` is off. */
export function hiddenCount(rows: Json[]): number {
  return rows.filter(isManaged).length;
}
