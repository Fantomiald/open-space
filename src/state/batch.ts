// Zustand tells every subscriber at each change: with several sessions at work, dozens of messages a second from the
// server, each one ran every selector on screen (a long thread has hundreds). Inside `batched`, a store set up with
// `deferring` changes as usual but keeps the news: each subscriber is told once, at the end.
import type { StateCreator, StoreApi } from 'zustand';

type Listener<T> = (state: T, previous: T) => void;

let depth = 0;
/** the subscribers to tell at the end of the batch, each with the state it knew before it */
const pending = new Map<Listener<never>, () => void>();

/** Wraps a store's creator: its subscribers are told at the end of a batch. */
export function deferring<T>(creator: StateCreator<T>): StateCreator<T> {
  return (set, get, api) => {
    deferNotifications(api);
    return creator(set, get, api);
  };
}

function deferNotifications<T>(api: StoreApi<T>) {
  const subscribe = api.subscribe;
  api.subscribe = (listener) => {
    const unsubscribe = subscribe((state, previous) => {
      if (!depth) { listener(state, previous); return; }
      if (!pending.has(listener)) pending.set(listener, () => listener(api.getState(), previous));
    });
    return () => { pending.delete(listener); unsubscribe(); };
  };
}

/** Runs `change`, then tells each subscriber of a deferring store once, if anything changed for it. */
export function batched(change: () => void) {
  depth++;
  try {
    change();
  } finally {
    depth--;
    if (!depth) {
      const calls = [...pending.values()];
      pending.clear();
      for (const call of calls) call();
    }
  }
}
