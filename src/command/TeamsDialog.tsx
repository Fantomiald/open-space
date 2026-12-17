import { type ReactNode, useEffect, useMemo, useRef, useState } from 'react';
import { AgentList, AgentPage } from './AgentsView.tsx';
import type { Agent } from '../../shared/agents.ts';
import { PERMISSION_MODES } from '../../shared/protocol.ts';
import { defaultFolder } from '../../shared/folders.ts';
import { inputOfTeam, lastTeamRuns, MAX_MEMBERS, parseTeamInput, type Team, type TeamError, type TeamInput, type TeamRun } from '../../shared/teams.ts';
import { t } from '../i18n/index.ts';
import { formatAgo, homeRelative } from '../lib/format.ts';
import { useNow } from '../lib/useNow.ts';
import { modeLabel } from '../state/labels.ts';
import { useSessions } from '../state/sessions.ts';
import { folderChoices } from '../state/triggers.ts';
import { liveCounts, liveRunOf, newTeamInput, runState, type RunState } from '../state/teams.ts';
import { blankAgent, freeAgentName } from '../state/agents.ts';
import { useTeamFace } from './SessionFace.tsx';
import { FolderPicker } from './FolderPicker.tsx';
import { AccountMenu } from './Accounts.tsx';
import { HaltButton } from './TeamBar.tsx';
import { Row } from './PrefsRow.tsx';
import { SpawnedRow } from './SpawnedRow.tsx';
import { DEFAULT_SPAWNED } from '../../shared/triggers.ts';
import { TeamFlow } from './TeamFlow.tsx';
import { CheckIcon, FolderIcon, MessageIcon, SendIcon, PlayIcon, PlusIcon, RemoveIcon, ResetIcon, SparklesIcon, StartingIcon, TagIcon, PipelineIcon, TuneIcon, TypeIcon, ItsMeIcon, RestIcon } from './Icons.tsx';
import { Modal } from './Modal.tsx';
import { PageHead } from './PageHead.tsx';
import { SaveNote } from './SaveNote.tsx';
import { useAutosave } from './useAutosave.ts';
import { useCan } from './useCan.ts';
import { useUndo } from './useUndo.ts';

type Shown = string | 'new' | null;

export function TeamsDialog() {
  const open = useSessions((s) => s.teamsOpen && s.mode !== 'focus');
  return open ? <Teams /> : null;
}

export function TeamsPage() {
  return <Teams page />;
}

type View = 'missions' | 'agents';

