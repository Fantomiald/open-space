import { type LoggedEvent, type WorkerCli } from '../shared/protocol.ts';
import { st } from './i18n/index.ts';
import { CLI_LABEL } from './workers/registry.ts';

/** The most a handoff message carries, in characters: the oldest exchanges go first. */
export const HANDOFF_MAX = 60_000;
/** One message of the thread is cut here in the handoff, whole characters kept. */
const LINE_MAX = 4000;
const EDITS = new Set(['Edit', 'Write', 'MultiEdit', 'NotebookEdit']);

export type Provider = 'claude' | WorkerCli;

export const PROVIDER_LABEL: Record<Provider, string> = CLI_LABEL;

export interface HandoffOptions { since: number | null; from: Provider; to: Provider; max?: number }

/**
 * What a provider taking a session over is told: the thread (or only what happened since it last saw it) as lines of
 * text, its main agent's words and actions but none of its sub-agents', framed so it goes on from there.
 */
export function handoffText(events: readonly LoggedEvent[], options: HandoffOptions): string {
  const shown = events.filter((logged) => options.since === null || logged.seq > options.since);
  const lastAsk = shown.findLast((logged) => logged.ev.k === 'start' && !logged.ev.handoff);
  const lines = shown.flatMap((logged) => lineOf(logged, options.from, logged === lastAsk));
  if (!lines.length) return '';
  const head = options.since === null ? st.handoff.fresh(PROVIDER_LABEL[options.from]) : st.handoff.since(PROVIDER_LABEL[options.from]);
  const foot = options.since === null ? st.handoff.goOn : st.handoff.goOnSince;
  const room = (options.max ?? HANDOFF_MAX) - head.length - foot.length - st.handoff.cut(lines.length).length - 6;
  let first = lines.length;
  let used = 0;
  while (first > 0 && used + lines[first - 1].length + 1 <= room) used += lines[--first].length + 1;
  const kept = first > 0 ? [st.handoff.cut(first), ...lines.slice(first)] : lines;
  return `${head}\n\n${kept.join('\n')}\n\n${foot}`;
}

function lineOf({ ev }: LoggedEvent, from: Provider, whole: boolean): string[] {
  if (ev.k === 'start') return ev.handoff ? [] : [`${st.handoff.user} : ${whole ? ev.text.trim() : clip(ev.text)}`];
  if ((ev.k === 'say' || ev.k === 'report') && ev.who === 'chef') return [`${PROVIDER_LABEL[ev.provider ?? from]} : ${clip(ev.text)}`];
  if (ev.k === 'peer' && !ev.subagent) return [`${ev.from} : ${clip(ev.text)}`];
  if (ev.k === 'act' && ev.who === 'chef' && ev.tool === 'Bash') return [`  (${st.handoff.ran(clip(ev.detail))})`];
  if (ev.k === 'act' && ev.who === 'chef' && EDITS.has(ev.tool)) return [`  (${st.handoff.changed(clip(ev.detail))})`];
  return [];
}

function clip(text: string): string {
  const characters = Array.from(text.trim());
  return characters.length > LINE_MAX ? `${characters.slice(0, LINE_MAX).join('')}…` : characters.join('');
}
