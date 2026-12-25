// The "your turn" queue: which sessions wait for the user, in which order, and why. Pure functions.
// A finished turn (or an error) only waits for the user until they have seen it: `seen` holds, per session,
// the last event sequence number shown to the user.
import { providerOrder, relayOrder, type Provider } from '../../shared/providers.ts';
import { agentOn, type AttentionKind, type LimitQuestion, type Preferences, type Quota, type SessionInfo, type WorkerCli, type WorkerSignIn } from '../../shared/protocol.ts';

export { displayName } from '../../shared/session-names.ts';

export type { AttentionKind };

export interface LimitQuestionLine { question: LimitQuestion; sessions: SessionInfo[] }

interface Relays { preferences: Pick<Preferences, 'providerFallbackOrder' | 'defaultProvider'> & Partial<Preferences>; status: Partial<Record<WorkerCli, WorkerSignIn>>; limited: readonly WorkerCli[]; claude: boolean; from: Provider }
/** Who can take over from an agent at its limit, first one first: on, signed in, and not at a limit of its own. */
export function relaysAtLimit({ preferences, status, limited, claude, from }: Relays): Provider[] {
  return relayOrder(providerOrder(preferences), preferences.defaultProvider)
    .filter((each) => each !== from && (each === 'claude' ? claude : status[each] === 'ready' && agentOn(each, preferences) && !limited.includes(each) && !preferences.relaysOff?.includes(each)));
}

/** Whether Claude could take a session back now: installed, past the reset the session left it for, and its account not full. */
export function claudeCanResume(found: boolean, quota: Quota | null, backAt: number | undefined, now: number): boolean {
  if (!found || (backAt !== undefined && backAt > now)) return false;
  const passed = (resetsAt: number | null) => resetsAt !== null && (resetsAt < 1e12 ? resetsAt * 1000 : resetsAt) <= now;
  if (!quota) return true;
  const full = (utilization: number | null, resetsAt: number | null) => utilization !== null && utilization >= 1 && !passed(resetsAt);
  return !full(quota.fiveHour, quota.resetsAt) && !quota.windows.some((window) => full(window.utilization, window.resetsAt));
}

/** The open questions of the usage limits, each one line of "your turn" with the sessions it still holds. */
export function limitQuestionLines(questions: readonly LimitQuestion[], sessions: readonly SessionInfo[]): LimitQuestionLine[] {
  return questions.filter((question) => !question.answer).flatMap((question) => {
    const held = sessions.filter((session) => question.sessions.includes(session.id));
    return held.length ? [{ question, sessions: held }] : [];
  });
}

export interface AttentionItem { session: SessionInfo; kind: AttentionKind }

/** Last event sequence number the user has seen, by session id. */
export type SeenSequences = Readonly<Record<string, number>>;

/** What this page saw, raised to what the user saw on another screen (SessionInfo.seenSeq); the same object when nothing moves. */
export function adoptSeen(seen: SeenSequences, sessions: readonly Pick<SessionInfo, 'id' | 'seenSeq'>[]): SeenSequences {
  const raised = sessions.filter((session) => (session.seenSeq ?? 0) > (seen[session.id] ?? 0));
  return raised.length ? { ...seen, ...Object.fromEntries(raised.map((session) => [session.id, session.seenSeq as number])) } : seen;
}

/** What came after `quietFrom` was Open Space compacting the conversation on its own: nothing new to read. */
const unseen = (session: SessionInfo, seen: SeenSequences) => session.unread === true || (session.quietFrom ?? session.lastSeq) > (seen[session.id] ?? 0);

/** The reason a session needs the user, or null. A question is an AskUserQuestion call waiting for its answers, or keys asked by os-secret. */
export function attentionKind(session: SessionInfo, seen: SeenSequences = {}): AttentionKind | null {
  if (session.state === 'perm' || session.permissions.length) return session.permissions[0]?.questions || session.permissions[0]?.secrets ? 'question' : 'permission';
  if (session.state === 'error') return unseen(session, seen) ? 'error' : null;
  if (session.state === 'wait' && session.turns > 0 && !isPaused(session) && unseen(session, seen)) return session.turnFailed ? 'error' : 'finished';
  return null;
}

