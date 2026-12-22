import type { WorkerCli } from '../../shared/protocol.ts';

/**
 * Runs `read` now, or once more right after the one under way when asked meanwhile: a burst of turns ending together costs
 * two reads at most, and the last one always starts after the last ask.
 */
export function createRereader(read: () => Promise<void>): () => void {
  let running = false;
  let again = false;
  const run = async () => {
    running = true;
    try {
      await read();
    } catch {}
    running = false;
    if (!again) return;
    again = false;
    void run();
  };
  return () => {
    if (running) again = true;
    else void run();
  };
}

/** What to call when a turn on an agent (or a worker run of it) ends: the agents that have a way to read their usage are read again, the others ignored. */
export function createUsageRefresher(readers: Partial<Record<WorkerCli, () => Promise<void>>>): (provider: WorkerCli | undefined) => void {
  const rereaders = new Map(Object.entries(readers).flatMap(([cli, read]) => (read ? [[cli, createRereader(read)] as const] : [])));
  return (provider) => { if (provider) rereaders.get(provider)?.(); };
}
