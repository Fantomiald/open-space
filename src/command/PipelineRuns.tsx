import { useMemo } from 'react';
import { asksUser, inputOfTeam, type Team, type TeamRun } from '../../shared/teams.ts';
import { dayOf } from '../../shared/usage.ts';
import { locale, t } from '../i18n/index.ts';
import { capitalized, formatAge, formatAgo, formatClock } from '../lib/format.ts';
import { useNow } from '../lib/useNow.ts';
import { useSessions } from '../state/sessions.ts';
import { planOf, type LiveState } from '../state/team-live.ts';
import { awaited, runDays, runKind, runStage, type RunKind } from '../state/team-runs.ts';
import { daysUntil } from '../state/usage.ts';
import { AgentMark } from './AgentMark.tsx';
import { ContextMenu, useContextMenu } from './ContextMenu.tsx';
import { Fibre } from './Fibre.tsx';
import { BackIcon, KeepIcon, MessageIcon, MoreIcon, PlayIcon, ResetIcon, SearchIcon, SquareStopIcon, StopIcon } from './Icons.tsx';
import { LiveFlow } from './LiveFlow.tsx';
import { MenuItems, type MenuItem } from './MenuItems.tsx';
import { useCan } from './useCan.ts';
import { useEscape } from './useEscape.ts';

const MOST_MARKS = 5;

const taskOf = (run: TeamRun) => capitalized(run.task.trim().split('\n')[0].slice(0, 160)) || t.teams.run.noTask;

function useKind() {
  const sessions = useSessions((s) => s.sessions);
  const seen = useSessions((s) => s.seen);
  return { sessions, seen, kindOf: (run: TeamRun): RunKind => runKind(run, sessions, seen) };
}

/** What can be done with a run, in words. */
function useRunActions(run: TeamRun, kind: RunKind) {
  const { stopTeamRun, haltTeamRun, continueTeamRun, reopenTeamRun, approveTeamMember, openTeams, show } = useSessions.getState();
  const lead = useSessions((s) => (run.leadSessionId && s.sessions[run.leadSessionId] ? run.leadSessionId : null));
  const ends = useCan('stopTeamRun'), halts = useCan('haltTeamRun'), reopens = useCan('reopenTeamRun'), approves = useCan('approveTeamMember');
  const words = t.teams.run, own = t.teams.page.runs;
  const talk = lead ? () => { openTeams(false); show(lead); } : null;
  const go = approves ? awaited(run) : undefined;
  const over = run.ended || kind === 'done';
  const items: MenuItem[] = [
    ...(talk ? [{ label: words.conversation, icon: <MessageIcon />, run: talk }] : []),
    ...(!over && halts ? [run.halted ? { label: words.continue, icon: <PlayIcon />, run: () => continueTeamRun(run.id) } : { label: words.stop, title: words.stopHint, icon: <StopIcon />, run: () => haltTeamRun(run.id) }] : []),
    ...(run.ended && !run.error && reopens ? [{ label: words.reopen, icon: <ResetIcon />, run: () => reopenTeamRun(run.id) }] : []),
    ...(!run.ended && ends ? [over ? { label: own.file, icon: <KeepIcon />, run: () => stopTeamRun(run.id) } : { label: own.end, icon: <SquareStopIcon />, run: () => stopTeamRun(run.id), danger: true }] : []),
  ];
  return { items, talk, go: go ? () => approveTeamMember(run.id, go.memberId) : null, approve: approves ? (id: string) => approveTeamMember(run.id, id) : undefined };
}

function usePlan(run: TeamRun, team?: Team) {
  const agents = useSessions((s) => s.agents);
  const sessions = useSessions((s) => s.sessions);
  return useMemo(() => {
    const plan = run.crew ?? (team ? inputOfTeam(team) : { lead: { name: run.leadName ?? t.teams.lead, prompt: '', model: '', effort: '' as const }, members: [] });
    return planOf(plan, agents, { run, sessions, asks: (member) => asksUser(run, member, team) });
  }, [run, team, agents, sessions]);
}

export const RunSearch = ({ value, onChange }: { value: string; onChange: (query: string) => void }) => (
  <label className="cp-search-field"><SearchIcon /><input type="search" value={value} placeholder={t.teams.page.runs.search} aria-label={t.teams.page.runs.search} onChange={(e) => onChange(e.target.value)} /></label>
);

/** The runs, those under way first: of every pipeline on its page, of one in it. */
export function PipelineRuns({ runs, query, named, onOpen }: { runs: readonly TeamRun[]; query: string; /** says whose each is */ named?: boolean; onOpen: (run: TeamRun) => void }) {
  const { kindOf } = useKind();
  const now = useNow(30_000);
  const words = t.teams.page.runs;
  const today = dayOf(now);
  const days = runDays(runs, kindOf, query);
  const nameOf = (day: string | null) => (day === null ? words.now : day === today ? t.usage.today : day === daysUntil(today, 2)[0] ? t.usage.yesterday : capitalized(new Date(`${day}T12:00`).toLocaleDateString(locale(), { weekday: 'long', day: 'numeric', month: 'short' })));
  return (
    <div className="cp-runs">
      {days.map(({ day, runs: own }) => (
        <section key={day ?? 'now'} aria-label={nameOf(day)}>
          <h3>{nameOf(day)}<span>{own.length}</span></h3>
          <ul className="cp-block">{own.map((run) => <RunRow key={run.id} run={run} kind={kindOf(run)} named={named} now={now} onOpen={() => onOpen(run)} />)}</ul>
        </section>
      ))}
      {!days.length && <p className="cp-prefs__empty">{runs.length ? words.noneFound : words.none}</p>}
    </div>
  );
}

