export const FRAME_MS = 1000 / 15;
const UNFOCUSED_EVERY = 3;

interface Listener { every: number; run: () => void }

const listeners = new Set<Listener>();
let timer: number | undefined;
let count = 0;
let beats = 0;

export const ticksIn = (ms: number) => Math.max(1, Math.round(ms / FRAME_MS));

export function onTick(run: () => void, every = 1): () => void {
  const listener = { every: Math.max(1, Math.round(every)), run };
  listeners.add(listener);
  timer ??= window.setInterval(() => {
    beats++;
    if (!document.hasFocus() && beats % UNFOCUSED_EVERY !== 0) return;
    count++;
    for (const each of listeners) if (count % each.every === 0) each.run();
  }, FRAME_MS);
  return () => {
    listeners.delete(listener);
    if (listeners.size || timer === undefined) return;
    window.clearInterval(timer);
    timer = undefined;
  };
}
