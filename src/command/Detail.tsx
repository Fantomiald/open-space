import { lazy, memo, Suspense, use, useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { providerCan, providerName, type SessionInfo } from '../../shared/protocol.ts';
import { Tooltip } from '../design/Tooltip.tsx';
import { t } from '../i18n/index.ts';
import { drivesBrowser } from '../state/browser.ts';
import { buildFeed, claudePageLinks, lastNewPage, publishedPages } from '../state/feed.ts';
import { backgroundWork, isRunning, stateLabel } from '../state/labels.ts';
import { useMedia } from '../lib/media.ts';
import { readPreference, writePreference } from '../lib/preferences.ts';
import { BackgroundTasks } from './BackgroundTasks.tsx';
import { displayName, attentionKind, isWorking } from '../state/queue.ts';
import { type PanelView, useSessions } from '../state/sessions.ts';
import { openTerminal, useTerminals } from '../state/terminals.ts';
import { DropOverlay } from './Attachments.tsx';
import { AsidePanel } from './AsidePanel.tsx';
import { BrowserView } from './BrowserView.tsx';
import { SessionPin } from './SessionFace.tsx';
import { ResizeHandle } from './ResizeHandle.tsx';
import { ChangesView, LineCounts } from './Changes.tsx';
import { ContextView, McpView, UsageView } from './ClaudeViews.tsx';
import { Composer } from './Composer.tsx';
import { CodeRunContext } from './copyCode.ts';
import { INTERACTIVE, WindowDragContext } from './useWindowDrag.ts';
import { Feed, type Subagent } from './Feed.tsx';
import { FilesView } from './FilesView.tsx';
import { AgentsPanel, ChipLine, SessionTabs, WorkTabs } from './SessionTabs.tsx';
import { TeamBar } from './TeamBar.tsx';
import { RunFlowView, TeamSalon } from './TeamSalon.tsx';
import { useRoomy, useSplitShare } from './useRoomy.ts';
import { BackIcon, BranchIcon, CheckIcon, ChevronLeftIcon, DiffIcon, CloseIcon, PanelRightIcon, CodeIcon, DuplicateIcon, FolderIcon, FolderOpenIcon, InboxIcon, MaximizeIcon, MinimizeIcon, MoreIcon, KeyIcon, PencilIcon, PhoneIcon, PopOutIcon, PowerIcon, RestIcon, SearchIcon, ShieldOffIcon, TerminalIcon, FailedIcon } from './Icons.tsx';
import { PullRequestPill } from './PullRequestBadge.tsx';
import { OutControls } from './OutControls.tsx';
import { Modal } from './Modal.tsx';
import { PermissionPrompt } from './PermissionPrompt.tsx';
import { PagesView } from './PagesView.tsx';
import { QuestionPrompt } from './QuestionPrompt.tsx';
import { useShortcutText } from './useShortcut.ts';
import { SecretPrompt, SecretsDialog } from './SecretPrompt.tsx';
import { ProviderChip } from './StateBadge.tsx';
import { Submenu } from './Submenu.tsx';
import { IS_MAC, IS_WINDOWS } from '../lib/platform.ts';
import { SwitchOffDialog } from './SwitchOffDialog.tsx';
import { asksBeforeSwitchingOff } from '../state/worktrees.ts';
import { useAttachments } from './useAttachments.ts';
import { useCan, useCanSet } from './useCan.ts';
import { usePhone } from '../lib/phone.ts';
import { NO_SECTIONS, placementOf, placeRun, placeSession } from '../../shared/list-sections.ts';
import { useDismiss } from './useDismiss.ts';
import { useMenuBelow } from './useMenuBelow.ts';
import { TagEditor } from './TagEditor.tsx';
import { SessionTitle } from './SessionTitle.tsx';

const NO_EVENTS: never[] = [];
const COMPACT_CHIPS = '(max-width: 84.5rem)';
const isSideView = (view: PanelView, team: boolean) => view === 'changes' || view === 'files' || view === 'browser' || view === 'pages' || view === 'agents' || (view === 'flow' && team);

const TerminalDrawer = lazy(() => import('./TerminalPanel.tsx').then((module) => ({ default: module.TerminalDrawer })));

/** The session's integrated terminal, while its panel is open (src/state/terminals.ts) and the server has one. */
function TerminalSlot({ sessionId }: { sessionId: string }) {
  const shown = useTerminals((s) => s.shown[sessionId] === true && s.available);
  return shown ? <Suspense fallback={null}><TerminalDrawer sessionId={sessionId} /></Suspense> : null;
}

/**
 * What a session's head keeps out of sight, so it has room for its name: zoom (also a double click on the head), taking
 * it out, search, Remote Control, rest, switch off. `zoom` and `popOut` are absent where they do not apply.
 */
function SessionMenu({ session, searchOpen, onSearch, onKeys, onRest, onSwitchOff, onRename, zoom, popOut }: { session: SessionInfo; searchOpen: boolean; onSearch: () => void; onKeys: () => void; onRest: () => void; onSwitchOff: () => void; onRename: () => void; zoom?: { zoomed: boolean; toggle: () => void }; popOut?: () => void }) {
  const send = useSessions((s) => s.send);
  const [open, setOpen] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  const menu = useRef<HTMLDivElement>(null);
  const close = useCallback(() => setOpen(false), []);
  useDismiss(open, box, close);
  useMenuBelow(open, box, menu);
  const words = t.session.detail;
  const searchKeys = useShortcutText('threadSearch');
  const pick = (action: () => void) => () => { action(); close(); };
  // a linked phone has no Remote Control to turn on, no keys to give, no terminal (server/device-scope.ts)
  const remotes = useCan('remoteControl'), keys = useCan('secrets'), terminal = useCan('openTerminal'), opens = useCan('openIn');
  const editors = useSessions((s) => s.editors);
  const fileManager = IS_MAC ? 'Finder' : IS_WINDOWS ? words.explorer : words.files;
  const phone = usePhone();
  const sections = useSessions((s) => s.preferences.listSections ?? NO_SECTIONS);
  const byTag = useSessions((s) => s.preferences.sectionsByTag ?? true);
  const filing = useCanSet('listSections') && sections.sections.length > 0;
  const fileIn = (section: string | null) => {
    const { sessions, setPreferences, toast } = useSessions.getState();
    const runId = session.team?.runId;
    if (runId) {
      const members = Object.values(sessions).filter((each) => each.team?.runId === runId).map((each) => each.id);
      setPreferences({ listSections: placeRun(sections, runId, members, section) });
      return;
    }
    const next = placeSession(sections, session.id, section);
    setPreferences({ listSections: next });
    const holder = next.sections.find((each) => each.id === placementOf(next, session, byTag));
    if (holder && holder.id !== section) toast('info', t.session.list.heldByTag(holder.name));
  };
  return (
    <div className="cp-detail__more" ref={box}>
      <Tooltip text={words.more}>
        <button type="button" className="cp-icon-button" aria-expanded={open} aria-haspopup="menu" aria-label={words.more} onClick={() => setOpen(!open)}><MoreIcon /></button>
      </Tooltip>
      {open && (
        <div ref={menu} className="cp-detail__menu" popover="manual" role="menu" aria-label={words.more}>
          <button type="button" role="menuitem" title={t.session.detail.renameHint} onClick={pick(onRename)}><PencilIcon />{t.session.detail.rename}</button>
          <button type="button" role="menuitem" onClick={pick(onSearch)}><SearchIcon />{searchOpen ? words.searchClose : words.search}<kbd className="cp-kbd">{searchKeys}</kbd></button>
          {session.resumable && providerCan(session.provider, 'duplicate') && (
            <button type="button" role="menuitem" title={words.duplicateTitle} onClick={pick(() => useSessions.getState().duplicateSession(session.id))}><DuplicateIcon />{words.duplicate}</button>
          )}
          {zoom && <button type="button" role="menuitem" title={zoom.zoomed ? t.session.detail.unzoomTitle : undefined} onClick={pick(zoom.toggle)}>{zoom.zoomed ? <MinimizeIcon /> : <MaximizeIcon />}{zoom.zoomed ? t.session.detail.unzoom : t.session.detail.zoom}</button>}
          {popOut && <button type="button" role="menuitem" onClick={pick(popOut)}><PopOutIcon />{t.common.out.popOut}</button>}
          {((remotes && (providerCan(session.provider, 'remote') || session.remote)) || keys || opens || terminal || filing) && <hr className="cp-list__menu-line" />}
          {remotes && (providerCan(session.provider, 'remote') || session.remote) && (
            <button type="button" role="menuitemcheckbox" aria-checked={!!session.remote} title={session.remote ? t.session.remote.on(t.session.remote.states[session.remote.state]) : t.session.remote.off} onClick={pick(() => send({ t: 'remoteControl', sessionId: session.id, enabled: !session.remote }))}>
              <PhoneIcon />{t.focus.remoteOn}<span className="cp-switch cp-detail__menu-switch" aria-hidden="true"><span className="cp-switch__thumb" /></span>
            </button>
          )}
          {keys && <button type="button" role="menuitem" title={words.keysTitle} onClick={pick(onKeys)}><KeyIcon />{words.keys}{session.secrets?.length ? <span className="cp-detail__menu-count">{session.secrets.length}</span> : null}</button>}
          {filing && (
            <Submenu icon={<InboxIcon />} label={words.fileIn}>
              {[{ id: null, name: t.session.list.unsorted }, ...sections.sections].map((section) => (
                <button key={section.id ?? ''} type="button" role="menuitemradio" aria-checked={placementOf(sections, session, byTag) === (section.id ?? undefined)} onClick={pick(() => fileIn(section.id))}>
                  {section.name}{placementOf(sections, session, byTag) === (section.id ?? undefined) && <span className="cp-detail__menu-check"><CheckIcon /></span>}
                </button>
              ))}
            </Submenu>
          )}
          {(opens || terminal) && !phone && (
            <Submenu icon={<FolderOpenIcon />} label={words.openIn}>
              {opens && <button type="button" role="menuitem" onClick={pick(() => send({ t: 'openIn', sessionId: session.id, target: 'folder' }))}><FolderIcon />{fileManager}</button>}
              {terminal && <button type="button" role="menuitem" onClick={pick(() => openTerminal(session.id))}><TerminalIcon />{words.terminal}</button>}
              {opens && editors.map((editor) => <button key={editor.id} type="button" role="menuitem" onClick={pick(() => send({ t: 'openIn', sessionId: session.id, target: editor.id }))}><CodeIcon />{editor.name}</button>)}
            </Submenu>
          )}
          <hr className="cp-list__menu-line" />
          {!session.resting && <button type="button" role="menuitem" title={words.restTitle} onClick={pick(onRest)}><RestIcon />{words.rest}</button>}
          <button type="button" role="menuitem" data-variant="danger" title={words.switchOffTitle} onClick={pick(onSwitchOff)}><PowerIcon />{words.switchOff}</button>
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
  const hide = detached ? () => window.close() : () => closeOpen(sessionId);
  const several = useSessions((s) => s.openIds.length > 1);
  const zoomed = useSessions((s) => s.zoomedId === sessionId);
  const zoom = useSessions((s) => s.zoom);
  const toggleZoom = () => zoom(zoomed ? null : sessionId);
  // its title bar carries it elsewhere in the stack
  const carry = use(WindowDragContext);
  const searchOpen = useSessions((s) => s.searchOpen) && active;
  const openSearch = useSessions((s) => s.openSearch);
  const seen = useSessions((s) => s.seen);
  const feed = useMemo(() => buildFeed(events), [events]);
  const pages = useMemo(() => publishedPages(feed.items), [feed]);
  const agents = useMemo(() => feed.items.filter((item): item is Subagent => item.kind === 'subagent'), [feed]);
  // its agent is at work in its browser: the chip says so, and the view shows who drives
  const running = !!session && isRunning(session);
  const driving = useMemo(() => running && drivesBrowser(feed.items), [feed, running]);
  const changes = useSessions((s) => s.changes[sessionId]);
  const live = useSessions((s) => s.connection === 'live');
  const askedView = useSessions((s) => (active ? s.panelView : (s.keptViews[sessionId] ?? 'thread')));
  // a view a linked phone may no longer open (the desktop took the files back) gives way to the thread
  const browsesFiles = useCan('listFolder'), inspects = useCan('inspect') && providerCan(session?.provider, 'views');
  const chosenView = (askedView === 'files' && !browsesFiles) || ((askedView === 'mcp' || askedView === 'context' || askedView === 'usage') && !inspects) ? 'thread' : askedView;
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
  // what it changed, asked again at the end of each of its turns and when a sub-agent comes or goes
  const turns = session?.turns, helpers = session?.subagents.length, isolated = !!session?.worktree;
  const branches = useCan('branch'), keys = useCan('secrets');
  useEffect(() => {
    if (live && turns !== undefined) send({ t: 'changes', sessionId });
    // a branch may change outside its turns too (a commit from the terminal): looked at again when the window opens
    if (live && isolated && branches) send({ t: 'branch', sessionId, action: 'refresh' });
  }, [sessionId, live, turns, helpers, isolated, branches, send]);
  const openBranches = useSessions((s) => s.openBranches);
  const [editing, setEditing] = useState<'name' | null>(null);
  const [switchingOff, setSwitchingOff] = useState(false);
  const [restAsked, setRestAsked] = useState(false);
  const secretsOpen = useSessions((s) => (s.secretsOpen?.sessionId === session.id ? s.secretsOpen : null));
  const openSecrets = useSessions((s) => s.openSecrets);
  const preferences = useSessions((s) => s.preferences);
  const rest = () => { send({ t: 'rest', sessionId }); hide(); };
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

  const sideContent = panelView === 'flow' ? <RunFlowView sessionId={session.id} />
    : panelView === 'browser' ? <BrowserView session={session} />
    : panelView === 'pages' ? <PagesView session={session} pages={pages} />
    : panelView === 'files' ? <FilesView session={session} />
    : panelView === 'agents' ? <AgentsPanel agents={agents} onOpen={(agentId) => { setAgent(agentId); if (!split) back(); }} />
    : <ChangesView session={session} changes={changes} onRefresh={() => send({ t: 'changes', sessionId: session.id })} />;
  const planLabel = t.session.detail.plan(feed.plan.filter((item) => item.status === 'completed').length, feed.plan.length);
  const bottom = (
    <>
      {first && (first.secrets ? <SecretPrompt key={first.requestId} sessionId={session.id} prompt={first} />
        : first.questions ? <QuestionPrompt key={first.requestId} sessionId={session.id} prompt={first} session={session} />
        : <PermissionPrompt key={first.requestId} sessionId={session.id} prompt={first} more={others.length} session={session} />)}
      <Composer key={session.id} session={session} attachments={attachments} />
    </>
  );
  const tabs = <SessionTabs view={panelView} pages={pages.length} driving={driving} agents={agents} agent={agent} setAgent={setAgent} flow={team} changes={changes?.files.length ?? 0} />;
  return (
    <aside
      ref={panel} className="cp-detail" data-active={active} data-working={isWorking(session) || undefined} data-view={panelView} data-split={split || undefined} data-attention={attentionKind(session, seen) ?? undefined} aria-label={t.session.detail.label(displayName(session))} {...attachments.dropTarget}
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
        className="cp-detail__head" onPointerDown={(e) => { if (carry && !(e.target as Element).closest(INTERACTIVE)) carry(session.id, e); }}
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
          <ProviderChip session={session} />
          <span className="cp-detail__tags"><TagEditor tags={tags} onChange={setTags} id={session.id} /></span>
          <ChipLine compact={several || narrowScreen}>
            {[
              session.pullRequests?.length ? <PullRequestPill key="pr" session={session} /> : null,
              changes && changes.added + changes.removed > 0 ? (
                <button
                  key="changes" type="button" className="cp-changes-chip" aria-pressed={panelView === 'changes'} title={t.session.detail.changesTitle}
                  onClick={() => showPanel(panelView === 'changes' ? 'thread' : 'changes')}
                >
                  <span className="cp-detail__chip-label"><DiffIcon />{t.focus.tabs.changes}</span><LineCounts added={changes.added} removed={changes.removed} />
                </button>
              ) : null,
              session.worktree ? (
                <button key="branch" type="button" className="cp-branch-pill" title={t.branches.pill(session.worktree.branch, session.worktree.base)} onClick={() => openBranches(session.worktree?.home ?? session.cwd)}>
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
            <SessionMenu session={session} searchOpen={searchOpen} onSearch={() => openSearch(!searchOpen)} onKeys={() => openSecrets(session.id)} onRest={() => (backgroundWork(session).length ? setRestAsked(true) : rest())} onSwitchOff={() => setSwitchingOff(true)} onRename={() => setEditing('name')}
              zoom={several ? { zoomed, toggle: toggleZoom } : undefined} popOut={detached || phone ? undefined : () => popOut({ kind: 'session', sessionId: session.id })}
            />
            {detached ? <OutControls target={{ kind: 'session', sessionId: session.id }} variant="outlined" />
              : (
                <Tooltip text={t.session.detail.hide}>
                  <button type="button" className="cp-icon-button cp-detail__hide" aria-label={t.session.detail.hide} onClick={hide}><CloseIcon /></button>
                </Tooltip>
              )}
          </div>
        </div>
        {switchingOff && asksBeforeSwitchingOff(session) && <SwitchOffDialog session={session} onClose={() => setSwitchingOff(false)} />}
        {switchingOff && !asksBeforeSwitchingOff(session) && (
          <Modal title={t.session.detail.switchOffQuestion(displayName(session))} onClose={() => setSwitchingOff(false)}>
            <p className="cp-muted">{!session.provider ? t.session.detail.switchOffText : session.resumable ? t.session.detail.switchOffAgent(providerName(session.provider, preferences)) : t.session.detail.switchOffAgentOnly(providerName(session.provider, preferences))}</p>
            {backgroundWork(session).length > 0 && <p className="cp-muted">{t.session.detail.stopsWith(backgroundWork(session).join(', '))}</p>}
            {session.worktree?.borrowed && <p className="cp-muted">{t.branches.switchOff.desktop}</p>}
            <div className="cp-form__actions">
              <button type="button" className="cp-button" onClick={() => setSwitchingOff(false)}>{t.session.detail.cancel}</button>
              <button type="button" className="cp-button" data-variant="danger" data-autofocus onClick={() => { send({ t: 'forget', sessionId: session.id }); setSwitchingOff(false); hide(); }}>{t.session.detail.switchOff}</button>
            </div>
          </Modal>
        )}
        {secretsOpen && <SecretsDialog session={session} name={secretsOpen.name} onClose={() => openSecrets(null)} />}
        {restAsked && (
          <Modal title={t.session.detail.restQuestion(displayName(session))} onClose={() => setRestAsked(false)}>
            <p className="cp-muted">{t.session.detail.stopsWith(backgroundWork(session).join(', '))}</p>
            <div className="cp-form__actions">
              <button type="button" className="cp-button" onClick={() => setRestAsked(false)}>{t.session.detail.cancel}</button>
              <button type="button" className="cp-button" data-variant="danger" data-autofocus onClick={() => { setRestAsked(false); rest(); }}>{t.session.detail.rest}</button>
            </div>
          </Modal>
        )}
        {session.error && <p className="cp-detail__error" role="alert"><FailedIcon /><span>{session.error}</span></p>}
      </header>
      {session.team && <TeamBar session={session} />}
      {split ? (
        <div ref={splitter.box} className="cp-detail__split" style={splitter.style}>
          <div className="cp-detail__thread">
            {agent && <button type="button" className="cp-button cp-detail__agent-back" data-variant="quiet" onClick={() => setAgent(null)}><BackIcon />{t.focus.tabs.thread}</button>}
            <CodeRunContext value={session.id}>
              <Feed feed={feed} sessionId={session.id} loading={!loaded} speaker={displayName(session)} working={isRunning(session) && session.state !== 'perm'} drafts={drafts} agent={agent} setAgent={setAgent} />
            </CodeRunContext>
            {bottom}
          </div>
          <section className="cp-work" aria-label={t.focus.panelTabs}>
            <WorkTabs view={panelView} pages={pages.length} driving={driving} agents={agents} flow={team} changes={changes?.files.length ?? 0} onClose={closePanel} />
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
      <CodeRunContext value={session.id}><AsidePanel session={session} /></CodeRunContext>
      {/* at the bottom, by the field, as in Claude Code */}
      {!split && bottom}
      {/* at the very bottom, as a drawer (VS Code's panel) */}
      <TerminalSlot sessionId={session.id} />
    </aside>
  );
});