function Teams({ page = false }: { page?: boolean }) {
  const state = useSessions((s) => s.teams);
  const asked = useSessions((s) => s.teamId);
  const agents = useSessions((s) => s.agents);
  const openTeams = useSessions((s) => s.openTeams);
  const manages = useCan('saveTeam');
  const [view, setView] = useState<View>('missions');
  const [shown, setShown] = useState<Shown>(() => asked ?? (page ? null : state.teams[0]?.id ?? (manages ? 'new' : null)));
  const [agent, setAgent] = useState<string | null>(null);
  const [fresh, setFresh] = useState<Agent | null>(null);
  const [visit, setVisit] = useState(0);
  const words = t.teams;
  const team = shown && shown !== 'new' ? state.teams.find((each) => each.id === shown) ?? null : null;
  const close = page ? () => setShown(null) : () => openTeams(false);

  const known = useRef(new Set(state.teams.map((each) => each.id)));
  useEffect(() => {
    const added = state.teams.find((each) => !known.current.has(each.id));
    known.current = new Set(state.teams.map((each) => each.id));
    if (added && shown === 'new') setShown(added.id);
    else if (shown && shown !== 'new' && !state.teams.some((each) => each.id === shown)) setShown(page ? null : state.teams[0]?.id ?? 'new');
  }, [state.teams, shown, page]);

  const openAgent = (id: string | null, made?: Agent) => { setView('agents'); setAgent(id); setFresh(made ?? null); setVisit((count) => count + 1); };
  const pickAgent = (id: string | 'new') => {
    if (id !== 'new') { openAgent(id); return; }
    const made = blankAgent(freeAgentName(agents, words.agents.newName));
    if (useSessions.getState().saveAgent(made)) openAgent(made.id, made);
  };
  const pickMission = (id: string) => { setView('missions'); setShown(id); };
  const switchTo = (next: View) => { setView(next); if (next === 'agents' && agent === null) setAgent(agents[0]?.id ?? null); };
  const views = (
    <div className="cp-segmented cp-teams__views" role="group" aria-label={words.title}>
      <button type="button" aria-pressed={view === 'missions'} onClick={() => switchTo('missions')}>{words.views.missions}</button>
      <button type="button" aria-pressed={view === 'agents'} onClick={() => switchTo('agents')}>{words.views.agents}</button>
    </div>
  );
  const shownAgent = agent && (agents.some((each) => each.id === agent) || fresh?.id === agent) ? agent : null;
  const agentPage = shownAgent === null ? null : (
    <AgentPage key={`${visit}:${shownAgent}`} id={shownAgent} fresh={fresh?.id === shownAgent ? fresh : null} onPick={(id, made) => openAgent(id ?? agents.find((each) => each.id !== shownAgent)?.id ?? null, made)} onMission={pickMission} close={page ? () => setAgent(null) : close} />
  );
  const detail = shown === null ? null : <TeamDetail key={shown} team={team} close={close} onDescribed={() => openTeams(false)} onAgent={pickAgent} />;
  if (page) {
    const action = view === 'agents'
      ? manages && <button type="button" className="cp-button" data-variant="primary" onClick={() => pickAgent('new')}><PlusIcon />{words.agents.add}</button>
      : manages && state.teams.length > 0 && <button type="button" className="cp-button" data-variant="primary" aria-pressed={shown === 'new'} onClick={() => setShown('new')}><PlusIcon />{words.add}</button>;
    const head = <TeamsHead agents={view === 'agents'} views={views}>{action}</TeamsHead>;
    if (view === 'agents') {
      return (
        <section className="cp-automata-page cp-teams-page" aria-label={words.agents.title}>
          <div className="cp-autoboard cp-teams-page__agents">
            {head}
            <div className="cp-teams-page__panel">
              <aside className="cp-agents__side-list">
                <AgentList shown={shownAgent} onPick={openAgent} />
              </aside>
              <div className="cp-teams-page__agent">{agentPage ?? <p className="cp-prefs__empty">{words.agents.none}</p>}</div>
            </div>
          </div>
        </section>
      );
    }
    return (
      <section className="cp-automata-page cp-teams-page" aria-label={words.title} data-open={shown !== null || undefined}>
        {detail ? <div className="cp-teams-page__detail">{detail}</div> : <TeamBoard shown={shown} onPick={setShown} head={head} />}
      </section>
    );
  }
  return (
    <Modal title={words.title} onClose={close} look="panel">
      <div className="cp-prefs cp-team cp-teams">
        <aside className="cp-prefs__side">
          {views}
          {view === 'missions' ? (
            <>
              {manages && (
                <button type="button" className="cp-button cp-team__add" aria-pressed={shown === 'new'} onClick={() => setShown('new')}>
                  <PlusIcon /><span className="cp-team__label">{words.add}</span>
                </button>
              )}
              <nav className="cp-prefs__menu" aria-label={words.title}>
                {state.teams.map((each) => (
                  <button key={each.id} type="button" aria-current={shown === each.id ? 'page' : undefined} onClick={() => setShown(each.id)}>
                    <PipelineIcon /><span>{each.name}</span><TeamDot team={each} />
                  </button>
                ))}
              </nav>
            </>
          ) : (
            <>
              {manages && (
                <button type="button" className="cp-button cp-team__add" onClick={() => pickAgent('new')}>
                  <PlusIcon /><span className="cp-team__label">{words.agents.add}</span>
                </button>
              )}
              <AgentList shown={shownAgent} onPick={openAgent} />
            </>
          )}
        </aside>
        <div className="cp-prefs__main">
          {view === 'missions' ? detail ?? <p className="cp-prefs__empty">{words.none}</p> : agentPage ?? <p className="cp-prefs__empty">{words.agents.none}</p>}
        </div>
      </div>
    </Modal>
  );
}

