export interface History<T> {
  past: T[];
  future: T[];
  group: string | null;
  at: number;
}

export const HISTORY_LIMIT = 100;
export const MERGE_MS = 1000;

export const emptyHistory = <T>(): History<T> => ({ past: [], future: [], group: null, at: 0 });

export function recorded<T>(history: History<T>, before: T, group: string | null, now: number): History<T> {
  const merges = group !== null && group === history.group && now - history.at < MERGE_MS && history.past.length > 0;
  return {
    past: merges ? history.past : [...history.past, before].slice(-HISTORY_LIMIT),
    future: [],
    group,
    at: now,
  };
}

export function undone<T>(history: History<T>, current: T): { history: History<T>; value: T } | null {
  const value = history.past.at(-1);
  if (value === undefined) return null;
  return { history: { past: history.past.slice(0, -1), future: [current, ...history.future], group: null, at: 0 }, value };
}

export function redone<T>(history: History<T>, current: T): { history: History<T>; value: T } | null {
  const [value, ...rest] = history.future;
  if (value === undefined) return null;
  return { history: { past: [...history.past, current].slice(-HISTORY_LIMIT), future: rest, group: null, at: 0 }, value };
}