export function canMarkUnread(session: SessionInfo, seen: SeenSequences): boolean {
  if (isWorking(session) || attentionKind(session, seen)) return false;
  const kind = attentionKind({ ...session, unread: true }, seen);
  return kind !== null && concernsUser({ session, kind });
}

export const ATTENTION_RANK: Record<AttentionKind, number> = { permission: 0, question: 0, finished: 1, error: 2 };

/** Permissions and questions first (the session is blocked), then finished turns, then errors; the one waiting the longest comes first in each group. */
export function attentionQueue(sessions: readonly SessionInfo[], seen: SeenSequences = {}): AttentionItem[] {
  return sessions
    .flatMap((session) => { const kind = attentionKind(session, seen); return kind ? [{ session, kind }] : []; })
    .sort((a, b) => ATTENTION_RANK[a.kind] - ATTENTION_RANK[b.kind] || a.session.stateSince - b.session.stateSince);
}

/** The latest first: by when its turn started while it works, by when its state last changed otherwise. */
export const byLatest = (a: SessionInfo, b: SessionInfo) => sinceOf(b) - sinceOf(a);
const sinceOf = (session: SessionInfo) => (isWorking(session) ? session.busySince ?? session.stateSince : session.stateSince);

/** The usage limit stopped it: it resumes on its own at `pausedUntil`, nothing for the user to read meanwhile. */
export const isPaused = (session: SessionInfo) => session.state === 'wait' && session.pausedUntil !== undefined;

/** At work: its turn running, or between turns while sub-agents or commands it sent off in the background still work, or the limit pauses it. */
export const isWorking = (session: SessionInfo) => session.state === 'work' || session.state === 'starting'
  || (session.state === 'wait' && (session.subagents.length > 0 || !!session.background || isPaused(session)));

export interface SessionGroups { working: SessionInfo[]; idle: SessionInfo[]; stopped: SessionInfo[] }

/** Sessions that are not in the queue: running, ready (new, or finished and seen), or stopped (seen errors included). */
export function otherSessions(sessions: readonly SessionInfo[], seen: SeenSequences = {}): SessionGroups {
  const byRecent = (a: SessionInfo, b: SessionInfo) => b.stateSince - a.stateSince;
  const rest = sessions.filter((session) => attentionKind(session, seen) === null);
  return {
    working: rest.filter(isWorking).sort(byRecent),
    idle: rest.filter((s) => s.state === 'wait' && !isWorking(s)).sort(byRecent),
    stopped: rest.filter((s) => s.state === 'closed' || s.state === 'done' || s.state === 'error').sort(byRecent),
  };
}

export const concernsUser = ({ session, kind }: AttentionItem) => !(kind === 'finished' && session.team && session.team.member !== 'lead');

/** Sessions that just started needing the user (for browser notifications). */

export function newlyWaiting(before: Readonly<Record<string, SessionInfo>>, after: readonly SessionInfo[], seen: SeenSequences = {}): AttentionItem[] {
  return attentionQueue(after, seen).filter(({ session, kind }) => {
    const previous = before[session.id];
    if (kind === 'finished' && session.unread) return false;
    return kind !== 'error' && (!previous || attentionKind(previous, seen) !== kind);
  });
}

export function tabTitle(count: number, base = 'Atrium'): string {
  return count > 0 ? `(${count}) ${base}` : base;
}

export type SessionsSignal = 'ask' | 'error' | 'finished' | 'working';

export function sessionsSignal(queue: readonly AttentionItem[], working: boolean): SessionsSignal | null {
  const kinds = new Set(queue.map((item) => item.kind));
  if (kinds.has('question') || kinds.has('permission')) return 'ask';
  if (kinds.has('error')) return 'error';
  if (kinds.has('finished')) return 'finished';
  return working ? 'working' : null;
}
