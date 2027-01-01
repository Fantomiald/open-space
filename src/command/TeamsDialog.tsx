import { useEffect, useMemo, useRef, useState } from 'react';
import { AgentAsk, AgentPage, AgentTiles } from './AgentsView.tsx';
import type { Agent } from '../../shared/agents.ts';
import type { ModIcon } from '../../shared/mods.ts';
import { PERMISSION_MODES } from '../../shared/protocol.ts';
import { defaultFolder } from '../../shared/folders.ts';
import type { PipelineTemplate } from '../../shared/pipeline-templates.ts';
import { inputOfTeam, LEAD, MAX_MEMBERS, parseTeamInput, placesTaken, type Team, type TeamError, type TeamInput, type TeamRun } from '../../shared/teams.ts';
import { t } from '../i18n/index.ts';
import { homeRelative } from '../lib/format.ts';
import { useMedia } from '../lib/media.ts';
import { modeLabel } from '../state/labels.ts';
import { useSessions } from '../state/sessions.ts';
import { folderChoices } from '../state/triggers.ts';
import { newTeamInput } from '../state/teams.ts';
import { planOf, stepsOf } from '../state/team-live.ts';
import { teamOfTemplate } from '../state/team-templates.ts';
import { usualModel } from '../state/usual-agent.ts';
import { useDismiss } from './useDismiss.ts';
import { blankAgent, freeAgentName } from '../state/agents.ts';
import { useTeamFace } from './SessionFace.tsx';
import { FolderPicker } from './FolderPicker.tsx';
import { ContextMenu, useContextMenu } from './ContextMenu.tsx';
import { FiledSections, NewSectionButton, useFiling, useSectionMenu } from './FiledSections.tsx';
import { MenuItems, type MenuItem } from './MenuItems.tsx';
import { AccountMenu } from './Accounts.tsx';
import { SpawnedRow } from './SpawnedRow.tsx';
import { UNSET_SPAWNED } from '../../shared/triggers.ts';
import { TeamFlow } from './TeamFlow.tsx';
import { DescribeField } from './DescribeField.tsx';
import { CreateButton } from './Group.tsx';
import { LiveFlow } from './LiveFlow.tsx';
import { PipelineRuns, RunSearch, RunView } from './PipelineRuns.tsx';
import { Examples, PanelHead, PanelPart, PanelTitle, Place } from './Place.tsx';
import { Segmented } from './Segmented.tsx';
import { BackIcon, ChevronRightIcon, DuplicateIcon, MOD_ICONS, MoreIcon, PlayIcon, RemoveIcon, SearchIcon, TuneIcon, PipelineIcon } from './Icons.tsx';
import { Tooltip } from '../design/Tooltip.tsx';
import { useMenuBelow } from './useMenuBelow.ts';
import { Modal } from './Modal.tsx';
import { SaveNote } from './SaveNote.tsx';
import { useAutosave, type SaveStatus } from './useAutosave.ts';
import { useCan } from './useCan.ts';
import { useUndo } from './useUndo.ts';

const SAVED_SHOWN_MS = 1600;

type View = 'missions' | 'runs' | 'agents';
type Asked = 'launch' | 'remove';
/** `from`: the template a new one starts from. `at`: each visit starts afresh. */
interface Opened { id: string | 'new'; at: number; asked?: Asked; from?: PipelineTemplate; runs?: boolean }

