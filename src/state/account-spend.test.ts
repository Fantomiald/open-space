import assert from 'node:assert/strict';
import { test } from 'node:test';
import type { AccountInfo } from '../../shared/protocol.ts';
import { formatDollars } from '../lib/format.ts';
import { amountText, spentText, uncountedMark, uncountedText } from './account-spend.ts';

const account = (more: Partial<AccountInfo>): AccountInfo => ({ id: 'a', name: 'Router', loggedIn: true, quota: null, api: { provider: 'openrouter', models: {} }, ...more }) as AccountInfo;
const amount = (spent: string, budget: string | null = null) => (budget ? `${spent} ce mois sur ${budget}` : `${spent} ce mois`);

test('an amount says when it misses some costs, with and without a budget', () => {
  const capped = { provider: 'openrouter' as const, models: {}, budget: 5 };
  assert.equal(spentText(account({ spent: 1.5, uncounted: ['acme/unknown'] })), `${amount(formatDollars(1.5))} · des coûts non comptés`);
  assert.equal(spentText(account({ api: capped, uncounted: ['acme/unknown'] })), `${amount(formatDollars(0), formatDollars(5))} · des coûts non comptés`);
});

test('an amount that misses nothing reads as before', () => {
  assert.equal(spentText(account({ spent: 1.5, uncounted: [] })), amount(formatDollars(1.5)));
  assert.equal(spentText(account({})), amount(formatDollars(0)));
});

test('the account says which models are not counted, and nothing when all are', () => {
  assert.equal(uncountedText(account({ uncounted: ['acme/unknown', 'acme/other'] })), 'Non compté: acme/unknown, acme/other, prix inconnu. Le montant et le budget n\'en tiennent pas compte.');
  assert.equal(uncountedText(account({ uncounted: [] })), null);
  assert.equal(uncountedText(account({})), null);
});

test('a row too narrow for both has the amount and the warning apart', () => {
  const some = account({ spent: 1.5, uncounted: ['acme/unknown'] });
  assert.equal(amountText(some), amount(formatDollars(1.5)));
  assert.equal(uncountedMark(some), 'des coûts non comptés');
  assert.equal(uncountedMark(account({ uncounted: [] })), undefined);
});