function RunRow({ run, kind, named, now, onOpen }: { run: TeamRun; kind: RunKind; named?: boolean; now: number; onOpen: () => void }) {
  const { sessions, seen } = useKind();
  const team = useSessions((s) => s.teams.teams.find((each) => each.id === run.teamId));
  const plan = usePlan(run, team);
  const { items, talk, go } = useRunActions(run, kind);
  const { menu, close, openAt, triggers } = useContextMenu<string>();
  const words = t.teams.run, own = t.teams.page.runs;
  const members = plan.steps.slice(1).flat();
  const stage = runStage(run, sessions, seen), task = taskOf(run);
  const over = run.ended || kind === 'done';
  return (
    <li className="cp-run" data-kind={kind} data-menu={menu ? 'open' : undefined} {...triggers('row')}>
      {menu && <ContextMenu key={menu.id} menu={menu} label={task} onClose={close}><MenuItems items={items} close={close} /></ContextMenu>}
      <button type="button" className="cp-run__open" aria-label={[task, run.teamName, own.states[kind], stage].join(', ')} onClick={onOpen} />
      <span className="cp-run__marks" aria-hidden="true">
        {members.slice(0, MOST_MARKS).map((agent) => <RunMark key={agent.id} name={agent.name} about={agent.about} script={agent.script} state={agent.state ?? 'wait'} />)}
        {members.length > MOST_MARKS && <small>+{members.length - MOST_MARKS}</small>}
      </span>
      <span className="cp-run__text"><strong>{task}</strong><small title={stage}>{[named && run.teamName, stage].filter(Boolean).join(' · ')}</small></span>
      {kind === 'ask' && go && <button type="button" className="cp-button" data-variant="primary" onClick={go}>{words.go}</button>}
      {kind === 'ask' && !go && talk && <button type="button" className="cp-button" data-variant="primary" onClick={talk}>{words.answer}</button>}
      {kind !== 'ask' && talk && <button type="button" className="cp-button cp-run__talk" data-variant="quiet" onClick={talk}>{words.conversation}</button>}
      <span className="cp-run__state" data-kind={kind}>{own.states[kind]}</span>
      <time dateTime={new Date(run.at).toISOString()} title={formatAgo(now - run.at)}>{over || run.error ? formatClock(run.at) : formatAge(now - run.at)}</time>
      <button type="button" className="cp-icon-button cp-run__more" aria-label={own.more} title={own.more} aria-haspopup="menu" disabled={!items.length} onClick={(event) => openAt('row', event)}><MoreIcon /></button>
    </li>
  );
}

const RunMark = ({ name, about, script, state }: { name: string; about?: readonly (string | undefined)[]; script?: boolean; state: LiveState }) => (
  <span data-state={state}><AgentMark name={name} about={about} script={script} size="sm" />{state === 'work' && <Fibre />}</span>
);

/** One run over the whole page, live: who works, what goes back, and the user's go. */
export function RunView({ run, onBack }: { run: TeamRun; onBack: () => void }) {
  const { kindOf } = useKind();
  const team = useSessions((s) => s.teams.teams.find((each) => each.id === run.teamId));
  const sessions = useSessions((s) => s.sessions);
  const kind = kindOf(run);
  const plan = usePlan(run, team);
  const { items, talk, approve } = useRunActions(run, kind);
  const { menu, close, openAt } = useContextMenu<string>();
  const { openTeams, show } = useSessions.getState();
  const words = t.teams.run, own = t.teams.page.runs;
  const task = taskOf(run);
  const others = items.filter((item) => item.run !== talk);
  useEscape(onBack);
  const open = (id: string) => {
    const session = run.members.find((member) => member.memberId === id)?.sessionId ?? run.leadSessionId;
    if (session && sessions[session]) { openTeams(false); show(session); }
  };
  return (
    <section className="cp-pipe cp-run-view" aria-label={task}>
      <header className="cp-pipe__head">
        <button type="button" className="cp-icon-button" aria-label={own.back} title={own.back} onClick={onBack}><BackIcon /></button>
        <h2 title={task}>{task}</h2>
        <span className="cp-run-view__team">{run.teamName}</span>
        <span className="cp-pipe__grow" />
        <span className="cp-run__state" data-kind={kind}>{own.states[kind]}</span>
        {menu && <ContextMenu key={menu.id} menu={menu} label={task} onClose={close}><MenuItems items={others} close={close} /></ContextMenu>}
        <button type="button" className="cp-icon-button" aria-label={own.more} title={own.more} aria-haspopup="menu" disabled={!others.length} onClick={(event) => openAt('view', event)}><MoreIcon /></button>
        {talk && <button type="button" className="cp-button" onClick={talk}><MessageIcon />{words.conversation}</button>}
      </header>
      {run.error && <p className="cp-trigger__error cp-pipe__alert" role="alert">{run.error}</p>}
      <div className="cp-run-view__flow"><LiveFlow plan={plan} size="page" least={0.8} label={t.teams.salon.flowLabel(run.teamName)} onGo={approve} onOpen={open} /></div>
    </section>
  );
}
