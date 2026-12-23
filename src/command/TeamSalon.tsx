import { type ReactNode, use, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import type { LoggedEvent, SessionInfo } from '../../shared/protocol.ts';
import type { LibraryAgent } from '../../shared/agents.ts';
import { asksUser, canRelaunch, canSendBack, heldByKo, koTakers, LEAD, type MemberStep, type Team, type TeamPost, type TeamRun } from '../../shared/teams.ts';
import { agentOf } from '../state/agents.ts';
import { t } from '../i18n/index.ts';
import { formatClock } from '../lib/format.ts';
import { drivesBrowser } from '../state/browser.ts';
import { buildFeed, publishedPages } from '../state/feed.ts';
import { BrowserView } from './BrowserView.tsx';
import { SimulatorView } from './SimulatorView.tsx';
import { useHasSimulator } from './useSimulator.ts';
import { GitPanel } from './GitPanel.tsx';
import { LineCounts } from './LineCounts.tsx';
import { PagesView } from './PagesView.tsx';
import { ChipLine } from './SessionTabs.tsx';
import { isRunning, stateLabel } from '../state/labels.ts';
import { attentionKind } from '../state/queue.ts';
import { useSessions } from '../state/sessions.ts';
import { addressedParts, failedMember, koTakenBy, postOutcome, runProgress, runSessions, runState, scriptEnd, scriptRuns } from '../state/teams.ts';
import { AgentMark } from './AgentMark.tsx';
import { AddMenu, AttachmentStrip } from './Attachments.tsx';
import { CommandField, type Mentionable } from './CommandField.tsx';
import { BranchIcon, DiffIcon, GlobeIcon, CheckIcon, TurnLeftIcon, ChevronDownIcon, ChevronLeftIcon, ChevronRightIcon, CloseIcon, KeyIcon, PhoneIcon, LockOpenIcon, MaximizeIcon, MessageIcon, MinimizeIcon, MoreIcon, PencilIcon, PlayIcon, PopOutIcon, PowerIcon, ResetIcon, RestIcon, SearchIcon, SendUpIcon, PersonIcon, PipelineIcon, PagesIcon } from './Icons.tsx';
import { EmptyState } from './PrefsRow.tsx';
import { Modal } from './Modal.tsx';
import { Tooltip } from '../design/Tooltip.tsx';
import { PermissionPrompt } from './PermissionPrompt.tsx';
import { SentFileView } from './Feed.tsx';
import { isVisual, ResultCard, ResultStrip } from './ResultCard.tsx';
import { resultVersions } from '../state/result-versions.ts';
import { Viewer, type Viewed } from './Viewer.tsx';
import { Prose } from './Prose.tsx';
import { QuestionPrompt } from './QuestionPrompt.tsx';
import { SecretPrompt, SecretsDialog } from './SecretPrompt.tsx';
import { FeedSearch } from './FeedSearch.tsx';
import { INTERACTIVE, WindowDragContext } from './useWindowDrag.ts';
import { SessionPin, useTeamFace } from './SessionFace.tsx';
import { HaltButton } from './TeamBar.tsx';
import { TagEditor } from './TagEditor.tsx';
import { PullRequestPill } from './PullRequestBadge.tsx';
import { openTitle, RunFlow, waitName } from './TeamFlow.tsx';
import { ScriptResult } from './ScriptFields.tsx';
import { ResizeHandle } from './ResizeHandle.tsx';
import { useRoomy, useSplitShare } from './useRoomy.ts';
import { useCan } from './useCan.ts';
import { useShortcutText } from './useShortcut.ts';
import { useDismiss } from './useDismiss.ts';
import { type Attachments, useAttachments } from './useAttachments.ts';
import { useMenuBelow } from './useMenuBelow.ts';
import { Fibre } from './Fibre.tsx';

const NO_POSTS: readonly TeamPost[] = [];
const NO_EVENTS: readonly LoggedEvent[] = [];
const SIDE_VIEWS = ['flow', 'changes', 'browser', 'simulator', 'pages'] as const;
type SideView = (typeof SIDE_VIEWS)[number];

export interface Person {
  id: string;
  name: string;
  job: string;
  step: MemberStep | 'lead';
  sessionId?: string;
  part: string;
  after?: string[];
  pause?: string;
  agent?: string;
  blocked?: string[];
  blockedAgain?: boolean;
  ko?: string;
  taken?: boolean;
  holds?: string[];
  /** a script step, with no session: its command, empty once the run's copy of it is gone */
  script?: string;
}

export function peopleOf(run: TeamRun, team: Team | undefined, agents: readonly LibraryAgent[] = []): Person[] {
  const plan = run.crew ?? team;
  return [
    { id: LEAD, name: plan?.lead.name || run.leadName || t.teams.list.lead, job: t.teams.list.lead, step: 'lead', sessionId: run.leadSessionId, part: '' },
    ...run.members.map((member) => {
      const known = plan?.members.find((each) => each.id === member.memberId);
      const frozen = known?.agent ? run.crew?.agents[known.agent] : undefined;
      const script = known?.script || member.script ? { script: known?.script?.command ?? '' } : {};
      return {
        ...script, id: member.memberId, name: known?.name || member.name || member.memberId, job: agentOf(agents, known?.agent)?.role || frozen?.role || known?.job || (known?.script ? t.teams.flow.script : ''), step: member.step, sessionId: member.sessionId, part: known?.prompt ?? '', after: known?.after ?? [], ...(known?.wait ? { pause: waitName(known.wait) } : {}),
        ...(known?.agent ? { agent: known.agent } : {}), ...(member.blocked ? { blocked: member.blocked } : {}), ...(member.blockedAgain ? { blockedAgain: true } : {}),
        ...(member.step === 'done' && member.verdict === 'ko' ? { ko: member.reason ?? '', taken: !!plan && koTakers(plan, run.members, member.memberId).length > 0, holds: plan && !koTakers(plan, run.members, member.memberId).length ? run.members.filter((other) => heldByKo(plan, run.members, other.memberId).includes(member.memberId)).map((other) => plan.members.find((each) => each.id === other.memberId)?.name ?? other.memberId) : [] } : {}),
      };
    }),
  ];
}

export function eventText(post: TeamPost, list: (ids: readonly string[]) => string, isScript: (id: string) => boolean): string {
  const words = t.teams.salon;
  const ids = post.members ?? (post.from ? [post.from] : []);
  switch (post.kind) {
    case 'unlock': return words.starts(list(ids), ids.length);
    case 'waits': return post.text ? words.waitsFor(list(ids), post.text) : words.waitsGo(list(ids));
    case 'event': return words.met(list(ids), (post.text ?? '').split('\n')[0]);
    case 'late': return words.late(list(ids), post.text ?? '');
    case 'done': return ids.length ? words.partDone(list(ids), ids.length) : words.allDone;
    case 'interrupted': return ids.every(isScript) ? words.cut(list(ids)) : words.interrupted(list(ids));
    case 'resumed': return words.resumed(list(ids));
    case 'reopened': return words.reopened;
    case 'sentBack': return words.sentBack(list(post.members ?? []), post.text ?? '');
    case 'returned': return words.returned(list(post.members ?? []));
    case 'go': return words.goWith(list(ids), post.text ?? '');
    case 'declined': return words.declined(list(ids), post.text ?? '');
    case 'blocked': return words.blocked(list(ids));
    case 'cut': return words.cut(list(ids));
    case 'halted': return words.halted;
    case 'continued': return words.continued;
    case 'ko': return words.ko(list(ids), post.text ?? '');
    case 'seat': return words.seat(list(ids), post.text ?? '');
    default: return words.failed(list(ids));
  }
}

function useSelf() {
  const self = useSessions((s) => s.crew.find((candidate) => candidate.self));
  return { name: self?.name || t.session.feed.you };
}

/** What opens from a script step, which has no session: its command and how its last run ended. */
function useScriptDialog(run: TeamRun | undefined, people: Person[]) {
  const [shown, setShown] = useState<string | null>(null);
  const person = people.find((each) => each.id === shown);
  const dialog = run && person ? <ScriptDialog run={run} person={person} onClose={() => setShown(null)} /> : null;
  return [setShown, dialog] as const;
}

function ScriptDialog({ run, person, onClose }: { run: TeamRun; person: Person; onClose: () => void }) {
  const relaunches = useCan('relaunchTeamMember');
  const member = run.members.find((each) => each.memberId === person.id);
  if (!member) return null;
  const outcome = scriptEnd(member);
  const running = scriptRuns(member);
  return (
    <Modal title={person.name} onClose={onClose}>
      <div className="cp-pipes__script">
        {person.script && <pre className="cp-pipes__command">{person.script}</pre>}
        {!outcome && <p className="cp-muted" role="status">{running ? t.teams.flow.running : t.teams.run.steps[member.step]}</p>}
        {member.error && <p className="cp-trigger__error" role="alert">{member.error}</p>}
        {outcome && <ScriptResult outcome={outcome} />}
        {relaunches && !run.ended && !run.halted && canRelaunch(member) && (
          <div className="cp-form__actions">
            <button type="button" className="cp-button" data-variant="primary" onClick={() => useSessions.getState().relaunchTeamMember(run.id, person.id)}><ResetIcon />{t.teams.salon.relaunch(person.name)}</button>
          </div>
        )}
      </div>
    </Modal>
  );
}

/** What a script step posted in the room: its output as text, with how it ended when it is its last run. */
function ScriptPost({ run, post }: { run: TeamRun; post: TeamPost }) {
  const outcome = postOutcome(run, post);
  return outcome ? <ScriptResult outcome={outcome} /> : <div className="cp-script"><pre>{post.text}</pre></div>;
}

export function TeamSalon({ sessionId, detached = false }: { sessionId: string; detached?: boolean }) {
  const session = useSessions((s) => s.sessions[sessionId]);
  const run = useSessions((s) => s.teams.runs.find((each) => each.id === session?.team?.runId));
  const team = useSessions((s) => s.teams.teams.find((each) => each.id === session?.team?.teamId));
  const sessions = useSessions((s) => s.sessions);
  const seen = useSessions((s) => s.seen);
  const active = useSessions((s) => s.selectedId === sessionId);
  const agents = useSessions((s) => s.agents);
  const { closeOpen, focus } = useSessions.getState();
  const people = useMemo(() => (run ? peopleOf(run, team, agents) : []), [run, team, agents]);
  const several = useSessions((s) => s.openIds.length > 1);
  const zoomed = useSessions((s) => s.zoomedId === sessionId);
  const searching = useSessions((s) => s.searchOpen) && active;
  const carry = use(WindowDragContext);
  const [renaming, setRenaming] = useState(false);
  const panel = useRef<HTMLElement>(null);
  const roomy = useRoomy(panel, true, !!session && !!run);
  const view = useSessions((s) => (active ? s.panelView : (s.keptViews[sessionId] ?? 'thread')));
  const splitter = useSplitShare();
  const leadId = run?.leadSessionId && run.leadSessionId in sessions ? run.leadSessionId : sessionId;
  const events = useSessions((s) => s.logs[leadId]) ?? NO_EVENTS;
  const changes = useSessions((s) => s.changes[leadId]);
  const live = useSessions((s) => s.connection === 'live');
  const turns = sessions[leadId]?.turns;
  const feed = useMemo(() => buildFeed(events), [events]);
  const pages = useMemo(() => publishedPages(feed.items), [feed]);
  const driving = useMemo(() => !!sessions[leadId] && isRunning(sessions[leadId]) && drivesBrowser(feed.items), [feed, sessions, leadId]);
  const browserAvailable = useSessions((s) => s.browserAvailable);
  const simulates = useHasSimulator(sessions[leadId]);
  const attachments = useAttachments();
  const [asked, setAsked] = useState<{ text: string } | null>(null);
  const takeAsked = useCallback(() => setAsked(null), []);
  const writes = useCan('teamSay') && !run?.ended;
  const touching = useSessions((s) => !!s.simulators[leadId]?.act);
  useEffect(() => { if (live && turns !== undefined) useSessions.getState().send({ t: 'changes', sessionId: leadId }); }, [live, turns, leadId]);
  if (!session || !run) return null;
  const lead = sessions[leadId] ?? session;
  const { zoom, popOut, openSearch, send, showPanel } = useSessions.getState();
  const toggleZoom = () => zoom(zoomed ? null : sessionId);
  const status = runState(run, sessions, seen);
  const failed = status === 'failed' ? failedMember(run) : undefined;
  const working = runSessions(run, sessions).filter((each) => each.state === 'work' || each.state === 'starting').length + run.members.filter(scriptRuns).length;
  const done = run.members.filter((member) => member.step === 'done').length;
  const words = t.teams.salon;
  const name = run.teamName || session.team?.name || '';
  const names = people.filter((person) => person.script === undefined).map((person) => person.name);
  const finished = run.members.length > 0 && run.members.every((member) => member.step === 'done' || member.step === 'failed');
  const hide = () => (detached ? window.close() : closeOpen(sessionId));
  const shownState = run.ended ? 'resting' : status === 'resting' && finished ? 'finished' : status;
  const waiting = run.halted ? undefined : people.find((person) => person.step === 'ready' && asksUser(run, { memberId: person.id, step: 'ready' }));
  const flow = view === 'flow';
  const split = roomy;
  const sideView: SideView = (SIDE_VIEWS as readonly string[]).includes(view) ? view as SideView : 'flow';
  const sideContent = sideView === 'changes' ? <GitPanel session={lead} />
    : sideView === 'browser' ? <BrowserView session={lead} />
    : sideView === 'simulator' && simulates ? <SimulatorView session={lead} {...(writes ? { onCapture: (file: File) => attachments.add([file]), onAsk: (text: string) => setAsked({ text }) } : {})} />
    : sideView === 'pages' ? <PagesView session={lead} pages={pages} />
    : <RunFlowView sessionId={sessionId} />;
  const tags = run.tags ?? [];
  const asking = waiting && !run.ended;
  const progress = runProgress(run, sessions, seen);
  const progressText = t.teams.list.progress[progress.reason](progress.members.map((id) => people.find((person) => person.id === id)?.name ?? id).join(', '));
  const stateText = asking ? t.teams.list.waitsForYou(waiting.name)
    : run.ended ? words.ended : shownState === 'finished' ? words.finished : status === 'working' ? words.working(working) : failed ? t.teams.run.waitsFailed(failed.name ?? failed.memberId) : status === 'asking' || status === 'waiting' ? progressText : t.teams.states[status];
  const stateTone = asking || (status === 'asking' && !run.ended) ? 'permission' : status === 'failed' || status === 'halted' ? 'error' : shownState === 'finished' ? 'reply' : status === 'working' ? 'work' : 'idle';
  const sideTab = (target: SideView, label: string, icon: ReactNode, count = 0, busy = false) => (
    <button key={target} type="button" role="tab" aria-selected={sideView === target} data-live={busy || undefined} title={label} onClick={() => showPanel(target)}>
      {busy ? <span className="cp-tabs__pulse">{icon}</span> : icon}<span className="cp-work__label">{label}</span>{count > 0 && <span className="cp-tabs__count" data-quiet="true" aria-hidden="true">{count}</span>}
    </button>
  );
  const setTags = (next: string[]) => send({ t: 'tagTeamRun', runId: run.id, tags: next });
  const thread = <Thread run={run} people={people} names={names} sessions={sessions} from={sessionId} searching={searching} />;
  const bottom = (
    <>
      <Requests run={run} people={people} sessions={sessions} from={sessionId} />
      <GroupComposer run={run} people={people} sessions={sessions} attachments={attachments} asked={asked} onAsked={takeAsked} />
    </>
  );
  return (
    <aside ref={panel} className="cp-detail cp-salon" data-active={active} aria-label={words.label(name)} onPointerDownCapture={() => focus(sessionId)}>
      <header
        className="cp-detail__head cp-salon__head" onPointerDown={(e) => { if (carry && !(e.target as Element).closest(INTERACTIVE)) carry(sessionId, e); }}
        onDoubleClick={(e) => { if (several && !(e.target as Element).closest('button, input, form')) toggleZoom(); }}>
        <div className="cp-detail__title">
          {!detached && (
            <button type="button" className="cp-icon-button cp-detail__back" aria-label={t.focus.back} onClick={hide}><ChevronLeftIcon /></button>
          )}
          {renaming ? (
            <form className="cp-detail__edit" data-kind="name" onSubmit={(e) => {
              e.preventDefault();
              const value = String(new FormData(e.currentTarget).get('value') ?? '').trim();
              if (value && value !== name) send({ t: 'renameTeamRun', runId: run.id, name: value });
              setRenaming(false);
            }}>
              <label className="cp-sr-only" htmlFor={`group-name-${run.id}`}>{t.session.detail.newName}</label>
              <input id={`group-name-${run.id}`} name="value" autoFocus defaultValue={name} maxLength={60} onBlur={() => setRenaming(false)} onKeyDown={(e) => { if (e.key === 'Escape') { e.stopPropagation(); setRenaming(false); } }} />
            </form>
          ) : (
            <h2><span className="cp-badge" data-tone={stateTone} title={stateText}><span className="cp-badge__label">{stateText}</span></span><span className="cp-detail__name" title={t.session.detail.renameHint} onDoubleClick={(e) => { e.stopPropagation(); setRenaming(true); }}>{name}</span></h2>
          )}
          <span className="cp-detail__tags"><TagEditor tags={tags} onChange={setTags} id={run.id} /></span>
          <div className="cp-crew-row">
            <Crew run={run} people={people} sessions={sessions} seen={seen} from={sessionId} done={done} />
            <ChipLine compact={several}>
              {[
                lead.worktree ? <span key="branch" className="cp-branch-pill" title={lead.worktree.branch}><BranchIcon /><span className="cp-branch-pill__name">{lead.worktree.branch}</span></span> : null,
                ...runSessions(run, sessions).filter((each) => each.pullRequests?.length).map((each) => <PullRequestPill key={`pr:${each.id}`} session={each} />),
                changes && changes.files.length > 0 ? <button key="changes" type="button" className="cp-changes-chip" aria-pressed={sideView === 'changes' && view === 'changes'} onClick={() => showPanel('changes')}><LineCounts short added={changes.added} removed={changes.removed} /></button> : null,
              ]}
            </ChipLine>
            {!split && <SalonTabs flow={flow} />}
          </div>
          <div className="cp-detail__controls">
            {runState(run, sessions, seen) !== 'resting' && <HaltButton run={run} iconOnly />}
            <GroupMenu
              run={run} team={team} name={name} session={session} onOff={hide} onRename={() => setRenaming(true)} searching={searching} onSearch={() => openSearch(!searching)}
              zoom={several ? { zoomed, toggle: toggleZoom } : undefined} popOut={detached ? undefined : () => popOut({ kind: 'session', sessionId })}
            />
            <Tooltip text={t.session.detail.hide}>
              <button type="button" className="cp-icon-button cp-detail__hide" aria-label={t.session.detail.hide} onClick={hide}><CloseIcon /></button>
            </Tooltip>
          </div>
        </div>
      </header>
      {split ? (
        <div ref={splitter.box} className="cp-detail__split" style={splitter.style}>
          <div className="cp-detail__thread">
            {thread}
            {bottom}
          </div>
          <section className="cp-work" aria-label={t.focus.panelTabs}>
            <div className="cp-work__tabs">
              <div className="cp-segmented" role="tablist" aria-label={t.focus.panelTabs}>
                {sideTab('flow', t.session.feed.flowTab, <PipelineIcon />)}
                {sideTab('changes', t.focus.tabs.changes, <DiffIcon />, changes?.files.length ?? 0)}
                {browserAvailable && sideTab('browser', t.focus.tabs.browser, <GlobeIcon />, 0, driving)}
                {simulates && sideTab('simulator', t.focus.tabs.simulator, <PhoneIcon />, 0, touching)}
                {(pages.length > 0 || !!window.openSpaceDesktop) && sideTab('pages', t.focus.tabs.pages, <PagesIcon />, pages.length)}
              </div>
            </div>
            {sideContent}
          </section>
          <ResizeHandle className="cp-detail__splitter" label={t.session.detail.resizeSplit} onMove={splitter.onMove} onEnd={splitter.onEnd} onReset={splitter.onReset} />
        </div>
      ) : (
        <>
          {flow ? <RunFlowView sessionId={sessionId} upright={false} /> : thread}
          {bottom}
        </>
      )}
    </aside>
  );
}

function useMenu(align?: 'start') {
  const [open, setOpen] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  const menu = useRef<HTMLDivElement>(null);
  const close = useCallback(() => setOpen(false), []);
  useDismiss(open, box, close);
  useMenuBelow(open, box, menu, align);
  return { open, setOpen, box, menu, close };
}

type Seen = ReturnType<typeof useSessions.getState>['seen'];

function stepText(person: Person, own: SessionInfo | undefined, seen: Seen) {
  if (person.step === 'ready') return t.teams.run.steps.ready;
  if (person.ko !== undefined) return t.teams.flow.ko;
  if (person.script !== undefined && person.step === 'started') return t.teams.flow.running;
  if (own && (person.step === 'lead' || person.step === 'started')) return stateLabel(own, attentionKind(own, seen));
  return person.step === 'lead' ? '' : t.teams.run.steps[person.step];
}

type CrewState = 'done' | 'working' | 'asking' | 'failed' | 'waiting';
const CREW_SHOWN = 3;
const CREW_GROUPS = ['asking', 'failed', 'working'] as const;

function crewState(run: TeamRun, person: Person, own: SessionInfo | undefined, seen: Seen): CrewState {
  if (person.step === 'failed' || (person.ko !== undefined && !person.taken)) return 'failed';
  if (person.step === 'blocked' || person.step === 'interrupted') return 'asking';
  if (person.step === 'ready' && asksUser(run, { memberId: person.id, step: 'ready' })) return 'asking';
  const attention = own && attentionKind(own, seen);
  if (attention === 'permission' || attention === 'question') return 'asking';
  if (attention === 'error') return 'failed';
  if ((own && isRunning(own)) || (person.script !== undefined && person.step === 'started')) return 'working';
  return person.step === 'waiting' || person.step === 'ready' ? 'waiting' : 'done';
}

function Crew({ run, people, sessions, seen, from, done }: { run: TeamRun; people: Person[]; sessions: Readonly<Record<string, SessionInfo>>; seen: Seen; from: string; done: number }) {
  const { open, setOpen, box, menu, close } = useMenu('start');
  const { teamTab } = useSessions.getState();
  const words = t.teams.salon;
  const crew = people.map((person) => {
    const own = person.sessionId ? sessions[person.sessionId] : undefined;
    return { person, own, state: crewState(run, person, own, seen) };
  });
  const groups = run.ended ? [] : CREW_GROUPS.map((state) => ({ state, agents: crew.filter((each) => each.state === state) })).filter((group) => group.agents.length > 0);
  const groupLabel = { asking: words.asking, failed: words.failing, working: words.working };
  const [openScript, scriptDialog] = useScriptDialog(run, people);
  const openAgent = (person: Person, own: SessionInfo | undefined) => {
    if (person.script !== undefined) openScript(person.id);
    else if (own) teamTab(run.id, from, own.id, run.leadSessionId ?? from);
  };
  return (
    <div className="cp-crew" ref={box}>
      {groups.map(({ state, agents }) => (
        <span key={state} className="cp-crew__group" data-state={state} data-many={agents.length > 1 || undefined} data-more={agents.length > CREW_SHOWN || undefined}>
          {agents.slice(0, CREW_SHOWN).map(({ person, own }) => {
            const label = [person.name, stepText(person, own, seen)].filter(Boolean).join(' · ');
            return (
              <button key={person.id} type="button" className="cp-crew__agent" aria-disabled={!own && person.script === undefined} aria-label={label} title={label} onClick={() => openAgent(person, own)}>
                <AgentMark name={person.name} about={[person.job]} size="sm" script={person.script !== undefined} />
                {agents.length === 1 && <span className="cp-crew__name">{person.name}</span>}
              </button>
            );
          })}
          {agents.length > 1 && <button type="button" className="cp-crew__name" aria-label={groupLabel[state](agents.length)} onClick={() => setOpen(!open)}><span>{groupLabel[state](agents.length)}</span><b>{agents.length}</b></button>}
          {state === 'working' && <Fibre />}
        </span>
      ))}
      <button type="button" className="cp-crew__count" aria-expanded={open} aria-haspopup="menu" aria-label={words.members} title={t.teams.pipes.progress(done, run.members.length)} onClick={() => setOpen(!open)}>
        {done}/{run.members.length}<ChevronDownIcon />
      </button>
      {open && (
        <div ref={menu} className="cp-detail__menu cp-salon__members" popover="manual" role="menu" aria-label={words.members}>
          <p className="cp-salon__menu-title">{words.privateSessions}</p>
          {people.map((person) => {
            const own = person.sessionId ? sessions[person.sessionId] : undefined;
            return (
              <button key={person.id} type="button" role="menuitem" disabled={!own && person.script === undefined} onClick={() => { close(); openAgent(person, own); }}>
                <AgentMark name={person.name} about={[person.job]} size="sm" script={person.script !== undefined} />
                <span className="cp-salon__member-name">{person.name}<small>{person.job}</small></span>
                <span className="cp-salon__member-state" data-step={person.step} data-state={crewState(run, person, own, seen)}>{stepText(person, own, seen)}</span>
              </button>
            );
          })}
        </div>
      )}
      {scriptDialog}
    </div>
  );
}

type Zoom = { zoomed: boolean; toggle: () => void };

function GroupMenu({ run, team, name, session, onOff, onRename, searching, onSearch, zoom, popOut }: {
  run: TeamRun; team: Team | undefined; name: string; session: SessionInfo; onOff: () => void; onRename: () => void; searching: boolean; onSearch: () => void; zoom?: Zoom; popOut?: () => void;
}) {
  const { open, setOpen, box, menu, close } = useMenu();
  const [asking, setAsking] = useState(false);
  const [keysOpen, setKeysOpen] = useState(false);
  const { openTeams, stopTeamRun, send } = useSessions.getState();
  const sessions = useSessions((s) => s.sessions);
  const keys = useCan('teamSecrets');
  const searchKeys = useShortcutText('threadSearch');
  const words = t.teams.salon;
  const detail = t.session.detail;
  const more = detail.more;
  const lead = (run.leadSessionId && sessions[run.leadSessionId]) || session;
  const sessionIds = runSessions(run, sessions).map((each) => each.id);
  const pick = (action: () => void) => () => { close(); action(); };
  return (
    <div className="cp-detail__more" ref={box}>
      <Tooltip text={more}>
        <button type="button" className="cp-icon-button" aria-expanded={open} aria-haspopup="menu" aria-label={more} onClick={() => setOpen(!open)}><MoreIcon /></button>
      </Tooltip>
      {open && (
        <div ref={menu} className="cp-detail__menu" popover="manual" role="menu" aria-label={more}>
          <button type="button" role="menuitem" title={detail.renameHint} onClick={pick(onRename)}><PencilIcon />{detail.rename}</button>
          {zoom && <button type="button" role="menuitem" title={zoom.zoomed ? detail.unzoomTitle : undefined} onClick={pick(zoom.toggle)}>{zoom.zoomed ? <MinimizeIcon /> : <MaximizeIcon />}{zoom.zoomed ? detail.unzoom : detail.zoom}</button>}
          {popOut && <button type="button" role="menuitem" onClick={pick(popOut)}><PopOutIcon />{t.common.out.popOut}</button>}
          <button type="button" role="menuitem" onClick={pick(onSearch)}><SearchIcon />{searching ? detail.searchClose : detail.search}<kbd className="cp-kbd">{searchKeys}</kbd></button>
          {keys && !run.ended && <button type="button" role="menuitem" onClick={pick(() => setKeysOpen(true))}><KeyIcon />{detail.keys}</button>}
          {team && <button type="button" role="menuitem" onClick={pick(() => openTeams(true, team.id))}><PipelineIcon />{words.editFlow}</button>}
          {!run.ended && <button type="button" role="menuitem" title={words.restTitle} onClick={pick(() => { stopTeamRun(run.id); onOff(); })}><RestIcon />{detail.rest}</button>}
          <button type="button" role="menuitem" data-variant="danger" onClick={pick(() => setAsking(true))}><PowerIcon />{detail.switchOff}</button>
        </div>
      )}
      {keysOpen && <SecretsDialog session={lead} group={{ runId: run.id, name, sessionIds }} onClose={() => setKeysOpen(false)} />}
      {asking && (
        <Modal title={words.switchOffQuestion(name)} onClose={() => setAsking(false)}>
          <p className="cp-muted">{words.switchOffText}</p>
          <div className="cp-form__actions">
            <button type="button" className="cp-button" onClick={() => setAsking(false)}>{detail.cancel}</button>
            <button type="button" className="cp-button" data-variant="danger" data-autofocus onClick={() => { send({ t: 'forgetTeamRun', runId: run.id }); setAsking(false); onOff(); }}>{detail.switchOff}</button>
          </div>
        </Modal>
      )}
    </div>
  );
}

function SalonTabs({ flow }: { flow: boolean }) {
  const showPanel = useSessions((s) => s.showPanel);
  const words = t.session.feed;
  return (
    <div className="cp-tabs">
      <div className="cp-tabs__list" role="tablist" aria-label={words.tabs}>
        <button type="button" role="tab" aria-selected={!flow} aria-label={words.conversation} title={words.conversation} onClick={() => showPanel('thread')}><MessageIcon /><span>{words.conversation}</span></button>
        <button type="button" role="tab" aria-selected={flow} aria-label={words.flowTab} title={words.flowTab} onClick={() => showPanel('flow')}><PipelineIcon /><span>{words.flowTab}</span></button>
      </div>
    </div>
  );
}

/** What an agent sent with a message of the room: several pictures side by side, else each file on its own. */
function PostFiles({ post, onView }: { post: TeamPost; onView: (image: Viewed) => void }) {
  const files = post.files ?? [];
  if (!files.length) return null;
  if (files.length > 1 && files.every(isVisual)) return <div className="cp-result" data-plain="true"><ResultStrip files={files} labels={[]} sessionId="" onView={onView} /></div>;
  return <div className="cp-feed__files">{files.map((file) => <SentFileView key={`${file.title}:${file.stored ?? ''}`} file={file} caption={post.text ?? ''} onView={onView} />)}</div>;
}

export function RunFlowView({ sessionId, upright = true }: { sessionId: string; upright?: boolean }) {
  const tag = useSessions((s) => s.sessions[sessionId]?.team);
  const run = useSessions((s) => s.teams.runs.find((each) => each.id === tag?.runId));
  const team = useSessions((s) => s.teams.teams.find((each) => each.id === tag?.teamId));
  const agents = useSessions((s) => s.agents);
  const sessions = useSessions((s) => s.sessions);
  const people = useMemo(() => (run ? peopleOf(run, team, agents) : []), [run, team, agents]);
  const face = useTeamFace(run?.teamId ?? '', people);
  const [openScript, scriptDialog] = useScriptDialog(run, people);
  if (!run) return null;
  const open = (id: string) => {
    const person = people.find((each) => each.id === id);
    if (person?.script !== undefined) { openScript(id); return; }
    const own = person?.sessionId;
    if (own && sessions[own]) useSessions.getState().teamTab(run.id, sessionId, own, run.leadSessionId ?? sessionId);
  };
  const { approveTeamMember, openTeams } = useSessions.getState();
  const own = t.teams.pipes;
  return (
    <section className="cp-salon__flow" aria-label={t.teams.salon.flowLabel(run.teamName)}>
      <RunFlow run={run} team={team} face={face} onOpen={open} upright={upright} onGo={(id) => approveTeamMember(run.id, id)} />
      <footer className="cp-pipes__follow-foot">
        <PipelineIcon /><span>{own.pipeline(run.teamName)}</span>
        {team && <button type="button" className="cp-pipes__link" onClick={() => openTeams(true, team.id)}>{own.edit}</button>}
      </footer>
      {scriptDialog}
    </section>
  );
}

const FOLLOW_MS = 5 * 60_000;
const RELAY_MS = 60_000;

const LONG_TEXT = 700;

function LongText({ text, names }: { text: string; names: string[] }) {
  const [open, setOpen] = useState(false);
  const long = text.length > LONG_TEXT;
  const words = t.teams.salon;
  return (
    <>
      <div className="cp-chat__clamp" data-clamped={long && !open ? 'true' : undefined}><Prose className="cp-chat__text" text={text} mentions={names} /></div>
      {long && <button type="button" className="cp-chat__more" onClick={() => setOpen(!open)}>{open ? words.showLess : words.showMore}</button>}
    </>
  );
}

const LONG_EVENT = 120;

function EventLine({ text, at }: { text: string; at: number }) {
  const [open, setOpen] = useState(false);
  const time = <time>{formatClock(at)}</time>;
  if (text.length <= LONG_EVENT) return <span>{text}{time}</span>;
  return (
    <button type="button" className="cp-chat__event-long" aria-expanded={open} title={open ? t.teams.salon.showLess : t.teams.salon.showMore} onClick={() => setOpen(!open)}>
      <span>{text}</span>{time}
    </button>
  );
}

function Thread({ run, people, names, sessions, from, searching }: { run: TeamRun; people: Person[]; names: string[]; sessions: Readonly<Record<string, SessionInfo>>; from: string; searching: boolean }) {
  const [viewing, setViewing] = useState<Viewed | null>(null);
  const searchSeed = useSessions((s) => s.searchSeed);
  const posts = run.feed ?? NO_POSTS;
  const box = useRef<HTMLDivElement>(null);
  const stuck = useRef(true);
  const face = useTeamFace(run.teamId, people);
  const self = useSelf();
  const mentions = [...names, self.name];
  const words = t.teams.salon;
  const { teamTab } = useSessions.getState();
  const typing = people.filter((person) => {
    const own = person.sessionId ? sessions[person.sessionId] : undefined;
    return !!own && (own.state === 'work' || own.state === 'starting') && own.permissions.length === 0;
  });
  const typingKey = typing.map((person) => person.id).join(',');
  useLayoutEffect(() => {
    const element = box.current;
    if (element && stuck.current) element.scrollTop = element.scrollHeight;
  }, [posts.length, typingKey]);
  useEffect(() => {
    // runs again when the room is shown again (Activity): one scrolled up stays there
    const frame = requestAnimationFrame(() => { if (box.current && stuck.current) box.current.scrollTop = box.current.scrollHeight; });
    return () => cancelAnimationFrame(frame);
  }, []);
  const personOf = (id: string | undefined) => people.find((person) => person.id === id);
  const list = (ids: readonly string[]) => ids.map((id) => personOf(id)?.name ?? id).join(', ');
  const [openScript, scriptDialog] = useScriptDialog(run, people);
  const openOwn = (id: string | undefined) => {
    const person = personOf(id);
    if (person?.script !== undefined) openScript(person.id);
    else if (person?.sessionId && sessions[person.sessionId]) teamTab(run.id, from, person.sessionId, run.leadSessionId ?? from);
  };
  const isScript = (id: string) => personOf(id)?.script !== undefined;
  const opens = (person: Person | undefined) => !!person?.sessionId || person?.script !== undefined;
  const chip = (id: string) => {
    const person = personOf(id);
    return (
      <button key={id} type="button" className="cp-chat__chip" disabled={!opens(person)} title={person && opens(person) ? openTitle(person) : undefined} onClick={() => openOwn(id)}>
        {face(person?.name ?? id, person?.agent, 'xs')}{person?.name ?? id}
      </button>
    );
  };
  const relayed = new Set(posts.flatMap((post, index) => {
    const previous = posts[index - 1];
    return post.kind === 'unlock' && post.members?.length && previous?.kind === 'done' && previous.members?.length && post.at - previous.at < RELAY_MS ? [post.id] : [];
  }));
  const cards = resultVersions(posts.filter((post) => post.result), (post) => `${post.from ?? ''}:${post.result?.title ?? ''}`);
  const speaks = (post: TeamPost | undefined) => !!post && (post.kind === 'say' || post.kind === 'message' || post.kind === 'user' || (post.kind === 'sentBack' && !!post.text));
  return (
    <div className="cp-thread">
      {searching && <FeedSearch key={searchSeed} thread={box} version={posts} />}
      <div className="cp-feed cp-salon__feed" ref={box} tabIndex={0} role="region" aria-label={words.region} onScroll={(e) => { const el = e.currentTarget; stuck.current = el.scrollHeight - el.scrollTop - el.clientHeight < 40; }}>
        {posts.length === 0 && !typing.length ? <EmptyState halo="calm" icon={<MessageIcon />} title={t.common.empty.groupFeed.title} text={t.common.empty.groupFeed.text} /> : (
          <ul className="cp-chat">
            {posts.map((post, index) => {
              if ((post.kind === 'go' && !post.text) || post.kind === 'returned' || relayed.has(post.id)) return null;
              const next = posts[index + 1];
              if (post.kind === 'done' && post.members?.length && next && relayed.has(next.id)) {
                return (
                  <li key={post.id} className="cp-chat__event cp-pipes__relay" data-kind="done">
                    <span>
                      <CheckIcon />{eventText(post, list, isScript)} ·
                      {next.members!.map(chip)}
                      {t.teams.pipes.takesOver(next.members!.length)}
                      <time>{formatClock(post.at)}</time>
                    </span>
                  </li>
                );
              }
              if (post.kind === 'waits' && !post.text && post.members?.every((id) => personOf(id)?.step === 'ready')) return null;
              if (post.kind === 'unlock' && post.members?.length) {
                return (
                  <li key={post.id} className="cp-chat__unlock">
                    <LockOpenIcon /><span>{words.unlocked}</span>
                    {post.members.map(chip)}
                    <time>{formatClock(post.at)}</time>
                  </li>
                );
              }
              const takers = koTakenBy(posts, index);
              if (takers.length) {
                return (
                  <li key={post.id} className="cp-chat__event cp-pipes__relay" data-kind="koTaken">
                    <span>
                      <TurnLeftIcon />{words.koTaken(list([post.from ?? '']))} ·
                      {takers.map(chip)}
                      {t.teams.pipes.takesOver(takers.length)}
                      <time>{formatClock(post.at)}</time>
                    </span>
                  </li>
                );
              }
              if (!speaks(post)) {
                return (
                  <li key={post.id} className="cp-chat__event" data-kind={post.kind === 'waits' && post.text ? 'waitsFor' : post.kind}>
                    <EventLine text={eventText(post, list, isScript)} at={post.at} />
                  </li>
                );
              }
              const mine = post.kind === 'user' || (post.kind === 'sentBack' && !post.from);
              const previous = posts[index - 1];
              const follow = speaks(previous) && previous!.from === post.from && (previous!.kind === 'user' || (previous!.kind === 'sentBack' && !previous!.from)) === mine && post.at - previous!.at < FOLLOW_MS;
              const person = personOf(post.from);
              const author = mine ? self.name : person?.name ?? post.from ?? '';
              const picture = mine ? <span className="cp-agent-mark cp-agent-mark--self" data-size="lg"><PersonIcon /></span> : face(author, person?.agent, 'lg');
              const clickable = !mine && opens(person);
              const script = post.kind === 'say' && person?.script !== undefined;
              return (
                <li key={post.id} className="cp-chat__message" data-follow={follow || undefined} data-mine={mine || undefined}>
                  {follow ? <span className="cp-chat__gutter"><time>{formatClock(post.at)}</time></span> : (
                    <button type="button" className="cp-chat__avatar" disabled={!clickable} title={clickable && person ? openTitle(person) : undefined} onClick={() => openOwn(post.from)}>
                      {picture}
                    </button>
                  )}
                  <div className="cp-chat__body">
                    {!follow && (
                      <header>
                        <button type="button" className="cp-chat__name" disabled={!clickable} onClick={() => openOwn(post.from)}>{author}</button>
                        <time>{formatClock(post.at)}</time>
                      </header>
                    )}
                    {script && <ScriptPost run={run} post={post} />}
                    {!script && post.text && !post.result && addressedParts(post.kind === 'sentBack' ? `@${personOf(post.members?.[0])?.name ?? ''} ${post.text}` : post.text, mentions).map((part) => <LongText key={part} text={part} names={mentions} />)}
                    {post.result ? <ResultCard files={post.files ?? []} result={post.result} sessionId="" {...cards.get(post)} onView={setViewing} />
                      : <PostFiles post={post} onView={setViewing} />}
                  </div>
                </li>
              );
            })}
            {typing.length > 0 && (
              <li className="cp-chat__message cp-chat__typing" aria-live="polite">
                <span className="cp-chat__avatar cp-chat__faces" data-count={Math.min(typing.length, 3)}>
                  {typing.slice(0, 3).map((person) => <button key={person.id} type="button" title={t.teams.flow.openOf(person.name)} aria-label={t.teams.flow.openOf(person.name)} onClick={() => openOwn(person.id)}>{face(person.name, person.agent, 'md')}</button>)}
                </span>
                <div className="cp-chat__body">
                  <span className="cp-chat__typing-line">
                    {words.typing(typing.map((person) => person.name))}
                    <span className="cp-feed__typing" role="img" aria-label={words.typing(typing.map((person) => person.name))}><span /><span /><span /></span>
                  </span>
                </div>
              </li>
            )}
          </ul>
        )}
      </div>
      {viewing && <Viewer viewed={viewing} onClose={() => setViewing(null)} />}
      {scriptDialog}
    </div>
  );
}

type Request =
  | { kind: 'go'; id: string; person: Person }
  | { kind: 'blocked'; id: string; person: Person; own: SessionInfo | undefined }
  | { kind: 'ko'; id: string; person: Person; own: SessionInfo | undefined }
  | { kind: 'interrupted'; id: string; person: Person }
  | { kind: 'ask'; id: string; person: Person; own: SessionInfo; prompt: SessionInfo['permissions'][number] };

function Requests({ run, people, sessions, from }: { run: TeamRun; people: Person[]; sessions: Readonly<Record<string, SessionInfo>>; from: string }) {
  const { relaunchTeamMember, teamTab } = useSessions.getState();
  const relaunches = useCan('relaunchTeamMember');
  const [chosen, setChosen] = useState<string | null>(null);
  const face = useTeamFace(run.teamId, people);
  const words = t.teams.salon;
  const [openScript, scriptDialog] = useScriptDialog(run, people);
  const items: Request[] = run.ended ? [] : [
    ...people.flatMap((person) => {
      const own = person.sessionId ? sessions[person.sessionId] : undefined;
      return own ? own.permissions.map((prompt) => ({ kind: 'ask' as const, id: prompt.requestId, person, own, prompt })) : [];
    }),
    ...people.filter((person) => person.step === 'blocked').map((person) => ({ kind: 'blocked' as const, id: `blocked:${person.id}`, person, own: person.sessionId ? sessions[person.sessionId] : undefined })),
    ...people.filter((person) => person.holds?.length).map((person) => ({ kind: 'ko' as const, id: `ko:${person.id}`, person, own: person.sessionId ? sessions[person.sessionId] : undefined })),
    ...(run.halted ? [] : people.filter((person) => person.step === 'ready' && asksUser(run, { memberId: person.id, step: 'ready' })).map((person) => ({ kind: 'go' as const, id: `go:${person.id}`, person }))),
    ...(relaunches && !run.halted ? people.filter((person) => person.step === 'interrupted' && (person.sessionId || person.script !== undefined)).map((person) => ({ kind: 'interrupted' as const, id: `stop:${person.id}`, person })) : []),
  ];
  if (!items.length) return scriptDialog;
  const index = Math.max(0, items.findIndex((item) => item.id === chosen));
  const item = items[index]!;
  const move = (step: number) => setChosen(items[(index + step + items.length) % items.length]!.id);
  const reaches = (person: Person) => person.script !== undefined || (!!person.sessionId && !!sessions[person.sessionId]);
  const openStep = (person: Person) => {
    if (person.script !== undefined) openScript(person.id);
    else if (person.sessionId) teamTab(run.id, from, person.sessionId, run.leadSessionId ?? from);
  };
  const blockedCard = (person: Person, own: SessionInfo | undefined) => (
    <div className="cp-permission cp-salon__go" data-step="blocked" role="group" aria-label={words.blockedTitle(person.name)}>
      {person.blocked && <p className="cp-permission__reason">{person.blocked.join('\n')}</p>}
      <div className="cp-permission__actions">
        <button type="button" className="cp-button" data-variant="primary" disabled={!own} onClick={() => { if (own) teamTab(run.id, from, own.id, run.leadSessionId ?? from); }}><MessageIcon />{words.answer(person.name)}</button>
      </div>
    </div>
  );
  const title = item.kind === 'go' ? (item.person.pause ?? words.goTitle(item.person.name))
    : item.kind === 'blocked' ? words.blockedTitle(item.person.name)
    : item.kind === 'ko' ? words.koTitle(item.person.name)
    : item.kind === 'interrupted' ? words.interruptedTitle(item.person.name)
    : item.prompt.secrets ? words.asksKey(item.person.name) : words.asks(item.person.name, !!item.prompt.questions);
  return (
    <section className="cp-salon__requests" aria-label={words.requests} data-kind={item.kind}>
      <header className="cp-salon__requests-head" hidden={item.kind === 'go' && items.length === 1}>
        {item.kind === 'ask'
          ? <button type="button" className="cp-salon__ask-who" title={t.teams.flow.openOf(item.person.name)} onClick={() => teamTab(run.id, from, item.own.id, run.leadSessionId ?? from)}><SessionPin session={item.own} /><span>{title}</span></button>
          : <button type="button" className="cp-salon__ask-who" data-kind={item.kind} disabled={!reaches(item.person)} title={openTitle(item.person)} onClick={() => openStep(item.person)}>{face(item.person.name, item.person.agent, 'xs')}<span>{title}</span></button>}
        {items.length > 1 && (
          <span className="cp-salon__pager">
            <button type="button" className="cp-icon-button" aria-label={words.previousRequest} title={words.previousRequest} onClick={() => move(-1)}><ChevronLeftIcon /></button>
            <span aria-live="polite">{words.requestCount(index + 1, items.length)}</span>
            <button type="button" className="cp-icon-button" aria-label={words.nextRequest} title={words.nextRequest} onClick={() => move(1)}><ChevronRightIcon /></button>
          </span>
        )}
      </header>
      <div className="cp-salon__request">
        {item.kind === 'go' && <GoCard key={item.id} run={run} person={item.person} people={people} face={face(item.person.name, item.person.agent, 'sm')} />}
        {item.kind === 'blocked' && (item.person.blockedAgain && item.person.blocked ? (
          <details key={item.id} className="cp-salon__again">
            <summary><span>{item.person.blocked.join(' · ')}</span></summary>
            {blockedCard(item.person, item.own)}
          </details>
        ) : blockedCard(item.person, item.own))}
        {item.kind === 'ko' && (
          <div className="cp-permission cp-salon__go" data-step="ko" role="group" aria-label={words.koTitle(item.person.name)}>
            {item.person.ko && <p className="cp-permission__reason">{item.person.ko}</p>}
            <p className="cp-salon__ko-holds">{words.koHolds(item.person.holds!.join(', '))}</p>
            <div className="cp-permission__actions">
              <button type="button" className="cp-button" data-variant="primary" disabled={!reaches(item.person)} onClick={() => openStep(item.person)}><MessageIcon />{openTitle(item.person)}</button>
            </div>
          </div>
        )}
        {item.kind === 'interrupted' && (
          <div className="cp-permission cp-salon__go" data-step="interrupted" role="group" aria-label={words.interruptedTitle(item.person.name)}>
            <div className="cp-permission__actions">
              <button type="button" className="cp-button" data-variant="primary" onClick={() => relaunchTeamMember(run.id, item.person.id)}><ResetIcon />{words.relaunch(item.person.name)}</button>
            </div>
          </div>
        )}
        {item.kind === 'ask' && (item.prompt.secrets ? <SecretPrompt key={item.id} sessionId={item.own.id} prompt={item.prompt} />
          : item.prompt.questions ? <QuestionPrompt key={item.id} sessionId={item.own.id} prompt={item.prompt} />
          : <PermissionPrompt key={item.id} sessionId={item.own.id} prompt={item.prompt} />)}
      </div>
      {scriptDialog}
    </section>
  );
}

function GoCard({ run, person, people, face }: { run: TeamRun; person: Person; people: Person[]; face: ReactNode }) {
  const [word, setWord] = useState('');
  const { approveTeamMember, sendBackTeamMember } = useSessions.getState();
  const words = t.teams.salon;
  const own = t.teams.pipes;
  const previous = (person.after ?? []).map((id) => people.find((each) => each.id === id)).filter((each): each is Person => each?.step === 'done').at(-1);
  const back = previous && run.members.find((member) => member.memberId === previous.id);
  const handed = useSessions((s) => (previous?.sessionId ? (s.sessions[previous.sessionId]?.lastWords ?? s.sessions[previous.sessionId]?.lastMessage) : undefined));
  const go = () => approveTeamMember(run.id, person.id, word);
  const result = previous?.script === undefined ? undefined : scriptEnd(back);
  const said = handed ? <Prose text={handed} className="cp-pipes__gopart" /> : result && <ScriptResult outcome={result} />;
  return (
    <div className="cp-pipes__gocard" role="group" aria-label={words.goLabel(person.name)}>
      <span className="cp-pipes__grabber" aria-hidden="true" />
      <header>
        {face}
        <b>{words.goTitle(person.name)}</b>
      </header>
      {said ? (
        <section className="cp-pipes__gotext">
          <p className="cp-pipes__golabel">{words.goFrom(previous!.name)}</p>
          {said}
        </section>
      ) : person.part && (
        <section className="cp-pipes__gotext">
          <p className="cp-pipes__golabel">{words.goTask(person.name)}</p>
          <Prose text={person.part} className="cp-pipes__gopart" />
        </section>
      )}
      {person.script && (
        <section className="cp-pipes__gotext">
          <p className="cp-pipes__golabel">{words.goTask(person.name)}</p>
          <pre className="cp-pipes__command">{person.script}</pre>
        </section>
      )}
      <input className="cp-pipes__goword" value={word} maxLength={2000} placeholder={own.goWord(person.name)} aria-label={own.goWord(person.name)} onChange={(e) => setWord(e.target.value)}
        onKeyDown={(e) => { if (e.key === 'Enter' && !e.nativeEvent.isComposing) { e.preventDefault(); go(); } }} />
      <div className="cp-pipes__goactions">
        {previous && back && canSendBack(back) && <button type="button" className="cp-button" onClick={() => { sendBackTeamMember(run.id, previous.id, word); setWord(''); }}><TurnLeftIcon />{own.sendBackTo(previous.name)}</button>}
        <button type="button" className="cp-button" title={own.noGoHint} onClick={() => { approveTeamMember(run.id, person.id, word, false); setWord(''); }}>{own.noGo}</button>
        <button type="button" className="cp-button cp-pipes__go-main" data-variant="primary" onClick={go}><PlayIcon />{t.teams.flow.go}</button>
      </div>
    </div>
  );
}

function GroupComposer({ run, people, sessions, attachments, asked, onAsked }: { run: TeamRun; people: Person[]; sessions: Readonly<Record<string, SessionInfo>>; attachments: Attachments; /** a text put in the field from the panel beside, each time another one */ asked: { text: string } | null; onAsked: () => void }) {
  const send = useSessions((s) => s.send);
  const reopenTeamRun = useSessions((s) => s.reopenTeamRun);
  const writes = useCan('teamSay'), reopens = useCan('reopenTeamRun');
  const [text, setText] = useState('');
  const field = useRef<HTMLTextAreaElement>(null);
  const words = t.teams.salon;
  const composer = t.composer.composer;
  const mentionable = useMemo<Mentionable[]>(() => people.flatMap((person) => {
    const own = person.sessionId ? sessions[person.sessionId] : undefined;
    return own ? [{ name: person.name, session: { ...own, name: person.name, title: person.name, tags: [] }, detail: person.job }] : [];
  }), [people, sessions]);
  useEffect(() => {
    if (!asked) return;
    setText((typed) => (typed.trim() ? `${typed.trimEnd()}\n\n${asked.text}` : asked.text));
    field.current?.focus();
    onAsked();
  }, [asked, onAsked]);
  const ready = text.trim() !== '' && !attachments.preparing;
  const submit = () => {
    const body = text.trim();
    if (!ready) return;
    const sent = send({ t: 'teamSay', runId: run.id, text: body, ...(attachments.uploads.length ? { images: attachments.uploads } : {}), ...(attachments.files.length ? { files: attachments.files } : {}) });
    if (sent) { setText(''); attachments.clear(); }
  };
  const startCommand = () => {
    const input = field.current;
    if (!input) return;
    input.focus();
    input.setSelectionRange(0, 0);
    if (!text.startsWith('/')) document.execCommand('insertText', false, '/');
  };
  const mention = () => {
    const input = field.current;
    if (!input) return;
    input.focus();
    input.setSelectionRange(text.length, text.length);
    document.execCommand('insertText', false, text === '' || /\s$/.test(text) ? '@' : ' @');
  };
  if (run.ended) {
    return (
      <div className="cp-salon__ended">
        <span>{composer.groupEnded}</span>
        {reopens && <button type="button" className="cp-button" data-size="small" onClick={() => reopenTeamRun(run.id)}><ResetIcon />{words.reopen}</button>}
      </div>
    );
  }
  if (!writes) return null;
  return (
    <form className="cp-composer cp-salon__composer" {...attachments.dropTarget} onSubmit={(e) => { e.preventDefault(); submit(); }}>
      <AttachmentStrip attachments={attachments} />
      <CommandField
        ref={field} id={`group-field-${run.id}`} label={words.send} value={text} onChange={setText} onSubmit={submit} onPaste={attachments.onPaste}
        placeholder={composer.groupPlaceholder} cwd={run.crew?.cwd} people={mentionable} {...(run.leadSessionId ? { paths: { sessionId: run.leadSessionId } } : {})}
      />
      <div className="cp-composer__actions">
        <div className="cp-composer__tools">
          <AddMenu attachments={attachments} onCommands={startCommand} onMention={mention} />
        </div>
        <Tooltip text={composer.send}>
          <button type="submit" className="cp-composer__send" aria-label={composer.send} disabled={!ready}><SendUpIcon /></button>
        </Tooltip>
      </div>
    </form>
  );
}
