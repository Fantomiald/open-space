import type { Absence } from '../../shared/absence.ts';
import type { PermissionPrompt, Question, SessionInfo } from '../../shared/protocol.ts';
import type { TeamRun } from '../../shared/teams.ts';
import type { Trigger, TriggerRun } from '../../shared/triggers.ts';
import { displayName, isWorking, type SeenSequences } from './queue.ts';
import { userQueue } from './status.ts';
import { notHidden, runSessions } from './teams.ts';
import { needsCheck, toneOf } from './trigger-board.ts';
import { runStatus, type RunStatus } from './triggers.ts';

const DAY = 86_400_000;
const MAX_OPTIONS = 4;
const MAX_DETAIL = 220;
const FINISHED_TO_OPEN = 3;

export type RecapAsk = { session: SessionInfo; name: string; at: number } & (
  | { kind: 'question'; prompt: PermissionPrompt; question: Question }
  | { kind: 'permission'; prompt: PermissionPrompt }
  | { kind: 'elsewhere'; reason: 'question' | 'permission'; text: string }
  | { kind: 'pending'; items: string[] }
);
export type RecapFailure = { name: string; at: number } & (
  | { kind: 'session'; session: SessionInfo }
  | { kind: 'run'; trigger: Trigger; run: TriggerRun; status: RunStatus; sessionId?: string }
);
export interface RecapFinished { session: SessionInfo; name: string; at: number; result?: string }
/** At work now, a pipeline's run once, under its own name. */
export interface RecapWorking { session: SessionInfo; name: string; at: number }
export interface Recap { working: RecapWorking[]; asks: RecapAsk[]; failures: RecapFailure[]; finished: RecapFinished[]; quietTriggers: number }

export interface RecapInput {
  sessions: Readonly<Record<string, SessionInfo>>;
  teamRuns: readonly TeamRun[];
  seen: SeenSequences;
  triggers: readonly Trigger[];
  runs: readonly TriggerRun[];
  dismissed: readonly string[];
  absence: Absence;
}

export const lastDay = (now: number): Absence => ({ from: now - DAY, to: now });
export const runKey = (run: Pick<TriggerRun, 'triggerId' | 'at'>) => `${run.triggerId}:${run.at}`;

export const allowedHere = ({ questions, secrets, keys, diff, detail }: PermissionPrompt) =>
  !questions && !secrets && !keys && !diff && detail.trim() !== '' && detail.length <= MAX_DETAIL && !detail.endsWith('…') && !/[\r\n\t]|\s{2,}/.test(detail);

export function answeredHere({ questions }: PermissionPrompt): Question | null {
  const only = questions?.length === 1 ? questions[0]! : null;
  return only && !only.multiSelect && only.options.length > 0 && only.options.length <= MAX_OPTIONS ? only : null;
}

function askOf(session: SessionInfo, name: string, reason: 'question' | 'permission'): RecapAsk {
  const prompt = session.permissions[0];
  const at = session.stateSince;
  const question = prompt && answeredHere(prompt);
  if (prompt && question) return { kind: 'question', session, name, at, prompt, question };
  if (prompt && allowedHere(prompt)) return { kind: 'permission', session, name, at, prompt };
  return { kind: 'elsewhere', reason, session, name, at, text: prompt?.questions?.[0]?.question ?? prompt?.reason ?? '' };
}

export function recapOf({ sessions, teamRuns, seen, triggers, runs, dismissed, absence }: RecapInput): Recap {
  const during = (at: number) => at >= absence.from && at <= absence.to;
  const shown = Object.values(sessions).filter(notHidden);
  const queue = userQueue(shown, teamRuns, seen).map((item) => {
    const team = item.session.team && teamRuns.find((run) => run.id === item.session.team!.runId);
    const asking = team ? runSessions(team, sessions).find((each) => each.permissions.length) : undefined;
    return { kind: item.kind, session: asking ?? item.session, name: team ? team.teamName : displayName(item.session) };
  });

  const blocked = queue.flatMap(({ kind, session, name }) => (kind === 'question' || kind === 'permission' ? [askOf(session, name, kind)] : [])).sort((a, b) => a.at - b.at);
  const asked = new Set(blocked.map((ask) => ask.session.id));
  const pending = shown.flatMap((session): RecapAsk[] => {
    const items = (session.pending ?? []).filter((item) => during(item.since));
    if (!items.length || asked.has(session.id) || isWorking(session)) return [];
    return [{ kind: 'pending', session, name: displayName(session), at: Math.min(...items.map((item) => item.since)), items: items.map((item) => item.text) }];
  }).sort((a, b) => a.at - b.at);
  const asks = [...blocked, ...pending];
  for (const ask of pending) asked.add(ask.session.id);

  const runsAtWork = new Set<string>();
  const working = shown.flatMap((session): RecapWorking[] => {
    if (!isWorking(session) || asked.has(session.id) || (session.team && runsAtWork.has(session.team.runId))) return [];
    if (session.team) runsAtWork.add(session.team.runId);
    const run = session.team && teamRuns.find((each) => each.id === session.team!.runId);
    return [{ session, name: run ? run.teamName : displayName(session), at: session.busySince ?? session.stateSince }];
  }).sort((a, b) => b.at - a.at);

  const failedSessions = queue.flatMap(({ kind, session, name }): RecapFailure[] => (kind === 'error' && during(session.stateSince) && !asked.has(session.id) ? [{ kind: 'session', session, name, at: session.stateSince }] : []));
  const told = new Set(failedSessions.flatMap((failure) => (failure.kind === 'session' ? [failure.session.id] : [])));
  const listed = new Set([...asked, ...told]);
  const finished = queue.flatMap(({ kind, session, name }): RecapFinished[] => {
    if (kind !== 'finished' || !during(session.stateSince) || listed.has(session.id)) return [];
    return [{ session, name, at: session.stateSince, ...(session.result?.turn === session.turns ? { result: session.result.text } : {}) }];
  }).sort((a, b) => b.at - a.at);
  for (const { session } of finished) listed.add(session.id);

  const failedRuns: RecapFailure[] = [];
  let quietTriggers = 0;
  for (const trigger of triggers) {
    const own = runs.filter((run) => run.triggerId === trigger.id && run.source !== 'test').sort((a, b) => b.at - a.at);
    const statusOf = (run: TriggerRun) => runStatus(run, sessions[run.sessionId ?? '']);
    const last = own[0];
    if (!last || !during(last.at) || (last.sessionId && listed.has(last.sessionId))) continue;
    const status = statusOf(last);
    if (needsCheck(toneOf(status))) {
      if (!dismissed.includes(runKey(last))) failedRuns.push({ kind: 'run', name: trigger.name, at: last.at, trigger, run: last, status, ...(last.sessionId && sessions[last.sessionId] ? { sessionId: last.sessionId } : {}) });
    } else if (toneOf(status) === 'ok') quietTriggers++;
  }
  return { working, asks, failures: [...failedSessions, ...failedRuns].sort((a, b) => b.at - a.at), finished, quietTriggers };
}

export const recapEmpty = ({ asks, failures, finished }: Recap) => !asks.length && !failures.length && !finished.length;
export const worthOpening = ({ asks, failures, finished }: Recap) => asks.length > 0 || failures.length > 0 || finished.length >= FINISHED_TO_OPEN;
