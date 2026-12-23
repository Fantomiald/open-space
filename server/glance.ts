// The sessions at a glance, for the native app's Live Activity and widget once it is closed (server/glance-sender.ts).
// Pure functions. It goes through Apple in clear, like the app's notifications: it says no more than they do, at the
// detail level of the settings (Preferences.pushDetail).
import { cut } from '../shared/activity.ts';
import type { Glance, GlanceFocus, GlanceLine } from '../shared/glance.ts';
import { withoutFormats } from '../shared/plain-formats.ts';
import type { SessionInfo } from '../shared/protocol.ts';
import type { PushDetail } from '../shared/push.ts';
import { displayName } from '../shared/session-names.ts';
import { st } from './i18n/index.ts';
import { shownDetail } from './push.ts';

const MAX_LINES = 4;
const NAME = 60;
const LINE = 80;

const oneLine = (text: string) => cut(text.trim().split('\n')[0] ?? '', LINE);
/** The first line of an agent's message, without its Markdown marks. */
const firstWords = (text: string) => oneLine(withoutFormats(text).replace(/\*\*|`+|^\s*(?:#{1,6}|[-*])\s+/gm, ''));
const isPaused = (session: SessionInfo) => session.state === 'wait' && session.pausedUntil !== undefined;
const unread = (session: SessionInfo) => session.unread === true || (session.quietFrom ?? session.lastSeq) > (session.seenSeq ?? 0);
const broke = (session: SessionInfo) => (session.state === 'error' || (session.state === 'wait' && session.turnFailed === true)) && unread(session);
const asks = (session: SessionInfo) => session.permissions.length > 0;
const works = (session: SessionInfo) => session.state === 'work' || session.state === 'starting'
  || (session.state === 'wait' && !isPaused(session) && (session.subagents.length > 0 || !!session.background?.length));
const workingSince = (session: SessionInfo) => session.busySince ?? session.stateSince;

function duration(ms: number): string {
  const minutes = Math.max(0, Math.floor(ms / 60_000));
  return minutes < 60 ? `${minutes} min` : `${Math.floor(minutes / 60)} h ${String(minutes % 60).padStart(2, '0')}`;
}

const clock = (at: number) => { const date = new Date(at); return `${String(date.getHours()).padStart(2, '0')}:${String(date.getMinutes()).padStart(2, '0')}`; };

/** What a session asks, in two parts: the kind or the tool, and at full detail the question or the command. */
function asked(session: SessionInfo, detail: PushDetail): Pick<GlanceFocus, 'what' | 'detail'> {
  const prompt = session.permissions[0]!;
  const question = prompt.questions?.[0]?.question;
  if (question) return { what: 'Question', detail: detail === 'full' ? oneLine(question) : '' };
  if (detail !== 'full') return { what: st.push.permission, detail: '' };
  return { what: prompt.tool, detail: oneLine(shownDetail(prompt)) };
}

function lineOf(session: SessionInfo, detail: PushDetail, now: number): GlanceLine {
  const base = { id: session.id, name: cut(displayName(session), NAME) };
  if (asks(session)) {
    const { what, detail: text } = asked(session, detail);
    return { ...base, line: text || what, tone: 'permission', time: clock(session.stateSince) };
  }
  if (broke(session)) return { ...base, line: detail === 'full' ? oneLine(session.error ?? '') : '', tone: 'error', time: clock(session.stateSince) };
  return { ...base, line: detail === 'full' ? firstWords(session.lastMessage) : '', tone: 'work', time: duration(now - workingSince(session)) };
}

/** The sessions at a glance: those that need the user first, the oldest request first, then those at work, the longest first. */
export function glanceOf(all: readonly SessionInfo[], detail: PushDetail, now: number): Glance {
  const open = all.filter((session) => session.state !== 'closed' && !session.hidden);
  const asking = open.filter(asks).sort((a, b) => a.stateSince - b.stateSince);
  const broken = open.filter((session) => !asks(session) && broke(session)).sort((a, b) => b.stateSince - a.stateSince);
  const working = open.filter((session) => !asks(session) && !broke(session) && works(session)).sort((a, b) => workingSince(a) - workingSince(b));
  const counts = { waiting: asking.length + broken.length, asking: asking.length, working: working.length, at: now };
  if (detail === 'discreet') return { ...counts, lines: [], ...discreetFocus(asking.length, working.length) };
  const lines = [...asking, ...broken, ...working].slice(0, MAX_LINES).map((session) => lineOf(session, detail, now));
  const first = asking[0];
  if (first) return { ...counts, lines, focus: { name: cut(displayName(first), NAME), ...asked(first, detail), tone: 'permission' } };
  const busiest = working[0];
  if (!busiest) return { ...counts, lines };
  return { ...counts, lines, focus: { name: cut(displayName(busiest), NAME), what: '', detail: lineOf(busiest, detail, now).line, tone: 'work' } };
}

/** Nothing of the sessions: only that one waits, or that some work. */
function discreetFocus(asking: number, working: number): { focus?: GlanceFocus } {
  if (asking) return { focus: { name: 'Atrium', what: st.push.discreet, detail: '', tone: 'permission' } };
  return working ? { focus: { name: 'Atrium', what: '', detail: '', tone: 'work' } } : {};
}

/** What the Live Activity shows of it, without the time: the same text means nothing to send. */
export const activityKey = ({ waiting, working, focus }: Glance) => JSON.stringify([waiting, working, focus ?? null]);

/** What the widget is worth waking the phone for: who waits and who works, not what they say nor for how long. */
export const widgetKey = ({ waiting, working, lines }: Glance) => JSON.stringify([waiting, working, lines.map((line) => [line.id, line.name, line.tone])]);
