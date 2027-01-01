import type { SessionInfo } from '../../shared/protocol.ts';
import { asksUser, type TeamRun, type TeamRunMember } from '../../shared/teams.ts';
import { dayOf } from '../../shared/usage.ts';
import { t } from '../i18n/index.ts';
import type { SeenSequences } from './queue.ts';
import { lastSentence, runNeedsUser, runProgress } from './teams.ts';

/** Where a run stands, in the order they are shown in: those that wait for the user first. */
export type RunKind = 'ask' | 'work' | 'halted' | 'failed' | 'done';
type Sessions = Readonly<Record<string, SessionInfo>>;

const allDone = (run: TeamRun) => run.members.every((member) => member.step === 'done');

export function runKind(run: TeamRun, sessions: Sessions, seen: SeenSequences): RunKind {
  if (run.error) return 'failed';
  if (run.ended) return allDone(run) ? 'done' : 'halted';
  const progress = runProgress(run, sessions, seen);
  if (runNeedsUser(progress)) return 'ask';
  if (progress.reason === 'halted' || progress.reason === 'failed') return progress.reason;
  return allDone(run) && progress.reason !== 'working' ? 'done' : 'work';
}

/** The step a run waits for the user's own go on. */
export const awaited = (run: TeamRun): TeamRunMember | undefined => (run.ended || run.halted ? undefined : run.members.find((member) => asksUser(run, member)));

export interface RunDay { /** none for those under way */ day: string | null; runs: TeamRun[] }

/** Those under way, then the others by the day they started, the last one first. */
export function runDays(runs: readonly TeamRun[], kindOf: (run: TeamRun) => RunKind, query = ''): RunDay[] {
  const wanted = query.trim().toLowerCase();
  const says = (run: TeamRun) => !wanted || [run.task, run.teamName, ...run.members.map((member) => member.name ?? '')].join(' ').toLowerCase().includes(wanted);
  const shown = runs.filter(says).map((run) => ({ run, kind: kindOf(run) })).sort((a, b) => b.run.at - a.run.at);
  const open = shown.filter(({ run, kind }) => !run.ended && !run.error && kind !== 'done');
  const first = [...open.filter(({ kind }) => kind === 'ask'), ...open.filter(({ kind }) => kind !== 'ask')];
  const days: RunDay[] = first.length ? [{ day: null, runs: first.map(({ run }) => run) }] : [];
  for (const { run } of shown.filter((each) => !open.includes(each))) {
    const day = dayOf(run.at), last = days.at(-1);
    if (last?.day === day) last.runs.push(run); else days.push({ day, runs: [run] });
  }
  return days;
}

/** What a run is at, in words. */
export function runStage(run: TeamRun, sessions: Sessions, seen: SeenSequences): string {
  const words = t.teams;
  const nameOf = (id: string) => run.members.find((member) => member.memberId === id)?.name ?? run.leadName ?? words.lead;
  if (run.error) return run.error;
  const kind = runKind(run, sessions, seen);
  const done = run.members.filter((member) => member.step === 'done').length;
  if (run.ended || kind === 'done') return words.pipes.progress(done, run.members.length);
  const go = kind === 'ask' ? awaited(run) : undefined;
  const label = go && run.crew?.members.find((member) => member.id === go.memberId)?.wait?.label;
  if (go && label) return words.page.runs.says(nameOf(go.memberId), label);
  const progress = runProgress(run, sessions, seen);
  if (progress.reason !== 'working') return words.list.progress[progress.reason](progress.members.map(nameOf).join(', '));
  const working = run.members.filter((member) => member.step === 'started');
  if (working.length > 1) return words.salon.typing(working.map((member) => nameOf(member.memberId)));
  const session = sessions[working[0]?.sessionId ?? run.leadSessionId ?? ''];
  const said = lastSentence(session?.lastWords ?? session?.lastMessage ?? '');
  const name = working.length ? nameOf(working[0].memberId) : run.leadName ?? words.lead;
  return said ? words.page.runs.says(name, said) : words.salon.typing([name]);
}
