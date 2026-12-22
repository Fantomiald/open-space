import type { Provider } from '../shared/providers.ts';
import type { LoggedEvent, OfficeEvent } from '../shared/protocol.ts';
import { st } from './i18n/index.ts';
import { CLI_LABEL } from './workers/registry.ts';

/** The most a handoff message carries, in characters: the oldest exchanges go first. */
export const HANDOFF_MAX = 60_000;
/** One message of the thread is cut here in the handoff, whole characters kept. */
const LINE_MAX = 4000;
const EDITS = new Set(['Edit', 'Write', 'MultiEdit', 'NotebookEdit']);
const READS = new Set(['Read', 'NotebookRead']);
/** Every way a text can start a new line, so that none of its lines passes for another speaker's. */
const LINE_BREAK = /\r\n|[\n\r\v\f\u0085\u2028\u2029]/;
/** What starts each following line of a message: no speaker's line, action or cut starts this way. */
const FOLLOWING = '    | ';

export type { Provider };

export const PROVIDER_LABEL: Record<Provider, string> = CLI_LABEL;

/** `until`: the last event it covers (absent: all of them); `lost`: the last event no longer in memory (SessionLog.droppedUpTo). */
export interface HandoffOptions { since: number | null; from: Provider; to: Provider; max?: number; until?: number; lost?: number }

/** Whether a handoff reads this event: what is kept in memory for it once a session's log is released. */
export function relayed(ev: OfficeEvent): boolean {
  if (ev.k === 'start' || ev.k === 'cleared') return true;
  if (ev.k === 'peer') return !ev.subagent;
  if (ev.k === 'say' || ev.k === 'report') return ev.who === 'chef';
  return ev.k === 'act' && ev.who === 'chef' && (ev.tool === 'Bash' || EDITS.has(ev.tool) || READS.has(ev.tool));
}

/**
 * What a provider taking a session over is told: the thread (or only what happened since it last saw it) as lines of
 * text, its main agent's words and actions but none of its sub-agents', framed so it goes on from there. Each message
 * is signed by the provider that said it; a whole thread names the one it started with. Nothing before the last /clear
 * is told, and a line says when older events it should tell are no longer in memory.
 */
export function handoffText(events: readonly LoggedEvent[], options: HandoffOptions): string {
  const within = events.filter((logged) => options.until === undefined || logged.seq <= options.until);
  const after = Math.max(options.since ?? 0, within.findLast((logged) => logged.ev.k === 'cleared')?.seq ?? 0);
  const shown = within.filter((logged) => logged.seq > after);
  const lastAsk = shown.findLast((logged) => logged.ev.k === 'start' && !logged.ev.handoff && !logged.ev.quiet);
  const lines = shown.flatMap((logged) => lineOf(logged, logged === lastAsk));
  if (!lines.length) return '';
  const head = options.since === null ? st.handoff.fresh(PROVIDER_LABEL[firstProvider(shown) ?? options.from]) : st.handoff.since(PROVIDER_LABEL[options.from]);
  const foot = options.since === null ? st.handoff.goOn : st.handoff.goOnSince;
  const room = (options.max ?? HANDOFF_MAX) - head.length - foot.length - Math.max(st.handoff.cut(lines.length).length, st.handoff.lost.length) - 6;
  let first = lines.length;
  let used = 0;
  while (first > 0 && used + lines[first - 1].length + 1 <= room) used += lines[--first].length + 1;
  const lost = (options.lost ?? 0) > after;
  const kept = first > 0 ? [st.handoff.cut(first), ...lines.slice(first)] : lost ? [st.handoff.lost, ...lines] : lines;
  return `${head}\n\n${kept.join('\n')}\n\n${foot}`;
}

function firstProvider(events: readonly LoggedEvent[]): Provider | undefined {
  for (const { ev } of events) if ((ev.k === 'say' || ev.k === 'report') && ev.who === 'chef') return ev.provider ?? 'claude';
  return undefined;
}

function lineOf({ ev }: LoggedEvent, whole: boolean): string[] {
  if (!relayed(ev)) return [];
  if (ev.k === 'start') return ev.handoff ? [] : [`${ev.quiet ? st.handoff.external : st.handoff.user} : ${quoted(whole ? ev.text.trim() : clip(ev.text))}`];
  if (ev.k === 'say' || ev.k === 'report') return [`${PROVIDER_LABEL[ev.provider ?? 'claude']} : ${quoted(clip(ev.text))}`];
  if (ev.k === 'peer') return [`${oneLine(ev.from)} : ${quoted(clip(ev.text))}`];
  if (ev.k !== 'act') return [];
  if (ev.tool === 'Bash') return [`  (${st.handoff.ran(quoted(clip(ev.detail)))})`];
  if (READS.has(ev.tool)) return [`  (${st.handoff.read(quoted(clip(ev.detail)))})`];
  return [`  (${st.handoff.changed(quoted(clip(ev.detail)))})`];
}

/** A text over several lines, each after the first set apart, so that no line of it reads as a new speaker. */
function quoted(text: string): string {
  return text.split(LINE_BREAK).join(`\n${FOLLOWING}`);
}

function oneLine(text: string): string {
  return text.split(LINE_BREAK).join(' ');
}

function clip(text: string): string {
  const characters = Array.from(text.trim());
  return characters.length > LINE_MAX ? `${characters.slice(0, LINE_MAX).join('')}…` : characters.join('');
}
