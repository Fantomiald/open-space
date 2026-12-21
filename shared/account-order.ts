import { type WorkerCli, WORKER_CLIS } from './providers.ts';

/**
 * The order of Settings > Accounts, one list for the Claude accounts and the other agents (Preferences.accountOrder):
 * each row by a key, `account:<id>` (the main account's id is '') or `agent:<cli>`.
 */
export type RowKey = `account:${string}` | `agent:${WorkerCli}`;

export const accountKey = (id: string): RowKey => `account:${id}`;
export const agentKey = (cli: WorkerCli): RowKey => `agent:${cli}`;

/** The agent a key names, or null for an account's key. */
export function agentOfKey(key: string): WorkerCli | null {
  const cli = key.startsWith('agent:') ? key.slice('agent:'.length) : '';
  return WORKER_CLIS.find((each) => each === cli) ?? null;
}

/** The account a key names, or null for an agent's key. */
export const accountOfKey = (key: string): string | null => (key.startsWith('account:') ? key.slice('account:'.length) : null);

/**
 * The rows in the order they show: the saved order of those still there, a Claude account not in it after the other
 * Claude accounts (before the agents), an agent not in it at the end. With nothing saved: the main account, the
 * other Claude accounts as given, then the agents in the order they take over at Claude's limit.
 */
export function rowOrder(saved: readonly string[], accounts: readonly string[], agents: readonly WorkerCli[]): RowKey[] {
  const present = new Set<string>([...accounts.map(accountKey), ...agents.map(agentKey)]);
  const kept = saved.filter((key, index): key is RowKey => present.has(key) && saved.indexOf(key) === index);
  const newAccounts = accounts.map(accountKey).filter((key) => !kept.includes(key));
  const newAgents = agents.map(agentKey).filter((key) => !kept.includes(key));
  const lastAccount = kept.findLastIndex((key) => accountOfKey(key) !== null);
  const firstAgent = kept.findIndex((key) => agentOfKey(key) !== null);
  const at = lastAccount >= 0 ? lastAccount + 1 : firstAgent >= 0 ? firstAgent : kept.length;
  return [...kept.slice(0, at), ...newAccounts, ...kept.slice(at), ...newAgents];
}

/** `key` moved to `to` (an index of `order`, clamped). */
export function movedRow(order: readonly RowKey[], key: RowKey, to: number): RowKey[] {
  const from = order.indexOf(key);
  if (from < 0) return [...order];
  const rest = order.filter((each) => each !== key);
  const at = Math.max(0, Math.min(rest.length, to));
  return [...rest.slice(0, at), key, ...rest.slice(at)];
}

/** The agents in the order of the rows, then those the rows do not name: the order they take over in (Preferences.providerFallbackOrder). */
export function agentsInOrder(order: readonly string[]): WorkerCli[] {
  const named = order.map(agentOfKey).filter((cli): cli is WorkerCli => cli !== null);
  return [...new Set([...named, ...WORKER_CLIS])];
}

/** The Claude accounts in the order of the rows; an id the rows do not name keeps its place after them. */
export function accountsInOrder(order: readonly string[], ids: readonly string[]): string[] {
  const named = order.map(accountOfKey).filter((id): id is string => id !== null && ids.includes(id));
  return [...new Set([...named, ...ids])];
}
