import { Activity, lazy, memo, Suspense, use, useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import { providerCan, type SessionInfo } from '../../shared/protocol.ts';
import { LEAD } from '../../shared/teams.ts';
import { Tooltip } from '../design/Tooltip.tsx';
import { t } from '../i18n/index.ts';
import { drivesBrowser } from '../state/browser.ts';
import { buildFeed, claudePageLinks, lastNewPage, publishedPages } from '../state/feed.ts';
import { isRunning, stateLabel } from '../state/labels.ts';
import { useMedia } from '../lib/media.ts';
import { readPreference, writePreference } from '../lib/preferences.ts';
import { BackgroundTasks } from './BackgroundTasks.tsx';
import { displayName, attentionKind, isPaused, isWorking } from '../state/queue.ts';
import { type PanelView, useSessions } from '../state/sessions.ts';
import { useTerminals } from '../state/terminals.ts';
import { machineOf, windowAsks } from '../state/machines.ts';
import { DropOverlay } from './Attachments.tsx';
import { AsidePanel } from './AsidePanel.tsx';
import { BrowserView } from './BrowserView.tsx';
import { SimulatorView } from './SimulatorView.tsx';
import { ComputerView } from './ComputerView.tsx';
import { ComputerCard } from './ComputerCard.tsx';
import { hasComputerTab, tabSignal } from '../state/computer.ts';
import { SessionPin } from './SessionFace.tsx';
import { ResizeHandle } from './ResizeHandle.tsx';
import { useGit } from '../state/git.ts';
import { GitCode } from './GitCode.tsx';
import { GitPanel, useGitCount, useGitState } from './GitPanel.tsx';
import { LineCounts } from './LineCounts.tsx';
import { ContextView, McpView, UsageView } from './ClaudeViews.tsx';
import { Composer } from './Composer.tsx';
import { ContextMenu, useContextMenu } from './ContextMenu.tsx';
import { CodeRunContext } from './copyCode.ts';
import { INTERACTIVE, WindowDragContext } from './useWindowDrag.ts';
import { Feed, type Subagent } from './Feed.tsx';
import { FilesView } from './FilesView.tsx';
import { AgentsPanel, ChipLine, SessionTabs, WorkTabs } from './SessionTabs.tsx';
import { TeamBar } from './TeamBar.tsx';
import { RunFlowView, TeamSalon } from './TeamSalon.tsx';
import { useRoomy, useSplitShare } from './useRoomy.ts';
import { BackIcon, BranchIcon, ChevronLeftIcon, DiffIcon, CloseIcon, PanelRightIcon, MaximizeIcon, MinimizeIcon, MoreIcon, KeyIcon, PopOutIcon, PinIcon, PutBackIcon, UnpinIcon, SearchIcon, ShieldOffIcon, FailedIcon } from './Icons.tsx';
import { putBack } from '../net/out.ts';
import { PullRequestPill } from './PullRequestBadge.tsx';
import { useKeepOnTop } from './OutControls.tsx';
import { PermissionPrompt } from './PermissionPrompt.tsx';
import { PagesView } from './PagesView.tsx';
import { QuestionPrompt } from './QuestionPrompt.tsx';
import { useShortcutText } from './useShortcut.ts';
import { SecretPrompt, SecretsDialog } from './SecretPrompt.tsx';
import { SessionMenuItems, useLeaving, type Leaving } from './SessionMenu.tsx';
import { useAttachments } from './useAttachments.ts';
import { useCan } from './useCan.ts';
import { useHasSimulator } from './useSimulator.ts';
import { usePhone } from '../lib/phone.ts';
import { useDismiss } from './useDismiss.ts';
import { useMenuBelow } from './useMenuBelow.ts';
import { TagEditor } from './TagEditor.tsx';
import { SessionTitle } from './SessionTitle.tsx';
import { FibreLine } from './Fibre.tsx';
import { MachineAwayLine, MachineBadge, useReach } from './MachineBadge.tsx';

const NO_EVENTS: never[] = [];
const COMPACT_CHIPS = '(max-width: 84.5rem)';
const isSideView = (view: PanelView, team: boolean) => view === 'changes' || view === 'files' || view === 'browser' || view === 'simulator' || view === 'computer' || view === 'pages' || view === 'agents' || (view === 'flow' && team);

const TerminalDrawer = lazy(() => import('./TerminalPanel.tsx').then((module) => ({ default: module.TerminalDrawer })));

/** The session's integrated terminal, while its panel is open (src/state/terminals.ts) and its computer has one. */
function TerminalSlot({ sessionId }: { sessionId: string }) {
  // a machine has its own terminal, whatever this computer's server can do
  const shown = useTerminals((s) => s.shown[sessionId] === true && (s.available || machineOf(sessionId) !== null));
  return shown ? <Suspense fallback={null}><TerminalDrawer sessionId={sessionId} /></Suspense> : null;
}

/**
 * What a session's head keeps out of sight, so it has room for its name: zoom (also a double click on the head), taking
 * it out, search, Remote Control, rest, switch off. `zoom` and `popOut` are absent where they do not apply.
 */
function SessionHeadItems({ close, session, searchOpen, onSearch, onKeys, onLeave, onRename, zoom, popOut, detached = false }: { close: () => void; session: SessionInfo; searchOpen: boolean; onSearch: () => void; onKeys: () => void; onLeave: (leaving: Leaving) => void; onRename: () => void; zoom?: { zoomed: boolean; toggle: () => void }; popOut?: () => void; detached?: boolean }) {
  const words = t.session.detail;
  const searchKeys = useShortcutText('threadSearch');
  const pick = (action: () => void) => () => { action(); close(); };
  const keys = useCan('secrets');
  const keepOnTop = useKeepOnTop();
  return (
          <SessionMenuItems
            session={session} close={close} onRename={onRename} onLeave={onLeave}
            find={<button type="button" role="menuitem" onClick={pick(onSearch)}><SearchIcon />{searchOpen ? words.searchClose : words.search}<kbd className="cp-kbd">{searchKeys}</kbd></button>}
            keys={keys && <button type="button" role="menuitem" title={words.keysTitle} onClick={pick(onKeys)}><KeyIcon />{words.keys}{session.secrets?.length ? <span className="cp-detail__menu-count">{session.secrets.length}</span> : null}</button>}
            view={(
              <>
                {zoom && <button type="button" role="menuitem" title={zoom.zoomed ? words.unzoomTitle : undefined} onClick={pick(zoom.toggle)}>{zoom.zoomed ? <MinimizeIcon /> : <MaximizeIcon />}{zoom.zoomed ? words.unzoom : words.zoom}</button>}
                {popOut && <button type="button" role="menuitem" onClick={pick(popOut)}><PopOutIcon />{t.common.out.popOut}</button>}
                {detached && keepOnTop.onTop !== null && <button type="button" role="menuitem" onClick={pick(keepOnTop.toggle)}>{keepOnTop.onTop ? <UnpinIcon /> : <PinIcon />}{keepOnTop.onTop ? t.common.out.unpin : t.common.out.pin}</button>}
                {detached && <button type="button" role="menuitem" onClick={pick(() => putBack({ kind: 'session', sessionId: session.id }))}><PutBackIcon />{t.common.out.putBack}</button>}
              </>
            )}
          />
  );
}

function SessionMenu({ items }: { items: (close: () => void) => ReactNode }) {
  const [open, setOpen] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  const menu = useRef<HTMLDivElement>(null);
  const close = useCallback(() => setOpen(false), []);
  useDismiss(open, box, close);
  useMenuBelow(open, box, menu);
  const words = t.session.detail;
  return (
    <div className="cp-detail__more" ref={box}>
      <Tooltip text={words.more}>
        <button type="button" className="cp-icon-button" aria-expanded={open} aria-haspopup="menu" aria-label={words.more} onClick={() => setOpen(!open)}><MoreIcon /></button>
      </Tooltip>
      {open && (
        <div ref={menu} className="cp-detail__menu" popover="manual" role="menu" aria-label={words.more}>
          {items(close)}
        </div>
      )}
    </div>
  );
}
const NO_DRAFTS: Readonly<Record<string, string>> = {};
const RING = 2 * Math.PI * 5;

function PlanRing({ done, total }: { done: number; total: number }) {
  return (
    <svg className="cp-plan-ring" viewBox="0 0 14 14" aria-hidden="true">
      <circle cx="7" cy="7" r="5" />
      <circle cx="7" cy="7" r="5" data-part="done" strokeDasharray={`${(RING * done) / total} ${RING}`} />
    </svg>
  );
}

/**
 * One open session over the room. Several can be open side by side (see Stack): the one the user is in
 * (`selectedId`) is `active`, and only it shows the search bar and the views other than the thread; one can be zoomed.
 */
/**
 * Kept from being drawn again while a window is carried or resized: only its own session changes it. `detached`: alone
 * in a window taken out of Open Space (OutApp), which closing it closes.
 */
export const Detail = memo(function Detail({ sessionId, detached = false }: { sessionId: string; detached?: boolean }) {
  const runId = useSessions((s) => s.sessions[sessionId]?.team?.runId);
  const salon = useSessions((s) => !!runId && (s.teamView[runId] ?? 'salon') === 'salon' && s.teams.runs.some((run) => run.id === runId));
  return salon ? <TeamSalon sessionId={sessionId} detached={detached} /> : <SessionDetail sessionId={sessionId} detached={detached} />;
});

const SessionDetail = memo(function SessionDetail({ sessionId, detached = false }: { sessionId: string; detached?: boolean }) {
  const active = useSessions((s) => s.selectedId === sessionId);
  const phone = usePhone();
  const session = useSessions((s) => s.sessions[sessionId]);
  const events = useSessions((s) => s.logs[sessionId]) ?? NO_EVENTS;
  const loaded = useSessions((s) => s.logLoaded[sessionId] === true);
  const drafts = useSessions((s) => s.partials[sessionId]) ?? NO_DRAFTS;
  const send = useSessions((s) => s.send);
  const focus = useSessions((s) => s.focus);
  const closeOpen = useSessions((s) => s.closeOpen);
  const popOut = useSessions((s) => s.popOut);
  // an agent of a running pipeline goes back to its group's conversation, in the same window (TeamBar's back); any other session closes
  const runOfAgent = useSessions((s) => (session?.team && session.team.member !== LEAD ? s.teams.runs.find((run) => run.id === session.team!.runId) : undefined));
  const hide = detached ? () => window.close()
    : runOfAgent ? () => useSessions.getState().teamTab(runOfAgent.id, sessionId, null, runOfAgent.leadSessionId ?? sessionId)
    : () => closeOpen(sessionId);
  const several = useSessions((s) => s.openIds.length > 1);
  const zoomed = useSessions((s) => s.zoomedId === sessionId);
  const headMenu = useContextMenu<string>();
  const zoom = useSessions((s) => s.zoom);
  const toggleZoom = () => zoom(zoomed ? null : sessionId);
  // its title bar carries it elsewhere in the stack
  const carry = use(WindowDragContext);
  const searchOpen = useSessions((s) => s.searchOpen) && active;
  const openSearch = useSessions((s) => s.openSearch);
  const seen = useSessions((s) => s.seen);
  const feed = useMemo(() => buildFeed(events), [events]);
  const pages = useMemo(() => publishedPages(feed.items, sessionId), [feed, sessionId]);
  const agents = useMemo(() => feed.items.filter((item): item is Subagent => item.kind === 'subagent'), [feed]);
  // its agent is at work in its browser: the chip says so, and the view shows who drives
  const running = !!session && isRunning(session);
  const driving = useMemo(() => running && drivesBrowser(feed.items), [feed, running]);
  const changes = useSessions((s) => s.changes[sessionId]);
  const live = useSessions((s) => s.connection === 'live');
  const askedView = useSessions((s) => (active ? s.panelView : (s.keptViews[sessionId] ?? 'thread')));
  // a view a linked phone may no longer open (the desktop took the files back) gives way to the thread
  const browsesFiles = useCan('listFolder'), inspects = useCan('inspect') && providerCan(session?.provider, 'views');
  const simulates = useHasSimulator(session);
  const computerTab = useSessions((s) => !!session && hasComputerTab(s.computerSupport, session));
  const signal = useSessions((s) => tabSignal(s.computers[sessionId]));
  const computer = computerTab ? signal : undefined;
  const computerCard = useSessions((s) => s.computers[sessionId]?.card);
  const chosenView = (askedView === 'computer' && !computerTab) || (askedView === 'simulator' && !simulates) || (askedView === 'files' && !browsesFiles) || ((askedView === 'mcp' || askedView === 'context' || askedView === 'usage') && !inspects) ? 'thread' : askedView;
  const showPanel = useSessions((s) => s.showPanel);
  const panel = useRef<HTMLElement>(null);
  const roomy = useRoomy(panel, true, Boolean(session));
  const team = useSessions((s) => (session?.team ? s.teams.runs.some((run) => run.id === session.team!.runId) : false));
  const [sideView, setSideView] = useState<PanelView>('changes');
  const [panelClosed, setPanelClosed] = useState(() => readPreference<boolean>('panelClosed', false));
  const keepPanelClosed = (closed: boolean) => { writePreference('panelClosed', closed); setPanelClosed(closed); };
  const beside = roomy;
  const panelView = beside && chosenView === 'thread' && !panelClosed ? sideView : chosenView;
  const side = isSideView(panelView, team);
  const split = beside && side;
  useEffect(() => { if (side) setSideView(panelView); }, [side, panelView]);
  useEffect(() => { if (beside && isSideView(chosenView, team) && panelClosed) { writePreference('panelClosed', false); setPanelClosed(false); } }, [beside, chosenView, team, panelClosed]);
  const closePanel = () => { keepPanelClosed(true); showPanel('thread'); };
  const narrowScreen = useMedia(COMPACT_CHIPS);
  const showPage = useSessions((s) => s.showPage);
  // a page the session publishes, or a claude.ai link the user sends, opens beside the conversation when the window has
  // room for both; those already there when it loads stay listed
  const shared = useMemo(() => lastNewPage(feed.items), [feed]);
  const sharedSeen = useRef<number | null | undefined>(undefined);
  useEffect(() => {
    if (!loaded) return;
    const id = shared?.id ?? null;
    if (sharedSeen.current === undefined || id === null || id === sharedSeen.current) { sharedSeen.current = id; return; }
    sharedSeen.current = id;
    if (shared && beside) showPage(sessionId, shared.url);
  }, [shared, loaded, beside, sessionId, showPage]);
  const splitter = useSplitShare();
  const gitCount = useGitCount(session);
  const openCode = useGit((s) => s.open[sessionId]);
  const gitMoved = useGit((s) => s.stale[sessionId]);
  useGitState(session, beside);
  // what it changed, asked again at the end of each of its turns and when a sub-agent comes or goes
  const turns = session?.turns, helpers = session?.subagents.length, isolated = !!session?.worktree;
  const branches = useCan('branch'), keys = useCan('secrets');
  // a machine's is asked once it has spoken to this page, and again after each cut
  const reach = useReach(session?.machine);
  // a branch may change outside its turns too (a commit from the terminal): looked at again when the window opens;
  // `helpers` asks again when a sub-agent comes or goes
  useEffect(() => {
    if (!live) return;
    for (const message of windowAsks(sessionId, { reach, turns, branch: isolated && branches })) send(message);
  }, [sessionId, live, reach, turns, helpers, isolated, branches, gitMoved, send]);
  const openBranches = useSessions((s) => s.openBranches);
  const [editing, setEditing] = useState<'name' | null>(null);
  const { leave, dialog } = useLeaving(hide);
  const secretsOpen = useSessions((s) => (s.secretsOpen?.sessionId === session.id ? s.secretsOpen : null));
  const openSecrets = useSessions((s) => s.openSecrets);
  const fillDraft = useSessions((s) => s.fillDraft);
  // the sub-agent whose thread is shown, null for the conversation
  const [agent, setAgent] = useState<string | null>(null);
  // the pictures of the next message: dropped anywhere on the panel, pasted or picked in the composer (App keys the
  // panel by session, so another session starts without them)
  const attachments = useAttachments(sessionId);
  if (!session) return null;

  const back = () => showPanel('thread');
  const [first, ...others] = session.permissions;
  const tags = session.tags ?? [];
  const setTags = (next: string[]) => send({ t: 'tags', sessionId: session.id, tags: next });
  const shownName = displayName(session).slice(0, 40);
  const field = () => (
    <form className="cp-detail__edit" data-kind="name" onSubmit={(e) => {
      e.preventDefault();
      const value = String(new FormData(e.currentTarget).get('value') ?? '').trim();
      if (value && value !== shownName) send({ t: 'rename', sessionId: session.id, name: value });
      setEditing(null);
    }}>
      <label className="cp-sr-only" htmlFor="name-field">{t.session.detail.newName}</label>
      <input
        id="name-field" name="value" autoFocus defaultValue={shownName} maxLength={40}
        onBlur={() => setEditing(null)} onKeyDown={(e) => { if (e.key === 'Escape') { e.stopPropagation(); setEditing(null); } }}
      />
    </form>
  );

  let sideContent = panelView === 'flow' ? <RunFlowView sessionId={session.id} />
    : panelView === 'browser' ? <BrowserView session={session} />
    : panelView === 'simulator' ? <SimulatorView session={session} onCapture={(file) => attachments.add([file])} onAsk={(text) => fillDraft(session.id, text)} onFiles={() => showPanel('files')} />
    : panelView === 'pages' ? <PagesView session={session} pages={pages} />
    : panelView === 'files' ? <FilesView session={session} />
    : panelView === 'agents' ? <AgentsPanel agents={agents} onOpen={(agentId) => { setAgent(agentId); if (!split) back(); }} />
    : <GitPanel session={session} center={split} />;
  if (panelView === 'computer') sideContent = <ComputerView session={session} />;
  const planLabel = t.session.detail.plan(feed.plan.filter((item) => item.status === 'completed').length, feed.plan.length);
  const asidePanel = <CodeRunContext value={session.id}><AsidePanel session={session} /></CodeRunContext>;
  const bottom = (
    <>
      <MachineAwayLine session={session} />
      {first && (first.secrets ? <SecretPrompt key={first.requestId} sessionId={session.id} prompt={first} />
        : first.questions ? <QuestionPrompt key={first.requestId} sessionId={session.id} prompt={first} session={session} />
        : <PermissionPrompt key={first.requestId} sessionId={session.id} prompt={first} more={others.length} session={session} />)}
      {/* the Mac apps view holds the card itself */}
      {computerCard && panelView !== 'computer' && <ComputerCard key={computerCard.id} session={session} card={computerCard} />}
      <Composer key={session.id} session={session} attachments={attachments} />
    </>
  );
  const tabs = <SessionTabs session={session} view={panelView} pages={pages.length} driving={driving} computer={computer} agents={agents} agent={agent} setAgent={setAgent} flow={team} changes={gitCount ?? changes?.files.length ?? 0} />;
  const working = (isWorking(session) && !isPaused(session)) || undefined;
  const headItems = (close: () => void) => (
            <SessionHeadItems close={close} session={session} searchOpen={searchOpen} onSearch={() => openSearch(!searchOpen)} onKeys={() => openSecrets(session.id)} onLeave={(leaving) => leave(session, leaving)} onRename={() => setEditing('name')}
              zoom={several ? { zoomed, toggle: toggleZoom } : undefined} popOut={detached || phone ? undefined : () => popOut({ kind: 'session', sessionId: session.id })} detached={detached}
            />
  );
  const headTriggers = headMenu.triggers('head');
  return (
    <aside
      ref={panel} className="cp-detail" data-active={active} data-working={working} data-view={panelView} data-split={split || undefined} data-attention={attentionKind(session, seen) ?? undefined} aria-label={t.session.detail.label(displayName(session))} {...attachments.dropTarget}
      onPointerDownCapture={() => focus(session.id)} onFocusCapture={() => focus(session.id)}
      onClickCapture={(event) => {
        const link = (event.target as Element).closest('.cp-prose a[href], a.cp-artifact__title');
        const url = link && claudePageLinks(link.getAttribute('href') ?? '')[0];
        // only where it can show: live in the Mac app, or Open Space's copy; elsewhere the link opens claude.ai
        const shows = !!window.openSpaceDesktop || !!pages.find((page) => page.url === url)?.copy;
        if (url && shows && !event.metaKey && !event.ctrlKey) { event.preventDefault(); event.stopPropagation(); showPage(session.id, url); }
      }}
    >
      <DropOverlay attachments={attachments} />
      {/* a double click on the head, outside its buttons, zooms it (as on a window's title bar) */}
      <header
        className="cp-detail__head" {...headTriggers} onPointerDown={(e) => { headTriggers.onPointerDown(e); if (carry && !(e.target as Element).closest(INTERACTIVE)) carry(session.id, e); }}
        onDoubleClick={(e) => { if (several && !(e.target as Element).closest('button, input, form')) toggleZoom(); }}>
        <div className="cp-detail__title">
          {!detached && (
            <button type="button" className="cp-icon-button cp-detail__back" aria-label={t.focus.back} onClick={hide}><ChevronLeftIcon /></button>
          )}
          {editing === 'name' ? field() : (
            <h2>
              <SessionPin session={session} label={stateLabel(session, attentionKind(session, seen))} />
              <span className="cp-detail__name" title={t.session.detail.renameHint} onDoubleClick={(e) => { e.stopPropagation(); setEditing('name'); }}><SessionTitle session={session} className="cp-detail__name-text" /></span>
              {session.untrusted && <span className="cp-detail__untrusted" role="img" aria-label={t.session.detail.untrusted} title={t.session.detail.untrustedTitle}><ShieldOffIcon /></span>}
            </h2>
          )}
          <MachineBadge session={session} since={false} />
          <span className="cp-detail__tags"><TagEditor tags={tags} onChange={setTags} id={session.id} suggested={session.suggestedTag} onDropSuggested={() => send({ t: 'dismissSuggestedTag', sessionId: session.id })} /></span>
          <ChipLine compact={several || narrowScreen}>
            {[
              session.pullRequests?.length ? <PullRequestPill key="pr" session={session} /> : null,
              changes && changes.added + changes.removed > 0 ? (
                <button
                  key="changes" type="button" className="cp-changes-chip" aria-pressed={panelView === 'changes'} title={`${t.session.changes.lineCounts(changes.added, changes.removed)}. ${t.session.detail.changesTitle}`}
                  onClick={() => showPanel(panelView === 'changes' ? 'thread' : 'changes')}
                >
                  <span className="cp-detail__chip-label"><DiffIcon />{t.focus.tabs.changes}</span><LineCounts short added={changes.added} removed={changes.removed} />
                </button>
              ) : null,
              session.worktree ? (
                <button key="branch" type="button" className="cp-branch-pill" title={t.branches.pill(session.worktree.branch, session.worktree.base)} onClick={() => openBranches(session.worktree?.home ?? session.cwd, session.machine)}>
                  <BranchIcon /><span className="cp-branch-pill__name">{session.worktree.branch}</span>
                </button>
              ) : null,
              feed.plan.length > 0 ? (
                <details key="plan" className="cp-plan">
                  <summary title={planLabel} aria-label={planLabel}><PlanRing done={feed.plan.filter((item) => item.status === 'completed').length} total={feed.plan.length} />{feed.plan.filter((item) => item.status === 'completed').length}/{feed.plan.length}</summary>
                  <ul>{feed.plan.map((item) => <li key={item.text} data-status={item.status}>{item.text}</li>)}</ul>
                </details>
              ) : null,
              keys && session.secrets ? (
                <button key="keys" type="button" className="cp-changes-chip" title={t.session.detail.keysTitle} onClick={() => openSecrets(session.id)}><KeyIcon /><span className="cp-detail__chip-label">{t.session.detail.keys}</span><span className="cp-detail__chip-count">{session.secrets.length}</span></button>
              ) : null,
              session.background?.length ? <BackgroundTasks key="background" sessionId={session.id} tasks={session.background} /> : null,
            ]}
          </ChipLine>
          {!split && tabs}
          <div className="cp-detail__controls">
            {beside && !split && (
              <Tooltip text={t.focus.panelOpen}>
                <button type="button" className="cp-icon-button" aria-label={t.focus.panelOpen} onClick={() => { keepPanelClosed(false); showPanel(sideView); }}><PanelRightIcon /></button>
              </Tooltip>
            )}
            <SessionMenu items={headItems} />
            <Tooltip text={detached ? t.common.out.close : t.session.detail.hide}>
              <button type="button" className="cp-icon-button cp-detail__hide" aria-label={detached ? t.common.out.close : t.session.detail.hide} onClick={hide}><CloseIcon /></button>
            </Tooltip>
          </div>
        </div>
        {headMenu.menu && <ContextMenu key={headMenu.menu.id} menu={headMenu.menu} label={displayName(session)} onClose={headMenu.close}>{headItems(headMenu.close)}</ContextMenu>}
        {dialog}
        {secretsOpen && <SecretsDialog session={session} name={secretsOpen.name} onClose={() => openSecrets(null)} />}
        {session.error && <p className="cp-detail__error" role="alert"><FailedIcon /><span>{session.error}</span></p>}
        {working && <FibreLine />}
      </header>
      {session.team && <TeamBar session={session} />}
      {split ? (
        <div ref={splitter.box} className="cp-detail__split" style={splitter.style}>
          <div className="cp-detail__thread">
            {agent && <button type="button" className="cp-button cp-detail__agent-back" data-variant="quiet" onClick={() => setAgent(null)}><BackIcon />{t.focus.tabs.thread}</button>}
            {openCode && <GitCode session={session} open={openCode} />}
            <Activity mode={openCode ? 'hidden' : 'visible'}>
            <CodeRunContext value={session.id}>
              <Feed feed={feed} sessionId={session.id} loading={!loaded} speaker={displayName(session)} working={isRunning(session) && session.state !== 'perm'} drafts={drafts} agent={agent} setAgent={setAgent} />
            </CodeRunContext>
            </Activity>
            {asidePanel}
            {bottom}
          </div>
          <section className="cp-work" aria-label={t.focus.panelTabs}>
            <WorkTabs session={session} view={panelView} pages={pages.length} driving={driving} computer={computer} agents={agents} flow={team} changes={gitCount ?? changes?.files.length ?? 0} onClose={closePanel} />
            {sideContent}
          </section>
          <ResizeHandle className="cp-detail__splitter" label={t.session.detail.resizeSplit} onMove={splitter.onMove} onEnd={splitter.onEnd} onReset={splitter.onReset} />
        </div>
      ) : side ? sideContent
        : panelView === 'mcp' ? <McpView sessionId={session.id} cwd={session.cwd} onBack={back} />
          : panelView === 'context' ? <ContextView sessionId={session.id} onBack={back} />
            : panelView === 'usage' ? <UsageView sessionId={session.id} onBack={back} />
              : (
                <CodeRunContext value={session.id}>
                  <Feed feed={feed} sessionId={session.id} loading={!loaded} speaker={displayName(session)} working={isRunning(session) && session.state !== 'perm'} drafts={drafts} agent={agent} setAgent={setAgent} />
                </CodeRunContext>
              )}
      {/* at the bottom, by the field, as in Claude Code */}
      {!split && asidePanel}
      {!split && bottom}
      {/* at the very bottom, as a drawer (VS Code's panel) */}
      <TerminalSlot sessionId={session.id} />
    </aside>
  );
});