export function TeamsPage() {
  const teams = useSessions((s) => s.teams.teams);
  const agents = useSessions((s) => s.agents);
  const wanted = useSessions((s) => s.teamId);
  const launch = useSessions((s) => s.teamAsk);
  const runs = useSessions((s) => s.teams.runs);
  const writing = useSessions((s) => s.teamWriters[''] !== undefined);
  const [watched, setWatched] = useState<string | null>(null);
  const launched = useRef<{ team: string; before: ReadonlySet<string> } | null>(null);
  const [view, setView] = useState<View>('missions');
  const [opened, setOpened] = useState<Opened | null>(() => (wanted ? { id: wanted, at: 0 } : null));
  const [agent, setAgent] = useState<{ id: string; fresh: Agent | null; proposed?: boolean; at: number } | null>(null);
  const written = useSessions((s) => s.agentDraft);
  const drafting = opened?.id === 'new';
  const open = (id: string, more: Partial<Opened> = {}) => { setWatched(null); setOpened({ id, at: Date.now(), ...more }); };
  useEffect(() => {
    if (!launch) return;
    setWatched(null);
    setOpened({ id: launch.id, at: launch.at, asked: 'launch' });
    useSessions.setState({ teamAsk: null });
  }, [launch]);

  const known = useRef(new Set(teams.map((each) => each.id)));
  useEffect(() => {
    const added = teams.find((each) => !known.current.has(each.id));
    known.current = new Set(teams.map((each) => each.id));
    setOpened((current) => {
      if (added && (current?.id === 'new' || (!current && writing))) return { id: added.id, at: Date.now() };
      return current && current.id !== 'new' && !teams.some((each) => each.id === current.id) ? null : current;
    });
  }, [teams, writing]);

  useEffect(() => {
    const asked = launched.current;
    const run = asked && runs.find((each) => each.teamId === asked.team && !asked.before.has(each.id));
    if (!run) return;
    launched.current = null;
    setOpened({ id: run.teamId, at: Date.now(), runs: true });
    setWatched(run.id);
  }, [runs]);

  const showAgent = (id: string | null, fresh: Agent | null = null) => { setOpened(null); setView('agents'); setAgent(id ? { id, fresh, at: Date.now() } : null); };
  const propose = (made: Agent) => { setOpened(null); setWatched(null); setView('agents'); setAgent({ id: made.id, fresh: made, proposed: true, at: Date.now() }); };
  useEffect(() => {
    if (!written || drafting) return;
    useSessions.setState({ agentDraft: null });
    setOpened(null);
    setWatched(null);
    setView('agents');
    setAgent({ id: written.id, fresh: written, proposed: true, at: Date.now() });
  }, [written, drafting]);
  const pickAgent = (id: string | 'new') => {
    if (id !== 'new') { showAgent(id); return; }
    const made = blankAgent(freeAgentName(agents, t.teams.agents.newName));
    if (useSessions.getState().saveAgent(made)) showAgent(made.id, made);
  };
  const run = runs.find((each) => each.id === watched);
  if (run) return <RunView key={run.id} run={run} onBack={() => setWatched(null)} />;
  const team = opened && opened.id !== 'new' ? teams.find((each) => each.id === opened.id) ?? null : null;
  if (opened && (team || opened.id === 'new')) return <TeamDetail key={`${opened.id}:${opened.at}`} asked={opened.asked} from={opened.from} onRuns={opened.runs} team={team} onRun={(each) => { setOpened({ id: opened.id, at: Date.now(), runs: true }); setWatched(each.id); }} onLaunch={(id) => { launched.current = { team: id, before: new Set(runs.map((each) => each.id)) }; }} close={() => setOpened(null)} onAgent={pickAgent} />;
  const shownAgent = agent && (agents.some((each) => each.id === agent.id) || agent.fresh) ? agent : null;
  return view === 'agents'
    ? <PipelinesPlace view={view} onView={setView} onNew={() => pickAgent('new')} onAgent={(id) => showAgent(id)} onPropose={propose} onClosePanel={() => setAgent(null)}
        panel={shownAgent && <AgentPage key={`${shownAgent.id}:${shownAgent.at}`} id={shownAgent.id} fresh={shownAgent.fresh} proposed={shownAgent.proposed} onPick={(id, fresh) => showAgent(id, fresh ?? null)} onMission={open} close={() => setAgent(null)} />} />
    : <PipelinesPlace view={view} onView={setView} onNew={() => open('new')} onOpen={open} onRun={(each) => setWatched(each.id)} />;
}

