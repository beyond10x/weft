// The secrets list of the account console (story claude-member-secrets): a secret a provider
// manages (the control host's GET /weft/managed-secrets) is hidden unless "Show managed secrets"
// is on, and names its provider; src/hosts/secrets-data.ts, over the rows of the fixtures.

import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { parse } from 'yaml';
import { describe, expect, it } from 'vitest';
import { hiddenCount, managedOf, secretRows } from '../src/hosts/secrets-data.ts';
import type { Json } from '../src/renderer/types.ts';

const FIXTURES = join(fileURLToPath(new URL('..', import.meta.url)), 'ui', 'fixtures', 'account');
const fixture = (file: string): Json => parse(readFileSync(join(FIXTURES, file), 'utf8'));

const row = (name: string, scope: string): Json => ({ secret_id: `id-${name}`, name, scope, state: 'Active' });

describe('managed secrets', () => {
  const rows = [row('claude-acct0', 'Platform'), row('model-credential-k', 'Platform'), row('claude-acct0', 'Account'), row('registry-pull', 'Account')];
  const managed = managedOf({ rows: [{ name: 'claude-acct0', managed_by: 'claude' }] });

  it('are hidden by default: only a Platform secret of a name the control host lists', () => {
    expect(secretRows(rows, managed, false).map((r) => `${r.scope}/${r.name}/${r.managed_by}`)).toEqual([
      'Platform/model-credential-k/null',
      'Account/claude-acct0/null',
      'Account/registry-pull/null',
    ]);
    expect(hiddenCount(rows, managed)).toBe(1);
  });

  it('are shown with the flag, each naming its provider', () => {
    const shown = secretRows(rows, managed, true);
    expect(shown).toHaveLength(4);
    expect(shown[0]).toEqual({ ...rows[0], managed_by: 'claude' });
  });

  it('a body without rows, or rows without both strings, names none', () => {
    for (const body of [null, {}, { rows: 'x' }, { rows: [{ name: 'claude-acct0' }, { managed_by: 'claude' }, { name: 3, managed_by: 'claude' }] }]) {
      expect(managedOf(body as Json).size).toBe(0);
    }
  });

  it('the fixtures: the account console hides claude-acct0 until the flag is on', () => {
    const secrets: Json[] = fixture('services.yaml').views['weft.secrets.Secrets'].rows;
    const known = managedOf(fixture('hosts/SecretList.yaml').answer);
    expect([...known]).toEqual([['claude-acct0', 'claude']]);
    const names = (show: boolean) => secretRows(secrets, known, show).map((r) => r.name);
    expect(names(false)).not.toContain('claude-acct0');
    expect(names(true)).toContain('claude-acct0');
    expect(names(true)).toHaveLength(secrets.length);
  });
});
