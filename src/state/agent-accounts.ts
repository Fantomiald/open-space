// The agents as accounts of Settings > Accounts: the order they take over in at a usage limit, the default one, their fullest usage window.
import { type Provider, providerOrder } from '../../shared/providers.ts';
import type { Preferences, WorkerCli, WorkerDetails, WorkerLimit, WorkerSignIn } from '../../shared/protocol.ts';

/** The fullest of an agent's usage windows, a window past its reset counting as empty. */
export function workerLimit(details: WorkerDetails | undefined, now = Date.now()): WorkerLimit | null {
  const live = (details?.limits ?? []).map((limit) => (limit.resetsAt <= now ? { ...limit, percent: 0 } : limit));
  return live.reduce<WorkerLimit | null>((most, limit) => (!most || limit.percent > most.percent ? limit : most), null);
}

/** The order with `agent` swapped with the one `shown` just before (-1) or after (+1) it; unchanged at either end. */
export function movedAgent(preferences: Pick<Preferences, 'agents' | 'providerFallbackOrder'>, shown: readonly Provider[], agent: Provider, by: -1 | 1): Provider[] {
  const list = providerOrder(preferences);
  const other = shown[shown.indexOf(agent) + by];
  if (!shown.includes(agent) || !other) return list;
  return list.map((each) => (each === agent ? other : each === other ? agent : each));
}

/** The agent new sessions start on when it is the default and signed in, else null (they start on a Claude account). */
export function agentDefault(preferences: Pick<Preferences, 'defaultProvider'>, status: Partial<Record<WorkerCli, WorkerSignIn>>): WorkerCli | null {
  const chosen = preferences.defaultProvider;
  return chosen && chosen !== 'claude' && status[chosen] === 'ready' ? chosen : null;
}