/** The page itself: what is asked for, the pipelines or the agents, and what to start from. */
function PipelinesPlace({ view, panel, onView, onNew, onOpen, onRun, onAgent, onPropose, onClosePanel }: { view: View; panel?: React.ReactNode; onView: (view: View) => void; onNew: () => void; onOpen?: (id: string, more?: Partial<Opened>) => void; onRun?: (run: TeamRun) => void; onAgent?: (id: string) => void; onPropose?: (agent: Agent) => void; onClosePanel?: () => void }) {
  const manages = useCan('saveTeam');
  const teams = useSessions((s) => s.teams.teams);
  const runs = useSessions((s) => s.teams.runs);
  const writer = useSessions((s) => s.teamWriters['']);
  const [request, setRequest] = useState('');
  const [query, setQuery] = useState('');
  const [runQuery, setRunQuery] = useState('');
  const describe = useDescribe();
  const words = t.teams, page = words.page;
  const wanted = query.trim().toLowerCase();
  const shown = useMemo(() => teams.filter((team) => (!wanted || `${team.name} ${team.note} ${team.members.map((member) => member.name).join(' ')}`.toLowerCase().includes(wanted))), [teams, wanted]);
  const filing = useFiling('pipelines', shown);
  const agents = useSessions((s) => s.agents);
  const shownAgents = useMemo(() => [...agents].sort((a, b) => Number(a.preset) - Number(b.preset)).filter((agent) => !wanted || `${agent.name} ${agent.role}`.toLowerCase().includes(wanted)), [agents, wanted]);
  const agentFiling = useFiling('agents', shownAgents);
  const sectionMenu = useSectionMenu(filing, words.title);
  const pipelines = view === 'missions';
  const picks = pipelines || (view === 'runs' && !runs.length);
  return (
    <Place title={words.title} note={words.pageNote} panel={panel} onClosePanel={onClosePanel ?? (() => {})}
      action={manages && <CreateButton label={view === 'agents' ? words.agents.add : words.add} onClick={onNew} />}>
      {manages && pipelines && (
        <>
          <div className="cp-wish"><DescribeField value={request} writer={writer} words={{ ...words.describe, title: words.describe.make }} onChange={setRequest} onSend={() => { if (describe(null, request)) setRequest(''); }} /></div>
          <Examples all={words.describe.examples} onPick={setRequest} />
        </>
      )}
      {manages && view === 'agents' && <AgentAsk />}
      <div className="cp-pipes__bar">
        <Segmented label={words.title} value={view} onChange={onView} items={(['missions', 'runs', 'agents'] as const).map((key) => ({ key, label: words.views[key] }))} />
        {view === 'runs' && runs.length > 0 && <RunSearch value={runQuery} onChange={setRunQuery} />}
        {view !== 'runs' && <label className="cp-search-field"><SearchIcon /><input type="search" value={query} placeholder={pipelines ? page.search : page.searchAgents} aria-label={pipelines ? page.search : page.searchAgents} onChange={(e) => setQuery(e.target.value)} /></label>}
        {view === 'agents' && !wanted && <NewSectionButton filing={agentFiling} />}
        {pipelines && teams.length > 0 && !wanted && <NewSectionButton filing={filing} />}
      </div>
      {view === 'runs' && onRun && runs.length > 0 && <PipelineRuns runs={runs} query={runQuery} named onOpen={onRun} />}
      {view === 'runs' && !runs.length && <p className="cp-pipes__first">{page.runs.none}</p>}
      {view === 'agents' && <AgentTiles filing={agentFiling} wanted={wanted} onPick={(id) => onAgent?.(id)} onPropose={manages ? onPropose : undefined} />}
      {picks && onOpen && teams.length > 0 && (
        <nav className="cp-pipes__all" aria-label={words.title} {...sectionMenu.area}>
          {shown.length > 0
            ? <FiledSections filing={filing} name={words.title} role="group" face={() => <PipelineIcon />}>{(team) => <PipelineCard team={team} filing={filing.menuOf(team.id)} onOpen={(asked) => onOpen(team.id, { asked: asked ?? (view === 'runs' ? 'launch' : undefined) })} />}</FiledSections>
            : <p className="cp-prefs__empty">{page.noneFound}</p>}
          {sectionMenu.node}
        </nav>
      )}
      {picks && !manages && !teams.length && <p className="cp-prefs__empty">{words.noneIntro}</p>}
      {picks && onOpen && manages && !wanted && <Templates onPick={(from) => onOpen('new', { from })} />}
    </Place>
  );
}

/** Asks an agent to make a pipeline, or to change one: the one the user works with, on its own model. */
function useDescribe() {
  return (team: { id: string; cwd: string } | null, request: string) => {
    const s = useSessions.getState(), text = request.trim(), model = usualModel(s);
    if (!text) return false;
    return s.describeTeam(team?.id ?? '', text, { cwd: team?.cwd || defaultFolder(s.roots, s.preferences.defaultFolder), text: t.teams.describe.prompt(text, team?.id ?? null), permissionMode: s.preferences.permissionMode, ...(model ? { model } : {}) });
  };
}

