// The secrets list of the account console (story claude-member-secrets, story
// cloudspec-pin-5535eb3): a secret a provider manages (its `managed_by` in the rows of
// weft.secrets.Secrets) is hidden unless "Show managed secrets" is on, and names its provider;
// src/hosts/secrets-data.ts, over the rows of the fixtures.

import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { parse } from 'yaml';
import { describe, expect, it } from 'vitest';
import { hiddenCount, isManaged, secretRows } from '../src/hosts/secrets-data.ts';
import type { Json } from '../src/renderer/types.ts';

const FIXTURES = join(fileURLToPath(new URL('..', import.meta.url)), 'ui', 'fixtures', 'account');
const fixture = (file: string): Json => parse(readFileSync(join(FIXTURES, file), 'utf8'));

const row = (name: string, scope: string, managed_by?: string | null): Json => {
  const out: Json = { secret_id: `id-${name}`, name, scope, state: 'Active' };
  if (managed_by !== undefined) out.managed_by = managed_by;
  return out;
};

describe('managed secrets', () => {
  // An account member's secret (made by the control host, managed_by the provider) and secrets an
  // operator made: one of the same kind and name without the field, one with it null, one of
  // another scope.
  const rows = [
    row('claude-acct0', 'Platform', 'claude'),
    row('claude-acct1', 'Platform'),
    row('model-credential-k', 'Platform', null),
    row('registry-pull', 'Account'),
  ];

  it('are hidden by default: only a row whose managed_by names a provider', () => {
    expect(secretRows(rows, false).map((r) => `${r.scope}/${r.name}/${r.managed_by}`)).toEqual([
      'Platform/claude-acct1/null',
      'Platform/model-credential-k/null',
      'Account/registry-pull/null',
    ]);
    expect(hiddenCount(rows)).toBe(1);
  });

  it('are shown with the flag, each naming its provider', () => {
    const shown = secretRows(rows, true);
    expect(shown).toHaveLength(4);
    expect(shown[0]).toEqual(rows[0]);
    expect(shown[1]).toEqual({ ...rows[1], managed_by: null });
  });

  it('a managed_by that is not a non-empty string names no provider', () => {
    for (const managed_by of [undefined, null, '', 3, {}]) {
      expect(isManaged({ name: 'x', scope: 'Platform', managed_by } as Json)).toBe(false);
    }
    expect(isManaged(null as Json)).toBe(false);
  });

  it('the fixtures: the account console hides claude-acct0 until the flag is on', () => {
    const secrets: Json[] = fixture('services.yaml').views['weft.secrets.Secrets'].rows;
    expect(secrets.filter(isManaged).map((r) => [r.name, r.managed_by])).toEqual([['claude-acct0', 'claude']]);
    const names = (show: boolean) => secretRows(secrets, show).map((r) => r.name);
    expect(names(false)).not.toContain('claude-acct0');
    expect(names(true)).toContain('claude-acct0');
    expect(names(true)).toHaveLength(secrets.length);
  });
});
