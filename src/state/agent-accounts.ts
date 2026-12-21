// The agents as accounts of Settings > Accounts: their order at Claude's limit, the default one, their fullest usage window.
import { WORKER_CLIS, type Preferences, type WorkerCli, type WorkerDetails, type WorkerLimit, type WorkerSignIn } from '../../shared/protocol.ts';

/** The fullest of an agent's usage windows, a window past its reset counting as empty. */
export function workerLimit(details: WorkerDetails | undefined, now = Date.now()): WorkerLimit | null {
  const live = (details?.limits ?? []).map((limit) => (limit.resetsAt <= now ? { ...limit, percent: 0 } : limit));
  return live.reduce<WorkerLimit | null>((most, limit) => (!most || limit.percent > most.percent ? limit : most), null);
}

/** Every agent of the registry once, in the order they take over at Claude's limit: the saved order first, the others after it. */
export function agentOrder(saved: readonly WorkerCli[]): WorkerCli[] {
  const known = saved.filter((cli, index) => WORKER_CLIS.includes(cli) && saved.indexOf(cli) === index);
  return [...known, ...WORKER_CLIS.filter((cli) => !known.includes(cli))];
}

/** The order with `cli` moved one place up (-1) or down (+1); unchanged at either end. */
export function movedAgent(order: readonly WorkerCli[], cli: WorkerCli, by: -1 | 1): WorkerCli[] {
  const list = agentOrder(order);
  const from = list.indexOf(cli);
  const to = from + by;
  if (from < 0 || to < 0 || to >= list.length) return list;
  [list[from], list[to]] = [list[to], list[from]];
  return list;
}

/** The agent new sessions start on when it is the default and signed in, else null (they start on a Claude account). */
export function agentDefault(preferences: Pick<Preferences, 'defaultProvider'>, status: Partial<Record<WorkerCli, WorkerSignIn>>): WorkerCli | null {
  const chosen = preferences.defaultProvider;
  return chosen && chosen !== 'claude' && status[chosen] === 'ready' ? chosen : null;
}
