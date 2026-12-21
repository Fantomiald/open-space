import type { WorkerLimit } from '../../shared/protocol.ts';

const record = (value: unknown): Record<string, unknown> => (value && typeof value === 'object' && !Array.isArray(value) ? (value as Record<string, unknown>) : {});

/** "PT5H" -> 300, "P7D" -> 10080, "PT90M" -> 90; null for anything else (a month has no fixed length). */
export function isoMinutes(duration: unknown): number | null {
  const match = typeof duration === 'string' ? /^P(?:(\d+)D)?(?:T(?:(\d+)H)?(?:(\d+)M)?)?$/.exec(duration) : null;
  if (!match) return null;
  const minutes = Number(match[1] ?? 0) * 1440 + Number(match[2] ?? 0) * 60 + Number(match[3] ?? 0);
  return minutes > 0 ? minutes : null;
}

/**
 * The usage windows of ACP's quota notification (`quota/status_update`, answer of `quota/status`): the meters of the
 * agent's plan pool (the first pool that has windows) that say a percentage, a window length and a reset.
 */
export function limitsOfQuota(params: unknown): WorkerLimit[] {
  const pools = record(params).pools;
  if (!Array.isArray(pools)) return [];
  for (const pool of pools) {
    const meters = record(pool).meters;
    const found = (Array.isArray(meters) ? meters : []).flatMap((meter): WorkerLimit[] => {
      const { usedPercent, window, resetsAt } = record(meter);
      const minutes = isoMinutes(window);
      const reset = typeof resetsAt === 'string' ? Date.parse(resetsAt) : NaN;
      if (typeof usedPercent !== 'number' || !Number.isFinite(usedPercent) || minutes === null || !Number.isFinite(reset)) return [];
      return [{ percent: Math.min(100, Math.max(0, usedPercent)), windowMinutes: minutes, resetsAt: reset }];
    });
    if (found.length) return found;
  }
  return [];
}
