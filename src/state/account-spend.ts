// What an account with a key spent this month, in words, and whether that amount has everything.
import type { AccountInfo } from '../../shared/protocol.ts';
import { t } from '../i18n/index.ts';
import { formatDollars } from '../lib/format.ts';

/** The amount alone, for a row with no room for more: show `uncountedMark` beside it. */
export function amountText(account: AccountInfo) {
  const budget = account.api?.budget;
  return t.common.accounts.spent(formatDollars(account.spent ?? 0), budget ? formatDollars(budget) : null);
}

/** A few words when the amount misses some costs. */
export function uncountedMark(account: AccountInfo): string | undefined {
  return account.uncounted?.length ? t.common.accounts.someUncounted : undefined;
}

export function spentText(account: AccountInfo) {
  return [amountText(account), uncountedMark(account)].filter(Boolean).join(' · ');
}

/** Which models that amount misses, for want of a price; null when it has them all. */
export function uncountedText(account: AccountInfo): string | null {
  return account.uncounted?.length ? t.common.accounts.uncounted(account.uncounted.join(', ')) : null;
}
