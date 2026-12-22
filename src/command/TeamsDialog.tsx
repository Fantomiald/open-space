import { Fragment, useEffect, useMemo, useRef, useState } from 'react';
import { AgentList, AgentPage } from './AgentsView.tsx';
import type { Agent } from '../../shared/agents.ts';
import { PERMISSION_MODES } from '../../shared/protocol.ts';
import { defaultFolder } from '../../shared/folders.ts';
import { inputOfTeam, lastTeamRuns, MAX_MEMBERS, parseTeamInput, type Team, type TeamError, type TeamInput, type TeamRun } from '../../shared/teams.ts';
import { t } from '../i18n/index.ts';
import { formatAge, formatAgo, homeRelative } from '../lib/format.ts';
import { useNow } from '../lib/useNow.ts';
import { modeLabel } from '../state/labels.ts';
import { isWriting, type TeamWriter } from '../state/team-writer.ts';
import { useSessions } from '../state/sessions.ts';
import { folderChoices } from '../state/triggers.ts';
import { failedMember, liveCounts, newTeamInput, runState, type RunState } from '../state/teams.ts';
import { useDismiss } from './useDismiss.ts';
import { blankAgent, freeAgentName } from '../state/agents.ts';
import { ScrollingName } from './ScrollingName.tsx';
import { useTeamFace } from './SessionFace.tsx';
import { FolderPicker } from './FolderPicker.tsx';
import { ContextMenu, useContextMenu } from './ContextMenu.tsx';
import { MenuItems } from './MenuItems.tsx';
import { AccountMenu, accountName } from './Accounts.tsx';
import { HaltButton } from './TeamBar.tsx';
import { EmptyState, Row } from './PrefsRow.tsx';
import { SpawnedRow } from './SpawnedRow.tsx';
import { UNSET_SPAWNED } from '../../shared/triggers.ts';
import { TeamFlow } from './TeamFlow.tsx';
import { CheckIcon, ChevronLeftIcon, CloseIcon, DuplicateIcon, FolderIcon, MessageIcon, MoreIcon, PlayIcon, PlusIcon, RemoveIcon, ResetIcon, SparklesIcon, StartingIcon, TagIcon, PipelineIcon, TuneIcon, TypeIcon, ItsMeIcon, AgentIcon, SendUpIcon } from './Icons.tsx';
import { Tooltip } from '../design/Tooltip.tsx';
import { useMenuBelow } from './useMenuBelow.ts';
import { Modal } from './Modal.tsx';
import { SaveNote } from './SaveNote.tsx';
import { useAutosave, type SaveStatus } from './useAutosave.ts';
import { useCan } from './useCan.ts';
import { useUndo } from './useUndo.ts';
import { Fibre } from './Fibre.tsx';

type Shown = string | 'new' | null;