function duplicateTeam(input: TeamInput) {
  const parsed = parseTeamInput({ ...input, name: t.teams.pipes.copyName(input.name).slice(0, 60) });
  if ('input' in parsed) useSessions.getState().saveTeam(null, parsed.input);
}

/** A pipeline as it is: who works after whom. */
function PipelineCard({ team, filing, onOpen }: { team: Team; filing: readonly MenuItem[]; onOpen: (asked?: Asked) => void }) {
  const { menu, close, openAt, triggers } = useContextMenu<string>();
  const manages = useCan('saveTeam'), launches = useCan('launchTeam');
  const agents = useSessions((s) => s.agents);
  const words = t.teams;
  const plan = useMemo(() => planOf(team, agents), [team, agents]);
  const count = words.list.agents(team.members.filter((member) => !member.script).length);
  return (
    <article className="cp-pipe-card" {...triggers('row')}>
      {menu && (
        <ContextMenu key={menu.id} menu={menu} label={team.name} onClose={close}>
          <MenuItems close={close} items={[
            ...(launches ? [{ label: words.pipes.launch, icon: <PlayIcon />, run: () => onOpen('launch') }] : []),
            ...(manages ? [{ label: words.pipes.duplicate, icon: <DuplicateIcon />, run: () => duplicateTeam(inputOfTeam(team)) }] : []),
            ...filing,
            ...(manages ? [{ label: words.remove, icon: <RemoveIcon />, run: () => onOpen('remove'), danger: true }] : []),
          ]} />
        </ContextMenu>
      )}
      <div className="cp-pipe-card__flow" aria-hidden="true"><LiveFlow plan={plan} size="mini" /></div>
      <div className="cp-pipe-card__about">
        <span><strong>{team.name}</strong>{team.note && <small>{team.note}</small>}</span>
        <small>{count}</small>
      </div>
      <button type="button" className="cp-pipe-card__open" aria-label={[team.name, team.note, count].filter(Boolean).join(', ')} onClick={() => onOpen()} />
      {(manages || launches) && <button type="button" className="cp-icon-button cp-pipe-card__more" aria-label={t.session.detail.more} title={t.session.detail.more} aria-haspopup="menu" onClick={(event) => openAt('row', event)}><MoreIcon /></button>}
    </article>
  );
}

const TEMPLATE_ICONS: Record<string, ModIcon> = { ticket: 'ticket', bugs: 'bug', mockup: 'palette', migration: 'layers', security: 'shield', release: 'rocket', translation: 'globe', research: 'compass' };

/** Whole pipelines to start from: pressed, one is a draft on its canvas. */
function Templates({ onPick }: { onPick: (template: PipelineTemplate) => void }) {
  const words = t.teams;
  const plans = useMemo(() => new Map(words.templates.map((template) => [template.id, planOf(teamOfTemplate(template, words.templateSteps, words.lead, { cwd: '', permissionMode: 'auto' }), [])])), [words]);
  const [category, setCategory] = useState('all');
  const categories = words.page.categories;
  return (
    <section className="cp-pipes__start" aria-label={words.page.start}>
      <header><h3>{words.page.start}</h3><Segmented label={words.page.start} value={category} onChange={setCategory} items={Object.entries(categories).map(([key, label]) => ({ key, label }))} /></header>
      <div className="cp-pipes__templates">
        {words.templates.filter((each) => category === 'all' || each.category === category).map((template) => {
          const steps = words.templateSteps.filter((step) => step.template === template.id);
          const Icon = MOD_ICONS[TEMPLATE_ICONS[template.id]];
          return (
            <article key={template.id} className="cp-pipe-card">
              <div className="cp-pipe-card__flow" aria-hidden="true"><LiveFlow plan={plans.get(template.id)!} size="mini" /></div>
              <div className="cp-pipes__template">
                <span className="cp-pipes__template-name"><i><Icon /></i><strong>{template.name}</strong><small>{[words.list.agents(steps.length), template.needs && words.page.needs(template.needs)].filter(Boolean).join(', ')}</small></span>
                <span className="cp-pipes__template-about">{template.about}</span>
              </div>
              <button type="button" className="cp-pipe-card__open" aria-label={`${template.name}, ${template.about}`} onClick={() => onPick(template)} />
            </article>
          );
        })}
      </div>
    </section>
  );
}