function useRunState(run: TeamRun | null): RunState {
  const sessions = useSessions((s) => s.sessions);
  const seen = useSessions((s) => s.seen);
  return runState(run, sessions, seen);
}

function TeamDot({ team }: { team: Team }) {
  const runs = useSessions((s) => s.teams.runs);
  const sessions = useSessions((s) => s.sessions);
  const seen = useSessions((s) => s.seen);
  const counts = liveCounts(team.id, runs, sessions, seen);
  return counts.live ? <span className="cp-teams__dot" data-state={counts.asking ? 'asking' : 'working'} aria-hidden="true" /> : null;
}

function LivePill({ counts }: { counts: Record<'live' | 'asking', number> }) {
  const words = t.teams;
  if (!counts.live) return <span className="cp-autoboard__none">{words.noLive}</span>;
  return (
    <span className="cp-teams__state" data-state={counts.asking ? 'asking' : 'working'}>
      {counts.asking ? <span className="cp-teams__dot" data-state="asking" aria-hidden="true" /> : <StartingIcon />}
      {counts.asking ? words.liveAsking(counts.live, counts.asking) : words.liveRuns(counts.live)}
    </span>
  );
}

function StatePill({ status }: { status: RunState }) {
  return (
    <span className="cp-teams__state" data-state={status}>
      {status === 'working' ? <StartingIcon /> : <span className="cp-teams__dot" data-state={status} aria-hidden="true" />}
      {t.teams.states[status]}
    </span>
  );
}

function Heads({ team }: { team: Team }) {
  const face = useTeamFace(team.id, team.members);
  const people = [{ name: team.lead.name, agent: undefined }, ...team.members].filter((each) => each.name);
  return (
    <span className="cp-teams__heads">
      {people.slice(0, 6).map((each) => <img key={each.name} src={face(each.name, each.agent)} alt="" width={24} height={24} title={each.name} />)}
      {people.length > 6 && <small>+{people.length - 6}</small>}
    </span>
  );
}

function TeamsHead({ agents, views, children }: { agents: boolean; views: ReactNode; children: ReactNode }) {
  const state = useSessions((s) => s.teams);
  const count = useSessions((s) => s.agents.length);
  const sessions = useSessions((s) => s.sessions);
  const seen = useSessions((s) => s.seen);
  const words = t.teams;
  const working = state.teams.filter((team) => runState(liveRunOf(team.id, state.runs), sessions, seen) !== 'resting').length;
  return (
    <div className="cp-autoboard__head">
      <div className="cp-autoboard__title">
        <h2>{agents ? words.agents.title : words.title}</h2>
        <p>{agents ? words.agents.summary(count) : words.summary(state.teams.length, working)}</p>
      </div>
      {views}
      {children}
    </div>
  );
}