const SAVED_SHOWN_MS = 1600;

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
  const [asking, setAsking] = useState<{ id: string; what: Asked; at: number } | null>(null);
  const ask = (id: string, what: Asked) => { setAsking({ id, what, at: Date.now() }); setView('missions'); setShown(id); };
  const teamAsk = useSessions((s) => s.teamAsk);
  useEffect(() => {
    if (!teamAsk) return;
    setAsking({ ...teamAsk, what: 'launch' });
    setView('missions');
    setShown(teamAsk.id);
    useSessions.setState({ teamAsk: null });
  }, [teamAsk]);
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
    <AgentPage key={`${visit}:${shownAgent}`} id={shownAgent} fresh={fresh?.id === shownAgent ? fresh : null} onPick={(id, made) => openAgent(id ?? agents.find((each) => each.id !== shownAgent)?.id ?? null, made)} onMission={pickMission} close={page ? undefined : close} back={page ? () => setAgent(null) : undefined} />
  );
  const detail = shown === null ? null : <TeamDetail key={shown} team={team} close={close} onAgent={pickAgent} />;
  if (page) {
    const current = shown ?? state.teams[0]?.id ?? null;
    const currentTeam = current && current !== 'new' ? state.teams.find((each) => each.id === current) ?? null : null;
    const main = view === 'agents'
      ? agentPage ?? <p className="cp-prefs__empty">{words.agents.none}</p>
      : current === null ? <TeamBoard onPick={setShown} /> : <TeamDetail key={asking?.id === current ? `${current}:${asking.at}` : current} asked={asking?.id === current ? asking.what : undefined} team={currentTeam} page close={close} onAgent={pickAgent} />;
    const opened = view === 'agents' ? shownAgent !== null && agent !== null : shown !== null;
    return (
      <section className="cp-automata-page cp-teams-page cp-pipes" aria-label={view === 'agents' ? words.agents.title : words.title} data-open={opened || undefined}>
        <aside className="cp-pipes__side">
          <div className="cp-segmented cp-pipes__views" role="group" aria-label={words.title}>
            <button type="button" aria-pressed={view === 'missions'} onClick={() => switchTo('missions')}><PipelineIcon />{words.views.missions}</button>
            <button type="button" aria-pressed={view === 'agents'} onClick={() => switchTo('agents')}><AgentIcon />{words.views.agents}</button>
          </div>
          {manages && (view === 'agents'
            ? <button type="button" className="cp-button cp-pipes__new" data-variant="create" onClick={() => pickAgent('new')}><PlusIcon />{words.agents.add}</button>
            : <button type="button" className="cp-button cp-pipes__new" data-variant="create" aria-pressed={shown === 'new'} onClick={() => setShown('new')}><PlusIcon />{words.add}</button>)}
          {view === 'agents' ? <AgentList shown={shownAgent} onPick={openAgent} /> : (
            <nav className="cp-pipes__list" aria-label={words.title}>
              {state.teams.map((each) => <PipelineRow key={each.id} team={each} current={current === each.id} onPick={() => setShown(each.id)} onAsk={(what) => ask(each.id, what)} />)}
            </nav>
          )}
        </aside>
        <div className="cp-pipes__main">{main}</div>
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
  return counts.live ? <span className="cp-teams__dot" data-state={counts.failed ? 'failed' : counts.asking ? 'asking' : 'working'} aria-hidden="true" /> : null;
}

function StatePill({ status, label }: { status: RunState; label?: string }) {
  return (
    <span className="cp-teams__state" data-state={status}>
      <span className="cp-teams__dot" data-state={status} aria-hidden="true" />
      {label ?? t.teams.states[status]}
    </span>
  );
}

function Heads({ team }: { team: Team }) {
  const face = useTeamFace(team.id, team.members);
  const people = [{ name: team.lead.name, agent: undefined }, ...team.members].filter((each) => each.name);
  return (
    <span className="cp-teams__heads">
      {people.slice(0, 6).map((each) => <Fragment key={each.name}>{face(each.name, each.agent, 'sm')}</Fragment>)}
    </span>
  );
}

type Asked = 'launch' | 'remove';

function PipelineRow({ team, current, onPick, onAsk }: { team: Team; current: boolean; onPick: () => void; onAsk: (what: Asked) => void }) {
  const { menu, close, triggers } = useContextMenu<string>();
  const manages = useCan('saveTeam'), launches = useCan('launchTeam');
  const duplicate = () => {
    const parsed = parseTeamInput({ ...inputOfTeam(team), name: t.teams.pipes.copyName(team.name).slice(0, 60) });
    if ('input' in parsed) useSessions.getState().saveTeam(null, parsed.input);
  };
  const runs = useSessions((s) => s.teams.runs);
  const sessions = useSessions((s) => s.sessions);
  const seen = useSessions((s) => s.seen);
  const now = useNow(30_000);
  const words = t.teams;
  const counts = liveCounts(team.id, runs, sessions, seen);
  const last = lastTeamRuns(runs).get(team.id);
  return (
    <>
      {menu && (
        <ContextMenu key={menu.id} menu={menu} label={team.name} onClose={close}>
          <MenuItems close={close} items={[
            ...(launches ? [{ label: words.pipes.launch, icon: <PlayIcon />, run: () => onAsk('launch') }] : []),
            ...(manages ? [{ label: words.pipes.duplicate, icon: <DuplicateIcon />, run: duplicate }, { label: words.remove, icon: <RemoveIcon />, run: () => onAsk('remove'), danger: true }] : []),
          ]} />
        </ContextMenu>
      )}
      <button type="button" className="cp-pipes__row" aria-current={current ? 'page' : undefined} onClick={onPick} {...triggers('row')}>
        <span className="cp-pipes__row-title"><ScrollingName className="cp-pipes__row-name">{team.name}</ScrollingName>{counts.live > 0 && <span className="cp-pipes__live" data-state={counts.failed ? 'failed' : counts.asking ? 'asking' : 'working'}>{counts.failed ? words.pipes.failed : words.pipes.live}</span>}{last && <time className="cp-pipes__row-time" dateTime={new Date(last.at).toISOString()} title={formatAgo(now - last.at)}>{formatAge(now - last.at)}</time>}</span>
        {team.note && <small className="cp-pipes__row-note">{team.note}</small>}
        <span className="cp-pipes__row-meta"><Heads team={team} /><small>{words.list.agents(team.members.filter((member) => !member.script).length)}</small></span>
      </button>
    </>
  );
}

function TeamBoard({ onPick }: { onPick: (id: Shown) => void }) {
  const manages = useCan('saveTeam');
  const words = t.teams;
  return (
    <div className="cp-autoboard cp-teams__board">
      <div className="cp-autoboard__empty">
        <span className="cp-autoboard__empty-icon"><PipelineIcon /></span>
        <h3>{words.none}</h3>
        <p>{words.noneIntro}</p>
        {manages && <button type="button" className="cp-button" data-variant="primary" onClick={() => onPick('new')}><PlusIcon />{words.add}</button>}
      </div>
    </div>
  );
}

function TeamDetail({ asked, team, page = false, close, onAgent }: { asked?: Asked; team: Team | null; page?: boolean; close: () => void; onAgent: (name: string | 'new') => void }) {
  const roots = useSessions((s) => s.roots);
  const defaults = useSessions((s) => s.preferences);
  const sessions = useSessions((s) => s.sessions);
  const directories = useSessions((s) => s.directories);
  const serverError = useSessions((s) => s.teamError);
  const runs = useSessions((s) => s.teams.runs);
  const accounts = useSessions((s) => s.accounts);
  const { saveTeam, deleteTeam, launchTeam, describeTeam, send } = useSessions.getState();
  const writer = useSessions((s) => s.teamWriters[team?.id ?? '']);
  const revision = useSessions((s) => s.teamRevisions[team?.id ?? ''] ?? 0);
  const manages = useCan('saveTeam'), launches = useCan('launchTeam');
  const words = t.teams;
  const [draft, setDraft] = useState<TeamInput>(() => (team ? inputOfTeam(team) : newTeamInput(defaultFolder(roots, defaults.defaultFolder), defaults.model, defaults.permissionMode)));
  const [problem, setProblem] = useState<string | null>(null);
  const [open, setOpen] = useState<string | null>(null);
  const [confirmRemove, setConfirmRemove] = useState(asked === 'remove');
  const [description, setDescription] = useState('');
  const [task, setTask] = useState('');
  const [view, setView] = useState<'flow' | 'runs' | 'settings'>('flow');
  const [side, setSide] = useState<'settings' | 'runs'>('settings');
  const [launching, setLaunching] = useState(asked === 'launch');
  const [launchAccount, setLaunchAccount] = useState<string | null>(null);
  const launchBox = useRef<HTMLDivElement>(null);
  useDismiss(launching, launchBox, () => setLaunching(false));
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
  const { status, start } = useAutosave(draft, (input) => (team ? sendTeam(input) : null));
  const shownRevision = useRef(revision);
  useEffect(() => {
    if (!team || shownRevision.current === revision) return;
    shownRevision.current = revision;
    const next = inputOfTeam(team);
    start(next);
    history.change(next);
  }, [team, revision, start, history]);
  const justSaved = useJustSaved(status.state);
  const create = () => setProblem(sendTeam(draft));
  const describe = () => {
    const text = description.trim();
    if (!text) return;
    const options = { cwd: draft.cwd || defaultFolder(roots, defaults.defaultFolder), text: words.describe.prompt(text, team?.id ?? null), permissionMode: defaults.permissionMode, ...(defaults.model ? { model: defaults.model } : {}) };
    if (describeTeam(team?.id ?? '', text, options)) setDescription('');
  };
  const launch = () => {
    if (!team) return;
    launchTeam(team.id, task, launchAccount ?? draft.account ?? '');
    setTask('');
    setLaunchAccount(null);
    setLaunching(false);
  };
  const duplicate = () => {
    const parsed = parseTeamInput({ ...draft, name: words.pipes.copyName(draft.name).slice(0, 60) });
    if ('input' in parsed) saveTeam(null, parsed.input);
  };
  const pipelineAccount = accounts.find((each) => (each.id || 'main') === (draft.account || '')) ;
  const perAgent = draft.members.some((member) => member.account && member.account !== (draft.account ?? ''));
  const accountChip = accounts.length < 2 ? null : perAgent ? words.pipes.accountsPerAgent : pipelineAccount ? words.pipes.account(accountName(pipelineAccount)) : words.pipes.accountDefault;
  const shownError = problem ?? (serverError ? (Object.hasOwn(words.errors, serverError) ? words.errors[serverError as TeamError] : serverError) : null);

  const views = team ? (['flow', 'runs', 'settings'] as const) : (['flow', 'settings'] as const);
  const settings = manages && (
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
        <SpawnedRow value={draft.spawned ?? UNSET_SPAWNED} onChange={(spawned) => change({ ...draft, spawned })} />
      </div>
    </section>
  );
  const describer = manages && <DescribeField value={description} writer={writer} onChange={setDescription} onSend={describe} />;
  return (
    <div className="cp-pipes__detail" data-view={view}>
      <header className="cp-pipes__head">
        {page && <button type="button" className="cp-icon-button cp-pipes__back" aria-label={t.settings.close} title={t.settings.close} onClick={close}><ChevronLeftIcon /></button>}
        <h2>{draft.name.trim() || words.newTeam}</h2>
        {accountChip && <span className="cp-pipes__meta" title={words.account}>{accountChip}</span>}
        {draft.cwd && <span className="cp-pipes__meta" title={draft.cwd}>{homeRelative(draft.cwd)}</span>}
        <span className="cp-pipes__grow" />
        {team && manages && (status.state !== 'saved' || justSaved) && <SaveNote status={status} />}
        <div className="cp-segmented cp-pipes__switch-view" role="group" aria-label={words.title}>
          {views.map((each) => <button key={each} type="button" aria-pressed={view === each} onClick={() => setView(each)}>{words.pipes.views[each]}</button>)}
        </div>
        {team && manages && <PipelineMenu onDuplicate={duplicate} onRemove={() => setConfirmRemove(true)} />}
        {team && launches && (
          <div className="cp-pipes__launch" ref={launchBox}>
            <button type="button" className="cp-button" data-variant="primary" aria-expanded={launching} onClick={() => setLaunching(!launching)}><PlayIcon />{words.pipes.launch}</button>
            {launching && (
              <div className="cp-pipes__launch-box cp-popup" role="dialog" aria-label={words.launchTitle}>
                <textarea autoFocus rows={3} value={task} placeholder={words.taskPlaceholder} aria-label={words.launchTitle}
                  onKeyDown={(e) => { if (e.key === 'Enter' && !e.shiftKey && !e.nativeEvent.isComposing) { e.preventDefault(); launch(); } if (e.key === 'Escape') setLaunching(false); }} onChange={(e) => setTask(e.target.value)} />
                {accounts.length > 1 && <AccountSelect value={launchAccount ?? draft.account ?? ''} label={words.launchAccount} onChange={setLaunchAccount} />}
                <button type="button" className="cp-button" data-variant="primary" onClick={launch}><PlayIcon />{words.launch}</button>
              </div>
            )}
          </div>
        )}
        {!page && <button type="button" className="cp-icon-button cp-own-close" aria-label={t.settings.close} title={t.settings.close} onClick={close}><CloseIcon /></button>}
      </header>
      {shownError && (
        <div className="cp-pipes__alerts">
          <p className="cp-trigger__error" role="alert">{shownError}</p>
        </div>
      )}
      {team && confirmRemove && (
        <Modal title={words.removeQuestion(draft.name.trim() || words.newTeam)} onClose={() => setConfirmRemove(false)}>
          <p className="cp-muted">{launchers > 0 ? words.removePauses(launchers) : words.removeText}</p>
          <div className="cp-form__actions">
            <button type="button" className="cp-button" onClick={() => setConfirmRemove(false)}>{words.cancel}</button>
            <button type="button" className="cp-button" data-variant="danger" data-autofocus onClick={() => deleteTeam(team.id)}><RemoveIcon />{words.confirmRemove}</button>
          </div>
        </Modal>
      )}
      {view === 'flow' && <TeamFlow draft={draft} change={change} history={history} face={face} manages={manages} open={open} setOpen={setOpen} onAgent={onAgent} prompt={describer} side={(
        <aside className="cp-flow__inspector cp-pipes__panel" aria-label={draft.name.trim() || words.newTeam}>
          {team && (
            <header>
              <div className="cp-segmented cp-pipes__views" role="group" aria-label={words.title}>
                {(['settings', 'runs'] as const).map((each) => <button key={each} type="button" aria-pressed={side === each} onClick={() => setSide(each)}>{words.pipes.views[each]}</button>)}
              </div>
            </header>
          )}
          <div className="cp-pipes__panel-body">
            {side === 'settings' && settings}
            {side === 'runs' && team && <TeamRuns runs={runs.filter((run) => run.teamId === team.id)} />}
          </div>
        </aside>
      )} />}
      {view !== 'flow' && (
        <div className="cp-prefs__content cp-teams__content">
          {view === 'settings' && describer}
          {view === 'settings' && settings}
          {view === 'runs' && team && <TeamRuns runs={runs.filter((run) => run.teamId === team.id)} />}
        </div>
      )}
      {!team && manages && (
        <footer className="cp-teams__foot">
          <div className="cp-teams__foot-row">
            <span className="cp-teams__hint" />
            <button type="button" className="cp-button" data-variant="quiet" onClick={close}>{words.cancel}</button>
            <button type="button" className="cp-button" data-variant="primary" onClick={create}>{words.create}</button>
          </div>
        </footer>
      )}
    </div>
  );
}

function DescribeField({ value, writer, onChange, onSend }: { value: string; writer?: TeamWriter; onChange: (value: string) => void; onSend: () => void }) {
  const session = useSessions((s) => (writer?.sessionId ? s.sessions[writer.sessionId] : undefined));
  const { show, openTeams } = useSessions.getState();
  const words = t.teams.describe;
  const writing = isWriting(writer);
  const asking = writing && session?.state === 'perm';
  const busy = writing && !asking;
  const follow = () => { if (session) { openTeams(false); show(session.id); } };
  const answered = !writing && !value && session && (writer?.step === 'unchanged' || writer?.step === 'failed');
  return (
    <div className="cp-teams__describe" data-busy={busy || undefined} aria-busy={busy || undefined}>
      <SparklesIcon />
      <input value={writing ? writer?.request ?? '' : value} readOnly={writing} placeholder={words.title} aria-label={words.title}
        onChange={(e) => onChange(e.target.value)} onKeyDown={(e) => { if (e.key === 'Enter' && !e.nativeEvent.isComposing && !writing) { e.preventDefault(); onSend(); } }} />
      {busy && <span className="cp-sr-only" role="status">{words.busy}</span>}
      {busy && <button type="button" className="cp-icon-button cp-describe__busy" aria-label={words.follow} title={words.follow} disabled={!session} onClick={follow}><StartingIcon /></button>}
      {asking && <button type="button" className="cp-button cp-describe__see" onClick={follow}>{words.asking}</button>}
      {answered && <button type="button" className="cp-button cp-describe__see" onClick={follow}>{words.see}</button>}
      {!writing && value.trim() && <button type="button" className="cp-icon-button cp-teams__send" aria-label={words.send} title={words.send} onClick={onSend}><SendUpIcon /></button>}
      {busy && <Fibre />}
    </div>
  );
}

function useJustSaved(state: SaveStatus['state']) {
  const [shown, setShown] = useState(false);
  const previous = useRef(state);
  useEffect(() => {
    const was = previous.current;
    previous.current = state;
    if (state !== 'saved' || was === 'saved') return;
    setShown(true);
    const timer = window.setTimeout(() => setShown(false), SAVED_SHOWN_MS);
    return () => window.clearTimeout(timer);
  }, [state]);
  return shown;
}

function PipelineMenu({ onDuplicate, onRemove }: { onDuplicate: () => void; onRemove: () => void }) {
  const [open, setOpen] = useState(false);
  const box = useRef<HTMLDivElement>(null), menu = useRef<HTMLDivElement>(null);
  useDismiss(open, box, () => setOpen(false));
  useMenuBelow(open, box, menu);
  const words = t.teams;
  const more = t.session.detail.more;
  const pick = (action: () => void) => () => { setOpen(false); action(); };
  return (
    <div className="cp-detail__more" ref={box}>
      <Tooltip text={more}>
        <button type="button" className="cp-icon-button" aria-expanded={open} aria-haspopup="menu" aria-label={more} onClick={() => setOpen(!open)}><MoreIcon /></button>
      </Tooltip>
      {open && (
        <div ref={menu} className="cp-detail__menu" popover="manual" role="menu" aria-label={more}>
          <button type="button" role="menuitem" onClick={pick(onDuplicate)}><DuplicateIcon />{words.pipes.duplicate}</button>
          <button type="button" role="menuitem" data-variant="danger" onClick={pick(onRemove)}><RemoveIcon />{words.remove}</button>
        </div>
      )}
    </div>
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
      {shown.length
        ? <ul className="cp-prefs__card cp-trigger__runs">{shown.map((run) => <TeamRunRow key={run.id} run={run} reopenable />)}</ul>
        : <EmptyState icon={<PlayIcon />} title={t.common.empty.pipelineRuns.title} text={t.common.empty.pipelineRuns.text} />}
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
  const waiting = !finished && !run.error && status === 'asking' ? run.members.find((member) => member.step === 'ready' || member.step === 'blocked') : undefined;
  const waitingName = waiting ? waiting.name ?? waiting.memberId : '';
  const failed = status === 'failed' ? failedMember(run) : undefined;
  const lead = run.leadSessionId && sessions[run.leadSessionId] ? run.leadSessionId : null;
  return (
    <li data-outcome={run.error ? 'failed' : finished ? 'done' : status === 'failed' ? 'stuck' : status}>
      <span className="cp-trigger__run-text">
        {(finished || run.error || status !== 'working') && <span className="cp-teams__run-head">
          {finished || run.error ? <span className="cp-teams__state" data-state={run.error ? 'failed' : 'done'}>{run.error ? <span className="cp-teams__dot" data-state="failed" aria-hidden="true" /> : <CheckIcon />}{outcome}</span> : <StatePill status={status} label={failed ? words.waitsFailed(failed.name ?? failed.memberId) : undefined} />}
          {waiting && <span className="cp-teams__run-who" data-step={waiting.step}>{waiting.step === 'ready' ? words.waitsGo(waitingName) : words.waitsBlocked(waitingName)}</span>}
        </span>}
        <span className="cp-trigger__outcome">{task || words.noTask}</span>
        {!finished && !run.error && run.members.length > 0 && (
          <span className="cp-teams__run-steps" aria-hidden="true">
            {run.members.map((member) => <span key={member.memberId} data-step={member.step} />)}
          </span>
        )}
        <span className="cp-trigger__run-meta">{[finished || run.error ? formatAgo(now - run.at) : words.progress(done, run.members.length, formatAgo(now - run.at)), run.error ?? ''].filter(Boolean).join(' · ')}</span>
      </span>
      <span className="cp-teams__run-actions">
        {!run.ended && !finished && <HaltButton run={run} iconOnly />}
        {!run.ended && stops && <Tooltip text={words.close}><button type="button" className="cp-icon-button" aria-label={words.close} onClick={() => stopTeamRun(run.id)}><CheckIcon /></button></Tooltip>}
        {run.ended && !run.error && reopenable && reopens && <button type="button" className="cp-button" data-size="small" onClick={() => reopenTeamRun(run.id)}><ResetIcon />{words.reopen}</button>}
        {lead && <button type="button" className="cp-button" data-size="small" data-variant={waiting ? 'primary' : undefined} onClick={() => { openTeams(false); show(lead); }}><MessageIcon />{waiting ? words.answer : words.conversation}</button>}
      </span>
    </li>
  );
}