function firstDraft(from: PipelineTemplate | undefined): TeamInput {
  const s = useSessions.getState();
  const cwd = defaultFolder(s.roots, s.preferences.defaultFolder), permissionMode = s.preferences.permissionMode;
  return from ? teamOfTemplate(from, t.teams.templateSteps, t.teams.lead, { cwd, permissionMode }) : newTeamInput(cwd, permissionMode);
}

/** One pipeline over the whole page: its diagram, alive while it runs, or its runs; its settings slide beside. */
function TeamDetail({ asked, from, onRuns = false, team, onRun, onLaunch, close, onAgent }: { asked?: Asked; from?: PipelineTemplate; onRuns?: boolean; team: Team | null; onRun: (run: TeamRun) => void; onLaunch: (id: string) => void; close: () => void; onAgent: (name: string | 'new') => void }) {
  const roots = useSessions((s) => s.roots);
  const sessions = useSessions((s) => s.sessions);
  const directories = useSessions((s) => s.directories);
  const serverError = useSessions((s) => s.teamError);
  const agents = useSessions((s) => s.agents);
  const runs = useSessions((s) => s.teams.runs);
  const accounts = useSessions((s) => s.accounts);
  const { saveTeam, deleteTeam, launchTeam, send } = useSessions.getState();
  const writer = useSessions((s) => s.teamWriters[team?.id ?? '']);
  const revision = useSessions((s) => s.teamRevisions[team?.id ?? ''] ?? 0);
  const manages = useCan('saveTeam'), launches = useCan('launchTeam');
  const describeTeam = useDescribe();
  const words = t.teams;
  const [draft, setDraft] = useState<TeamInput>(() => (team ? inputOfTeam(team) : firstDraft(from)));
  const [problem, setProblem] = useState<string | null>(null);
  const [open, setOpen] = useState<string | null>(null);
  const [confirmRemove, setConfirmRemove] = useState(asked === 'remove');
  const [description, setDescription] = useState('');
  const [task, setTask] = useState('');
  const [runQuery, setRunQuery] = useState('');
  const [view, setView] = useState<'flow' | 'runs'>(onRuns ? 'runs' : 'flow');
  const roomy = useMedia('(min-width: 60.01rem)');
  const [settingsOpen, setSettingsOpen] = useState(false);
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
    if (placesTaken(next.members) > MAX_MEMBERS && placesTaken(next.members) > placesTaken(draft.members)) { setProblem(words.errors.tooMany); return; }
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
  const describe = () => { if (describeTeam({ id: team?.id ?? '', cwd: draft.cwd }, description)) setDescription(''); };
  const launch = () => {
    if (!team) return;
    onLaunch(team.id);
    if (!launchTeam(team.id, task, launchAccount ?? draft.account ?? '', true)) return;
    setTask('');
    setLaunchAccount(null);
    setLaunching(false);
  };
  const openSettings = (next: boolean) => { if (next) { setOpen(null); setView('flow'); } setSettingsOpen(next); };
  const openStep = (id: string | null) => { if (id) setSettingsOpen(false); setOpen(id); };
  const shownError = problem ?? (serverError ? (Object.hasOwn(words.errors, serverError) ? words.errors[serverError as TeamError] : serverError) : null);
  const own = team ? runs.filter((run) => run.teamId === team.id) : [];
  const settings = (
    <aside className="cp-slide cp-pipe__panel" data-narrow="true" data-over={!roomy || undefined} aria-label={words.settings}>
      {!roomy && <PanelHead onClose={() => setSettingsOpen(false)} />}
      <PanelTitle name={team ? words.settings : words.newTeam} note={team ? undefined : words.page.draft} />
      <div className="cp-slide__body">
        <PanelPart title={words.name}><input value={draft.name} maxLength={60} placeholder={words.namePlaceholder} aria-label={words.name} onChange={(e) => change({ ...draft, name: e.target.value })} /></PanelPart>
        <PanelPart title={words.note}><input value={draft.note} maxLength={120} placeholder={words.notePlaceholder} aria-label={words.note} onChange={(e) => change({ ...draft, note: e.target.value })} /></PanelPart>
        <PanelPart title={words.page.agents}>
          <ul className="cp-block cp-pipe__agents">
            {[{ id: LEAD, name: draft.lead.name || words.leadName, job: words.flow.lead, agent: undefined }, ...stepsOf(draft.members).flat()].map((each) => (
              <li key={each.id}><button type="button" onClick={() => openStep(each.id)}>{face(each.name, each.agent)}<span><strong>{each.name}</strong><small>{agents.find((agent) => agent.id === each.agent)?.role || each.job}</small></span><ChevronRightIcon /></button></li>
            ))}
          </ul>
        </PanelPart>
        <PanelPart title={words.folder}><FolderPicker field directories={folders} value={draft.cwd} placeholder={homeRelative(roots[0] ?? '')} onChange={(cwd) => change({ ...draft, cwd })} /></PanelPart>
        <PanelPart title={words.mode}>
          <select value={draft.permissionMode} aria-label={words.mode} onChange={(e) => change({ ...draft, permissionMode: e.target.value as TeamInput['permissionMode'] })}>
            {PERMISSION_MODES.map((mode) => <option key={mode} value={mode}>{modeLabel(mode, 'short')}</option>)}
          </select>
          <p className="cp-pipe__hint">{words.modeHint}</p>
        </PanelPart>
        {accounts.length > 1 && (
          <PanelPart title={words.account}><AccountSelect field value={draft.account ?? ''} label={words.account} onChange={(account) => change({ ...draft, account })} /><p className="cp-pipe__hint">{words.accountHint}</p></PanelPart>
        )}
        <div className="cp-pipe__spawned"><SpawnedRow value={draft.spawned ?? UNSET_SPAWNED} onChange={(spawned) => change({ ...draft, spawned })} /></div>
      </div>
    </aside>
  );
  const name = draft.name.trim() || words.newTeam;
  return (
    <section className="cp-pipe" aria-label={name} data-view={view}>
      <header className="cp-pipe__head">
        <button type="button" className="cp-icon-button" aria-label={words.page.back} title={words.page.back} onClick={close}><BackIcon /></button>
        <h2 title={name}>{name}</h2>
        {team && <Segmented className="cp-pipe__views" label={name} value={view} onChange={setView} items={(['flow', 'runs'] as const).map((key) => ({ key, label: words.page.views[key] }))} />}
        <span className="cp-pipe__grow" />
        {team && manages && (status.state !== 'saved' || justSaved) && <SaveNote status={status} />}
        {manages && !roomy && <button type="button" className="cp-icon-button" aria-label={words.settings} title={words.settings} aria-pressed={settingsOpen} onClick={() => openSettings(!settingsOpen)}><TuneIcon /></button>}
        {team && manages && <PipelineMenu onDuplicate={() => duplicateTeam(draft)} onRemove={() => setConfirmRemove(true)} />}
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
        {!team && <button type="button" className="cp-button" data-variant="quiet" onClick={close}>{words.cancel}</button>}
        {!team && manages && <button type="button" className="cp-button" data-variant="primary" onClick={create}>{words.create}</button>}
      </header>
      {shownError && <p className="cp-trigger__error cp-pipe__alert" role="alert">{shownError}</p>}
      {team && confirmRemove && (
        <Modal look="question" title={words.removeQuestion(name)} onClose={() => setConfirmRemove(false)}>
          <p className="cp-muted">{launchers > 0 ? words.removePauses(launchers) : words.removeText}</p>
          <div className="cp-form__actions">
            <button type="button" className="cp-button" onClick={() => setConfirmRemove(false)}>{words.cancel}</button>
            <button type="button" className="cp-button" data-variant="destroy" data-autofocus onClick={() => deleteTeam(team.id)}>{words.confirmRemove}</button>
          </div>
        </Modal>
      )}
      {view === 'flow' && (
        <TeamFlow draft={draft} change={change} history={history} face={face} manages={manages} open={open} setOpen={openStep} onAgent={onAgent} onGround={roomy ? undefined : () => setSettingsOpen(false)}
          prompt={manages && <DescribeField value={description} writer={writer} words={team ? words.describe : { ...words.describe, title: words.describe.make }} onChange={setDescription} onSend={describe} />} side={manages && (roomy || settingsOpen) ? settings : undefined} />
      )}
      {view === 'runs' && team && <div className="cp-sheet__scroll"><div className="cp-shell__column cp-pipe__runs"><RunSearch value={runQuery} onChange={setRunQuery} /><PipelineRuns runs={own} query={runQuery} onOpen={onRun} /></div></div>}
    </section>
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
