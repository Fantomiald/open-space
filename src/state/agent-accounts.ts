// The agents as accounts of Settings > Accounts: the order they take over in at a usage limit, the default one, their fullest usage window.
import type { Relay } from '../../shared/providers.ts';
import type { Preferences, WorkerCli, WorkerDetails, WorkerLimit, WorkerSignIn } from '../../shared/protocol.ts';

/** The fullest of an agent's usage windows, a window past its reset counting as empty. */
export function workerLimit(details: WorkerDetails | undefined, now = Date.now()): WorkerLimit | null {
  const live = (details?.limits ?? []).map((limit) => (limit.resetsAt <= now ? { ...limit, percent: 0 } : limit));
  return live.reduce<WorkerLimit | null>((most, limit) => (!most || limit.percent > most.percent ? limit : most), null);
}

/** The order with `relay` swapped with the one `shown` just before (-1) or after (+1) it; unchanged at either end. */
export function movedRelay(list: readonly Relay[], shown: readonly Relay[], relay: Relay, by: -1 | 1): Relay[] {
  const other = shown[shown.indexOf(relay) + by];
  if (!shown.includes(relay) || !other) return [...list];
  return list.map((each) => (each === relay ? other : each === other ? relay : each));
}

/** The order with `relay` dropped just before or after `target`. */
export function droppedRelay(list: readonly Relay[], relay: Relay, target: Relay, after: boolean): Relay[] {
  if (relay === target || !list.includes(target)) return [...list];
  const rest = list.filter((each) => each !== relay);
  return rest.toSpliced(rest.indexOf(target) + (after ? 1 : 0), 0, relay);
}

/** The agent new sessions start on when it is the default and signed in, else null (they start on a Claude account). */
export function agentDefault(preferences: Pick<Preferences, 'defaultProvider'>, status: Partial<Record<WorkerCli, WorkerSignIn>>): WorkerCli | null {
  const chosen = preferences.defaultProvider;
  return chosen && chosen !== 'claude' && status[chosen] === 'ready' ? chosen : null;
}
