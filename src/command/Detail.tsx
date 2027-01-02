import { Activity, memo, use, useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import { providerCan, type SessionInfo } from '../../shared/protocol.ts';
import { LEAD } from '../../shared/teams.ts';
import { Tooltip } from '../design/Tooltip.tsx';
import { t } from '../i18n/index.ts';
import { drivesBrowser } from '../state/browser.ts';
import { buildFeed, lastNewPage, publishedPages } from '../state/feed.ts';
import { isRunning, stateLabel } from '../state/labels.ts';
import { useMedia } from '../lib/media.ts';
import { BackgroundTasks } from './BackgroundTasks.tsx';
import { displayName, attentionKind, isPaused, isWorking } from '../state/queue.ts';
import { type PanelView, useSessions } from '../state/sessions.ts';
import { windowAsks } from '../state/machines.ts';
import { DropOverlay } from './Attachments.tsx';
import { AllowedDialog } from './AllowedDialog.tsx';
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
import { ContextView, McpView, UsageView } from './ClaudeViews.tsx';
import { Composer } from './Composer.tsx';
import { ContextMenu, useContextMenu } from './ContextMenu.tsx';
import { CodeRunContext } from './copyCode.ts';
import { INTERACTIVE, WindowDragContext } from './useWindowDrag.ts';
import { Feed, type Subagent } from './Feed.tsx';
import { FilesView } from './FilesView.tsx';
import { ChipLine, PanelTabs, useWorkViews } from './SessionTabs.tsx';
import { DevServers, useServers } from './DevServers.tsx';
import { tasksBeside } from '../state/dev-servers.ts';
import { MergeQueueDialog } from './MergeQueue.tsx';
import { AgentsButton, GitButton, QueueItem, ToolsButton } from './SessionHead.tsx';
import { TeamBar } from './TeamBar.tsx';
import { TerminalSlot } from './TerminalSlot.tsx';
import { OpenTabs, useTabbed } from './OpenTabs.tsx';
import { useTabsOnTop } from './TabStrip.tsx';
import { RunFlowView, TeamSalon } from './TeamSalon.tsx';
import { useSessionDiff } from './useSessionDiff.ts';
import { useRoomy, useSplitShare } from './useRoomy.ts';
import { BackIcon, BranchIcon, ChevronLeftIcon, CloseIcon, MaximizeIcon, MinimizeIcon, MoreIcon, KeyIcon, PopOutIcon, PutBackIcon, SearchIcon, ReadyIcon, ShieldOffIcon, FailedIcon } from './Icons.tsx';
import { putBack } from '../net/out.ts';
import { PullRequestPill, TicketPill } from './PullRequestBadge.tsx';

import { Fold, summaryOf } from './Fold.tsx';
import { PermissionPrompt } from './PermissionPrompt.tsx';
import { NoticeBand } from './Notices.tsx';
import { PagesView } from './PagesView.tsx';
import { QuestionPrompt } from './QuestionPrompt.tsx';
import { RENAME_EVENT, REST_EVENT } from './shortcut-moves.ts';
import { useShortcutText } from './useShortcut.ts';
import { SecretPrompt, SecretsDialog } from './SecretPrompt.tsx';
import { SessionMenuItems, useLeaving, type Leaving } from './SessionMenu.tsx';
import { useReturnedFiles } from './useReturnedFiles.ts';
import { useAttachments } from './useAttachments.ts';
import { useCan } from './useCan.ts';
import { useClaudePageLinks } from './useClaudePageLinks.ts';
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
const isSideView = (view: PanelView, team: boolean) => view === 'changes' || view === 'files' || view === 'browser' || view === 'simulator' || view === 'computer' || view === 'pages' || (view === 'flow' && team);

/**
 * What a session's head keeps out of sight, so it has room for its name: zoom (also a double click on the head), taking
 * it out, search, Remote Control, rest, switch off. `zoom` and `popOut` are absent where they do not apply.
 */
function SessionHeadItems({ close, session, searchOpen, onSearch, onKeys, onAllowed, onLeave, onRename, zoom, popOut, detached = false }: { close: () => void; session: SessionInfo; searchOpen: boolean; onSearch: () => void; onKeys: () => void; onAllowed: () => void; onLeave: (leaving: Leaving) => void; onRename: () => void; zoom?: { zoomed: boolean; toggle: () => void }; popOut?: () => void; detached?: boolean }) {
  const words = t.session.detail;
  const searchKeys = useShortcutText('threadSearch');
  const pick = (action: () => void) => () => { action(); close(); };
  const keys = useCan('secrets');
  const forgets = useCan('forgetAllowed', session);
  const allowed = forgets ? session.alwaysAllowed?.length ?? 0 : 0;
  return (
          <SessionMenuItems
            session={session} close={close} onRename={onRename} onLeave={onLeave}
            find={<button type="button" role="menuitem" onClick={pick(onSearch)}><SearchIcon />{searchOpen ? words.searchClose : words.search}<kbd className="cp-kbd">{searchKeys}</kbd></button>}
            keys={(keys || allowed > 0) && (
              <>
                {keys && <button type="button" role="menuitem" title={words.keysTitle} onClick={pick(onKeys)}><KeyIcon />{words.keys}{session.secrets?.length ? <span className="cp-detail__menu-count">{session.secrets.length}</span> : null}</button>}
                {allowed > 0 && <button type="button" role="menuitem" onClick={pick(onAllowed)}><ReadyIcon />{t.composer.permission.allowed}<span className="cp-detail__menu-count">{allowed}</span></button>}
              </>
            )}
            view={(
              <>
                <QueueItem session={session} close={close} />
                {zoom && <button type="button" role="menuitem" title={zoom.zoomed ? words.unzoomTitle : undefined} onClick={pick(zoom.toggle)}>{zoom.zoomed ? <MinimizeIcon /> : <MaximizeIcon />}{zoom.zoomed ? words.unzoom : words.zoom}</button>}
                {popOut && <button type="button" role="menuitem" onClick={pick(popOut)}><PopOutIcon />{t.common.out.popOut}</button>}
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
/**
 * One open session over the room. Several can be open side by side (see Stack): the one the user is in
 * (`selectedId`) is `active`, and only it shows the search bar and the views other than the thread; one can be zoomed.
 */
/**
 * Kept from being drawn again while a window is carried or resized: only its own session changes it. `detached`: alone
 * in a window taken out of Snowkite (OutApp), which closing it closes.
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
  const inWindow = useTabbed(), onTop = useTabsOnTop();
  const inTabs = inWindow && !onTop && !detached;
  const closeWindow = useSessions((s) => s.closeWindow);
  const closeLabel = detached ? t.common.out.close : inTabs ? t.focus.openTabs.closeWindow : t.session.detail.hide;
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
  const beside = roomy;
  const panelView = chosenView;
  const side = isSideView(panelView, team);
  const [full, setFull] = useState(false);
  const [fresh, setFresh] = useState(false);
  const expanded = full && beside && side;
  const split = beside && side && !expanded;
  useEffect(() => { if (!side) setFull(false); }, [side]);
  useEffect(() => { if (panelView === 'pages') setFresh(false); }, [panelView]);
  const closePanel = () => { setFull(false); showPanel('thread'); };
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
    if (shared && split) showPage(sessionId, shared.url);
    else if (shared) setFresh(true);
  }, [shared, loaded, split, sessionId, showPage]);
  const openPageLinks = useClaudePageLinks(sessionId, pages);
  const splitter = useSplitShare();
  const gitCount = useGitCount(session);
  const diff = useSessionDiff(sessionId);
  const views = useWorkViews({ session, pages: pages.length, driving, computer, flow: team ? 'last' : undefined, changes: gitCount ?? changes?.files.length ?? 0 });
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
  const [allowedOpen, setAllowedOpen] = useState(false);
  const { leave, dialog } = useLeaving(hide);
  useEffect(() => {
    if (!session) return;
    const isMine = (event: Event) => (event as CustomEvent<string>).detail === session.id;
    const onRename = (event: Event) => { if (isMine(event)) setEditing('name'); };
    const onRest = (event: Event) => { if (isMine(event)) leave(session, 'rest'); };
    window.addEventListener(RENAME_EVENT, onRename);
    window.addEventListener(REST_EVENT, onRest);
    return () => { window.removeEventListener(RENAME_EVENT, onRename); window.removeEventListener(REST_EVENT, onRest); };
  });
  const secretsOpen = useSessions((s) => (s.secretsOpen?.sessionId === session.id ? s.secretsOpen : null));
  const openSecrets = useSessions((s) => s.openSecrets);
  const fillDraft = useSessions((s) => s.fillDraft);
  // the sub-agent whose thread is shown, null for the conversation
  const [agent, setAgent] = useState<string | null>(null);
  // the pictures of the next message: dropped anywhere on the panel, pasted or picked in the composer (App keys the
  // panel by session, so another session starts without them)
  const attachments = useAttachments(sessionId);
  useReturnedFiles(sessionId, attachments);
  const servers = useServers(sessionId);
  if (!session) return null;
  const tasks = tasksBeside(session.background ?? [], servers);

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
    : panelView === 'browser' ? <BrowserView session={session} message={{ field: session.id, attach: (file) => attachments.add([file])[0] }} />
    : panelView === 'simulator' ? <SimulatorView session={session} message={{ field: session.id, attach: (file) => attachments.add([file])[0] }} onCapture={(file) => attachments.add([file])} onAsk={(text) => fillDraft(session.id, text)} onFiles={() => showPanel('files')} />
    : panelView === 'pages' ? <PagesView session={session} pages={pages} />
    : panelView === 'files' ? <FilesView session={session} />
    : <GitPanel session={session} center={split} />;
  if (panelView === 'computer') sideContent = <ComputerView session={session} />;
  const asidePanel = <CodeRunContext value={session.id}><AsidePanel session={session} /></CodeRunContext>;
  const bottom = (
    <div className="cp-dock">
      <MachineAwayLine session={session} />
      {first && <Fold key={`fold-${first.requestId}`} mark={<SessionPin session={session} />} {...summaryOf(first)} />}
      {first && (first.secrets ? <SecretPrompt key={first.requestId} sessionId={session.id} prompt={first} />
        : first.questions ? <QuestionPrompt key={first.requestId} sessionId={session.id} prompt={first} session={session} />
        : <PermissionPrompt key={first.requestId} sessionId={session.id} prompt={first} more={others.length} session={session} />)}
      {/* the Mac apps view holds the card itself */}
      {computerCard && panelView !== 'computer' && <Fold key={`fold-${computerCard.id}`} title={t.computer.card.ask.use(computerCard.app.name)} about={t.computer.card.reasons[computerCard.reason]} />}
      {computerCard && panelView !== 'computer' && <ComputerCard key={computerCard.id} session={session} card={computerCard} />}
      <Composer key={session.id} session={session} plan={feed.plan} items={feed.items} attachments={attachments} />
    </div>
  );
  const canZoom = several && !phone;
  const panelTabs = (
    <PanelTabs
      sessionId={session.id} view={panelView} views={views} onBack={split ? undefined : closePanel} onClose={split ? closePanel : undefined} expanded={expanded || (canZoom && zoomed)}
      onExpand={canZoom ? toggleZoom : beside ? () => setFull(!full) : undefined}
    />
  );
  const agentBack = agent && <button type="button" className="cp-button cp-detail__agent-back" data-variant="quiet" onClick={() => setAgent(null)}><BackIcon />{t.focus.panelChat}</button>;
  const working = (isWorking(session) && !isPaused(session)) || undefined;
  const headItems = (close: () => void) => (
            <SessionHeadItems close={close} session={session} searchOpen={searchOpen} onSearch={() => openSearch(!searchOpen)} onKeys={() => openSecrets(session.id)} onAllowed={() => setAllowedOpen(true)} onLeave={(leaving) => leave(session, leaving)} onRename={() => setEditing('name')}
              zoom={several ? { zoomed, toggle: toggleZoom } : undefined} popOut={detached || phone ? undefined : () => popOut({ kind: 'session', sessionId: session.id })} detached={detached}
            />
  );
  const headTriggers = headMenu.triggers('head');
  const untrusted = session.untrusted && <span className="cp-detail__untrusted" role="img" aria-label={t.session.detail.untrusted} title={t.session.detail.untrustedTitle}><ShieldOffIcon /></span>;
  const tagEditor = <span className="cp-detail__tags"><TagEditor tags={tags} onChange={setTags} id={session.id} suggested={session.suggestedTag} onDropSuggested={() => send({ t: 'dismissSuggestedTag', sessionId: session.id })} /></span>;
  const chips = [
    session.ticket ? <TicketPill key="ticket" session={session} /> : null,
    session.pullRequests?.length ? <PullRequestPill key="pr" session={session} /> : null,
    session.worktree && (several || phone) ? (
      <button key="branch" type="button" className="cp-branch-pill" title={session.worktree.settingUp ? t.branches.settingUp(session.worktree.branch) : t.branches.pill(session.worktree.branch, session.worktree.base)} aria-busy={session.worktree.settingUp} onClick={() => openBranches(session.worktree?.home ?? session.cwd, session.machine)}>
        {session.worktree.settingUp ? <span className="cp-git-spin" aria-hidden="true" /> : <BranchIcon />}<span className="cp-branch-pill__name">{session.worktree.branch}</span>
      </button>
    ) : null,
    keys && session.secrets ? (
      <button key="keys" type="button" className="cp-changes-chip" title={t.session.detail.keysTitle} onClick={() => openSecrets(session.id)}><KeyIcon /><span className="cp-detail__chip-label">{t.session.detail.keys}</span><span className="cp-detail__chip-count">{session.secrets.length}</span></button>
    ) : null,
    servers.length ? <DevServers key="servers" session={session} servers={servers} /> : null,
    tasks.length ? <BackgroundTasks key="background" sessionId={session.id} tasks={tasks} /> : null,
  ];
  const status = (
    <div className="cp-detail__status">
      {!team && <AgentsButton agents={agents} onAgent={(agentId) => { setAgent(agentId); if (!split) closePanel(); }} />}
      <GitButton sessionId={session.id} open={panelView === 'changes'} onToggle={() => { if (panelView === 'changes') closePanel(); else showPanel('changes'); }} />
    </div>
  );
  const controls = (
    <div className="cp-detail__controls">
      <ToolsButton sessionId={session.id} view={panelView} views={views} fresh={fresh} onOpen={() => setFresh(false)} />
      <SessionMenu items={headItems} />
      {(detached || several || !inWindow) && (
        <Tooltip text={closeLabel}>
          <button type="button" className="cp-icon-button cp-detail__hide" aria-label={closeLabel} onClick={inTabs ? () => closeWindow(session.id) : hide}><CloseIcon /></button>
        </Tooltip>
      )}
    </div>
  );
  // in tabs, what a session says of itself is on the bar, under it in a narrow window; only when it says something
  const said = tags.length > 0 || !!session.suggestedTag || !!session.untrusted || !!session.machine || chips.some(Boolean);
  return (
    <aside
      ref={panel} className="cp-detail" data-active={active} data-working={working} data-view={panelView} data-split={split || undefined} data-attention={attentionKind(session, seen) ?? undefined} aria-label={t.session.detail.label(displayName(session))} {...attachments.dropTarget}
      onPointerDownCapture={() => focus(session.id)} onFocusCapture={() => focus(session.id)}
      onClickCapture={openPageLinks}
    >
      <DropOverlay attachments={attachments} />
      {/* a double click on the head, outside its buttons, zooms it (as on a window's title bar) */}
      <header
        className="cp-detail__head" {...headTriggers} onPointerDown={(e) => { headTriggers.onPointerDown(e); if (carry && !(e.target as Element).closest(INTERACTIVE)) carry(session.id, e); }}
        onDoubleClick={(e) => { if (several && !(e.target as Element).closest('button, input, form')) toggleZoom(); }}>
        {inTabs && (
          <div className="cp-open-bar">
            <h2 className="cp-sr-only">{displayName(session)}</h2>
            {editing === 'name' ? field() : <OpenTabs sessionId={session.id} />}
            {said ? (
              <div className="cp-open-bar__said">
                {untrusted}
                <MachineBadge session={session} since={false} />
                {tagEditor}
                <ChipLine compact={several || narrowScreen}>{chips}</ChipLine>
              </div>
            ) : tagEditor}
            {status}
            {controls}
          </div>
        )}
        {!inTabs && <div className="cp-detail__title" data-crowded={(diff.files > 0 && (chips.some(Boolean) || (!team && agents.length > 0))) || undefined}>
          {!detached && (
            <button type="button" className="cp-icon-button cp-detail__back" aria-label={t.focus.back} onClick={hide}><ChevronLeftIcon /></button>
          )}
          {editing === 'name' ? field() : (
            <h2>
              <SessionPin session={session} label={stateLabel(session, attentionKind(session, seen))} />
              <span className="cp-detail__name" title={t.session.detail.renameHint} onDoubleClick={(e) => { e.stopPropagation(); setEditing('name'); }}><SessionTitle session={session} className="cp-detail__name-text" /></span>
              {untrusted}
            </h2>
          )}
          <MachineBadge session={session} since={false} />
          {tagEditor}
          <ChipLine compact={several || narrowScreen}>{chips}</ChipLine>
          {status}
          {controls}
        </div>}
        {headMenu.menu && <ContextMenu key={headMenu.menu.id} menu={headMenu.menu} label={displayName(session)} onClose={headMenu.close}>{headItems(headMenu.close)}</ContextMenu>}
        {dialog}
        <MergeQueueDialog sessionId={session.id} />
        {secretsOpen && <SecretsDialog session={session} name={secretsOpen.name} onClose={() => openSecrets(null)} />}
        {allowedOpen && <AllowedDialog session={session} onClose={() => setAllowedOpen(false)} />}
        {session.error && <p className="cp-detail__error" role="alert"><FailedIcon /><span>{session.error}</span></p>}
        {working && <FibreLine />}
      </header>
      <NoticeBand />
      {session.team && <TeamBar session={session} />}
      {split ? (
        <div ref={splitter.box} className="cp-detail__split" style={splitter.style}>
          <div className="cp-detail__thread">
            {agentBack}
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
            {panelTabs}
            {sideContent}
          </section>
          <ResizeHandle className="cp-detail__splitter" label={t.session.detail.resizeSplit} onMove={splitter.onMove} onEnd={splitter.onEnd} onReset={splitter.onReset} />
        </div>
      ) : side ? <section className="cp-work cp-detail__over" aria-label={t.focus.panelTabs}>{panelTabs}{sideContent}</section>
        : panelView === 'mcp' ? <McpView sessionId={session.id} cwd={session.cwd} onBack={back} />
          : panelView === 'context' ? <ContextView sessionId={session.id} onBack={back} />
            : panelView === 'usage' ? <UsageView sessionId={session.id} onBack={back} />
              : (
                <CodeRunContext value={session.id}>
                  {agentBack}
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
