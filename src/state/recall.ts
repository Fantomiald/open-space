import type { FeedItem } from './feed.ts';

const said = (item: FeedItem): string => {
  if (item.kind === 'user') return item.text.trim();
  return item.kind === 'shell' ? `!${item.command}` : '';
};

export function sentMessages(items: readonly FeedItem[]): string[] {
  const sent: string[] = [];
  for (const text of items.toReversed().map(said)) if (text && text !== sent.at(-1)) sent.push(text);
  return sent;
}

export type Recall = { at: number; text: string } | 'empty' | null;

export function recall(sent: readonly string[], at: number | null, { text, caret }: { text: string; caret: number }, back: boolean): Recall {
  const shown = at === null ? null : sent[at];
  const held = shown !== null && shown === text ? at : null;
  if (held === null && (text !== '' || !back)) return null;
  const crosses = back ? text.slice(0, caret).includes('\n') : text.slice(caret).includes('\n');
  if (crosses) return null;
  const next = held === null ? 0 : held + (back ? 1 : -1);
  if (next < 0) return 'empty';
  return next < sent.length ? { at: next, text: sent[next] } : null;
}
