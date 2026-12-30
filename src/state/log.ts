// The client copy of a session's event log, kept consistent with the server's sequence numbers.
import type { LoggedEvent } from '../../shared/protocol.ts';

/** Events kept per followed session (older ones stay on the server). */
export const CLIENT_LOG_LIMIT = 3000;
export const KEPT_CLOSED_LOGS = 3;

export interface Earlier { from: number; count: number; loading: boolean; none: boolean }

/** Adds events the log does not have yet (those after its last sequence number), in order. */
export function mergeLog(current: readonly LoggedEvent[], incoming: readonly LoggedEvent[], earlier = 0): LoggedEvent[] {
  const lastSeq = current.at(-1)?.seq ?? 0;
  const fresh = incoming.filter((event) => event.seq > lastSeq).sort((a, b) => a.seq - b.seq);
  const merged = fresh.length ? [...current, ...fresh] : [...current];
  const limit = CLIENT_LOG_LIMIT + earlier;
  return merged.length > limit ? merged.slice(merged.length - limit) : merged;
}

export type LiveResult = { kind: 'appended'; log: LoggedEvent[] } | { kind: 'duplicate' } | { kind: 'gap'; after: number };

/** A live event: appended if it is the next one, ignored if already seen, reported as a gap if some were missed. */
export function appendLive(current: readonly LoggedEvent[], event: LoggedEvent, earlier = 0): LiveResult {
  const lastSeq = current.at(-1)?.seq ?? 0;
  if (event.seq <= lastSeq) return { kind: 'duplicate' };
  if (event.seq !== lastSeq + 1) return { kind: 'gap', after: lastSeq };
  const limit = CLIENT_LOG_LIMIT + earlier;
  const kept = current.length >= limit ? current.slice(current.length - limit + 1) : current.slice();
  kept.push(event);
  return { kind: 'appended', log: kept };
}

export interface FollowedLogs {
  logs: Record<string, LoggedEvent[]>;
  logLoaded: Record<string, boolean>;
  closedLogIds: string[];
}

export function releaseLogs(followed: FollowedLogs, openIds: readonly string[]): FollowedLogs {
  const open = new Set(openIds);
  const closedNow = Object.keys(followed.logs).filter((id) => !open.has(id) && !followed.closedLogIds.includes(id));
  const closedLogIds = [...followed.closedLogIds, ...closedNow].filter((id) => !open.has(id) && id in followed.logs).slice(-KEPT_CLOSED_LOGS);
  const kept = (id: string) => open.has(id) || closedLogIds.includes(id);
  const released = Object.keys(followed.logs).some((id) => !kept(id)) || Object.keys(followed.logLoaded).some((id) => !kept(id));
  const sameClosed = closedLogIds.length === followed.closedLogIds.length && closedLogIds.every((id, index) => id === followed.closedLogIds[index]);
  if (!released && sameClosed) return followed;
  return {
    logs: Object.fromEntries(Object.entries(followed.logs).filter(([id]) => kept(id))),
    logLoaded: Object.fromEntries(Object.entries(followed.logLoaded).filter(([id]) => kept(id))),
    closedLogIds,
  };
}
