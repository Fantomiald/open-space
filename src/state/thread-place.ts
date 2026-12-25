// Where a conversation was left, for when its session shows again (another tab, another window). Kept by its top message
// and not in pixels: what came meanwhile, or left the top of a long thread, does not move what the user was reading.

/** `entry`: the message at the top, `offset` its distance to the top of the thread; `top`, the pixels, without any message. */
export interface Place { entry: string | null; offset: number; top: number; stuck: boolean; sentSeen: number | null; awayFrom: number | null }

export const places = new Map<string, Place>();

/** Among `count` entries from top to bottom, the last one that starts at `edge` or above it, else the first; -1 without any. */
export function entryAt(count: number, topOf: (index: number) => number, edge: number): number {
  let low = 0, high = count - 1;
  while (low < high) {
    const middle = Math.ceil((low + high) / 2);
    if (topOf(middle) <= edge) low = middle;
    else high = middle - 1;
  }
  return high < 0 ? -1 : low;
}