function TeamBoard({ shown, onPick, head }: { shown: Shown; onPick: (id: Shown) => void; head: ReactNode }) {
  const state = useSessions((s) => s.teams);
  const sessions = useSessions((s) => s.sessions);
  const seen = useSessions((s) => s.seen);
  const manages = useCan('saveTeam');
  const now = useNow(30_000);
  const words = t.teams;
  const last = useMemo(() => lastTeamRuns(state.runs), [state.runs]);
  return (
    <div className="cp-autoboard cp-teams__board">
      {head}
      {state.teams.length === 0 ? (
        <div className="cp-autoboard__empty">
          <span className="cp-autoboard__empty-icon"><PipelineIcon /></span>
          <h3>{words.none}</h3>
          <p>{words.noneIntro}</p>
          {manages && <button type="button" className="cp-button" data-variant="primary" onClick={() => onPick('new')}><PlusIcon />{words.add}</button>}
        </div>
      ) : (
        <div className="cp-autoboard__table cp-teams__table" role="table" aria-label={words.title}>
          <div className="cp-autoboard__row" role="row" data-head>
            <span role="columnheader">{words.columns.name}</span><span role="columnheader">{words.columns.members}</span>
            <span role="columnheader">{words.columns.last}</span><span role="columnheader">{words.columns.state}</span><span role="columnheader" />
          </div>
          {state.teams.map((team) => {
            const run = last.get(team.id);
            const counts = liveCounts(team.id, state.runs, sessions, seen);
            return (
              <div key={team.id} className="cp-autoboard__row" role="row" aria-current={shown === team.id || undefined} onClick={() => onPick(team.id)}>
                <span className="cp-autoboard__name" role="cell">
                  <button type="button" className="cp-autoboard__open" onClick={(e) => { e.stopPropagation(); onPick(team.id); }}>{team.name}</button>
                  {team.note && <small>{team.note}</small>}
                </span>
                <span role="cell"><Heads team={team} /></span>
                <span role="cell" className="cp-teams__last">{run ? formatAgo(now - run.at) : <span className="cp-autoboard__none">{words.never}</span>}</span>
                <span role="cell"><LivePill counts={counts} /></span>
                <span role="cell" onClick={(e) => e.stopPropagation()}>
                  <button type="button" className="cp-icon-button" aria-label={words.launch} title={words.launchTitle} onClick={() => onPick(team.id)}><PlayIcon /></button>
                </span>
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
}

function TeamDetail({ team, close, onDescribed, onAgent }: { team: Team | null; close: () => void; onDescribed: () => void; onAgent: (name: string | 'new') => void }) {
  const roots = useSessions((s) => s.roots);
  const defaults = useSessions((s) => s.preferences);
  const sessions = useSessions((s) => s.sessions);
  const directories = useSessions((s) => s.directories);
  const serverError = useSessions((s) => s.teamError);
  const runs = useSessions((s) => s.teams.runs);
  const accounts = useSessions((s) => s.accounts);
  const { saveTeam, deleteTeam, launchTeam, createSession, send } = useSessions.getState();
  const manages = useCan('saveTeam'), launches = useCan('launchTeam');
  const words = t.teams;
  const [draft, setDraft] = useState<TeamInput>(() => (team ? inputOfTeam(team) : newTeamInput(defaultFolder(roots, defaults.defaultFolder), defaults.model, defaults.permissionMode)));
  const [problem, setProblem] = useState<string | null>(null);
  const [open, setOpen] = useState<string | null>(null);
  const [confirmRemove, setConfirmRemove] = useState(false);
  const [description, setDescription] = useState('');
  const [task, setTask] = useState('');
  const [launchAccount, setLaunchAccount] = useState<string | null>(null);
  const face = useTeamFace(team?.id ?? 'new', draft.members);
  useEffect(() => { send({ t: 'directories' }); }, [send]);
  const folders = useMemo(() => [...new Set([...folderChoices(Object.values(sessions), roots), ...directories])], [sessions, roots, directories]);
  const launchers = useSessions((s) => (team ? s.triggers.triggers.filter((trigger) => trigger.team === team.id && trigger.enabled).length : 0));
  const history = useUndo(draft, (next: TeamInput) => { setDraft(next); setProblem(null); });
  const change = (next: TeamInput) => {
    if (next.members.length > MAX_MEMBERS && next.members.length > draft.members.length) { setProblem(words.errors.tooMany); return; }
    history.change(next);
  };

  const sendTeam = (input: TeamInput) => {
    const parsed = parseTeamInput(input);
    if ('error' in parsed) return words.errors[parsed.error];
    return saveTeam(team?.id ?? null, parsed.input) ? null : words.noServer;
  };
  const { status } = useAutosave(draft, (input) => (team ? sendTeam(input) : null));
  const create = () => setProblem(sendTeam(draft));
  const describe = () => {
    const text = description.trim();
    if (!text) return;
    if (createSession({ cwd: draft.cwd || defaultFolder(roots, defaults.defaultFolder), text: words.describe.prompt(text, team?.id ?? null), permissionMode: defaults.permissionMode, ...(defaults.model ? { model: defaults.model } : {}) })) {
      setDescription('');
      onDescribed();
    }
  };
  const launch = () => {
    if (!team) return;
    launchTeam(team.id, task, launchAccount ?? draft.account ?? '');
    setTask('');
    setLaunchAccount(null);
  };
  const shownError = problem ?? (serverError ? (Object.hasOwn(words.errors, serverError) ? words.errors[serverError as TeamError] : serverError) : null);

  return (
    <>
      <PageHead picture={<PipelineIcon />} title={draft.name.trim() || words.newTeam} intro={draft.note || (team ? words.agentsCount(draft.members.length) : words.newTeam)} close={close}>
        {team && manages && (
          <>
            <SaveNote status={status} />
            {confirmRemove
              ? <button type="button" className="cp-button" data-variant="danger" onClick={() => deleteTeam(team.id)} onBlur={() => setConfirmRemove(false)}><RemoveIcon />{words.confirmRemove}</button>
              : <button type="button" className="cp-icon-button" aria-label={words.remove} title={words.remove} onClick={() => setConfirmRemove(true)}><RemoveIcon /></button>}
          </>
        )}
      </PageHead>
      <div className="cp-prefs__content cp-teams__content">
        {shownError && <p className="cp-trigger__error" role="alert">{shownError}</p>}
        {confirmRemove && launchers > 0 && <p className="cp-trigger__error" role="alert">{words.removePauses(launchers)}</p>}
        {manages && (
          <div className="cp-teams__describe">
            <SparklesIcon />
            <input value={description} placeholder={words.describe.title} aria-label={words.describe.title}
              onChange={(e) => setDescription(e.target.value)} onKeyDown={(e) => { if (e.key === 'Enter') { e.preventDefault(); describe(); } }} />
            {description.trim() && <button type="button" className="cp-icon-button cp-teams__send" aria-label={words.describe.send} title={words.describe.send} onClick={describe}><SendIcon /></button>}
          </div>
        )}
        <TeamFlow draft={draft} change={change} history={history} face={face} manages={manages} open={open} setOpen={setOpen} onAgent={onAgent} />
        {manages && (
          <section className="cp-prefs__group" aria-label={words.settings}>
            <h4 className="cp-prefs__group-title">{words.settings}</h4>
            <div className="cp-prefs__card">
              <Row id="team-name" icon={<TagIcon />} title={words.name} hint={words.nameHint}>
                <input value={draft.name} maxLength={60} placeholder={words.namePlaceholder} aria-label={words.name} onChange={(e) => change({ ...draft, name: e.target.value })} />
              </Row>
              <Row id="team-note" icon={<TypeIcon />} title={words.note} hint={words.noteHint}>
                <input value={draft.note} maxLength={120} placeholder={words.notePlaceholder} aria-label={words.note} onChange={(e) => change({ ...draft, note: e.target.value })} />
              </Row>
              <Row id="team-folder" wide icon={<FolderIcon />} title={words.folder} hint={words.folderHint}>
                <FolderPicker field directories={folders} value={draft.cwd} placeholder={homeRelative(roots[0] ?? '')} onChange={(cwd) => change({ ...draft, cwd })} />
              </Row>
              <Row id="team-mode" icon={<TuneIcon />} title={words.mode} hint={words.modeHint}>
                <select value={draft.permissionMode} aria-label={words.mode} onChange={(e) => change({ ...draft, permissionMode: e.target.value as TeamInput['permissionMode'] })}>
                  {PERMISSION_MODES.map((mode) => <option key={mode} value={mode}>{modeLabel(mode, 'short')}</option>)}
                </select>
              </Row>
              {accounts.length > 1 && (
                <Row id="team-account" icon={<ItsMeIcon />} title={words.account} hint={words.accountHint}>
                  <AccountSelect field value={draft.account ?? ''} label={words.account} onChange={(account) => change({ ...draft, account })} />
                </Row>
              )}
              <SpawnedRow value={draft.spawned ?? DEFAULT_SPAWNED} onChange={(spawned) => change({ ...draft, spawned })} />
            </div>
          </section>
        )}
        {team && <TeamRuns runs={runs.filter((run) => run.teamId === team.id)} />}
      </div>
      <footer className="cp-teams__foot">
        {team && launches ? (
          <div className="cp-teams__launchbox">
            <textarea rows={1} value={task} placeholder={words.taskPlaceholder} aria-label={words.launchTitle}
              onKeyDown={(e) => { if (e.key === 'Enter' && !e.shiftKey && !e.nativeEvent.isComposing) { e.preventDefault(); launch(); } }} onChange={(e) => setTask(e.target.value)} />
            {accounts.length > 1 && <AccountSelect value={launchAccount ?? draft.account ?? ''} label={words.launchAccount} onChange={setLaunchAccount} />}
            <button type="button" className="cp-button" data-variant="primary" onClick={launch}><PlayIcon />{words.launch}</button>
          </div>
        ) : !team && manages ? (
          <div className="cp-teams__foot-row">
            <span className="cp-teams__hint" />
            <button type="button" className="cp-button" data-variant="quiet" onClick={close}>{words.cancel}</button>
            <button type="button" className="cp-button" data-variant="primary" onClick={create}>{words.create}</button>
          </div>
        ) : null}
      </footer>
    </>
  );
}

function AccountSelect({ value, label, field = false, onChange }: { value: string; label: string; field?: boolean; onChange: (account: string) => void }) {
  const accounts = useSessions((s) => s.accounts);
  const known = value === '' || accounts.some((each) => (each.id || 'main') === value);
  return <AccountMenu field={field} value={known ? value : ''} inherit={t.teams.accountDefault} heading={label} label={(name) => `${label}: ${name}`} onChange={onChange} />;
}

function TeamRuns({ runs }: { runs: readonly TeamRun[] }) {
  const words = t.teams.run;
  const shown = [...runs].sort((a, b) => b.at - a.at).slice(0, 5);
  return (
    <section className="cp-prefs__group cp-trigger__history" aria-label={words.history}>
      <h4 className="cp-prefs__group-title">{words.history}</h4>
      {shown.length
        ? <ul className="cp-prefs__card cp-trigger__runs">{shown.map((run) => <TeamRunRow key={run.id} run={run} reopenable />)}</ul>
        : <p className="cp-prefs__empty">{words.none}</p>}
    </section>
  );
}

function TeamRunRow({ run, reopenable }: { run: TeamRun; reopenable: boolean }) {
  const now = useNow(30_000);
  const sessions = useSessions((s) => s.sessions);
  const stopTeamRun = useSessions((s) => s.stopTeamRun);
  const reopens = useCan('reopenTeamRun'), stops = useCan('stopTeamRun');
  const { openTeams, show, reopenTeamRun } = useSessions.getState();
  const words = t.teams.run;
  const status = useRunState(run.ended ? null : run);
  const done = run.members.filter((member) => member.step === 'done').length;
  const finished = !!run.ended || (status === 'resting' && done === run.members.length);
  const outcome = run.error ? words.failed : finished ? words.finished : t.teams.states[status];
  const task = run.task.split('\n')[0].slice(0, 120);
  return (
    <li data-outcome={run.error ? 'failed' : finished ? 'done' : status}>
      <span className="cp-trigger__run-text">
        {finished || run.error ? <span className="cp-teams__state" data-state={run.error ? 'failed' : 'done'}>{run.error ? null : <CheckIcon />}{outcome}</span> : <StatePill status={status} />}
        <span className="cp-trigger__outcome">{task || words.noTask}</span>
        <span className="cp-trigger__run-meta">{[finished || run.error ? formatAgo(now - run.at) : words.progress(done, run.members.length, formatAgo(now - run.at)), run.error ?? ''].filter(Boolean).join(' · ')}</span>
      </span>
      <span className="cp-teams__run-actions">
        {!run.ended && stops && <button type="button" className="cp-icon-button" aria-label={words.close} title={words.closeHint} onClick={() => stopTeamRun(run.id)}><RestIcon /></button>}
        {run.leadSessionId && sessions[run.leadSessionId] && <button type="button" className="cp-button" data-size="small" onClick={() => { openTeams(false); show(run.leadSessionId!); }}><MessageIcon />{words.conversation}</button>}
        {!run.ended && !finished && <HaltButton run={run} />}
        {run.ended && !run.error && reopenable && reopens && <button type="button" className="cp-button" data-size="small" title={words.reopenHint} onClick={() => reopenTeamRun(run.id)}><ResetIcon />{words.reopen}</button>}
      </span>
    </li>
  );
}
