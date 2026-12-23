import { Children, type ReactNode, useCallback, useEffect, useRef, useState } from 'react';
import { t } from '../i18n/index.ts';
import type { ComputerSignal } from '../state/computer.ts';
import { type PanelView, useSessions } from '../state/sessions.ts';
import { AgentFace, AgentTitle, type Subagent } from './Feed.tsx';
import { AgentIcon, ChevronDownIcon, CloseIcon, DiffIcon, FolderIcon, GlobeIcon, MacAppsIcon, MessageIcon, PhoneIcon, PipelineIcon, PagesIcon } from './Icons.tsx';
import { useBrowserTab } from './MachineBadge.tsx';
import { EmptyState } from './PrefsRow.tsx';
import { useCan } from './useCan.ts';
import { useHasSimulator } from './useSimulator.ts';
import type { SessionInfo } from '../../shared/protocol.ts';
import { useDismiss } from './useDismiss.ts';
import { useMenuBelow } from './useMenuBelow.ts';

const computerTitle = (signal: ComputerSignal) => ({ quiet: t.computer.tab, acting: t.computer.tabLive, asks: t.computer.tabAsks })[signal];

/** Long enough to cross the gap between the button and its menu without it closing. */
const LEAVE_DELAY_MS = 200;

interface ViewsProps { session: SessionInfo | undefined; pages: number; driving: boolean; /** the tab of the Mac's apps: absent without it */ computer?: ComputerSignal; flow?: 'first' | 'last'; changes?: number }
interface WorkView { view: PanelView; label: string; title: string; icon: ReactNode; count?: number; live?: boolean; asks?: boolean }

export function useWorkViews({ session, pages, driving, computer, flow, changes = 0 }: ViewsProps): WorkView[] {
  const browser = useBrowserTab(session?.machine);
  const simulates = useHasSimulator(session);
  const touching = useSessions((s) => !!session && !!s.simulators[session.id]?.act);
  // a linked phone browses the files only when the desktop allows it (server/device-scope.ts)
  const browsesFiles = useCan('listFolder');
  const words = t.focus.tabs;
  const live = t.session.feed;
  const follow: WorkView = { view: 'flow', label: words.flow, title: words.flow, icon: <PipelineIcon /> };
  return [
    ...(flow === 'first' ? [follow] : []),
    { view: 'changes', label: words.changes, title: words.changes, icon: <DiffIcon />, count: changes },
    ...(browsesFiles ? [{ view: 'files' as const, label: words.files, title: words.files, icon: <FolderIcon /> }] : []),
    ...(browser.shown ? [{ view: 'browser' as const, label: words.browser, title: browser.missing ?? (driving ? live.browserLive : words.browser), icon: <GlobeIcon />, live: driving }] : []),
    ...(simulates ? [{ view: 'simulator' as const, label: words.simulator, title: touching ? live.simulatorLive : words.simulator, icon: <PhoneIcon />, live: touching }] : []),
    ...(computer === undefined ? [] : [{ view: 'computer' as const, label: t.computer.tab, title: computerTitle(computer), icon: <MacAppsIcon />, live: computer === 'acting', asks: computer === 'asks' }]),
    ...(pages > 0 || window.openSpaceDesktop ? [{ view: 'pages' as const, label: words.pages, title: words.pages, icon: <PagesIcon />, count: pages }] : []),
    ...(flow === 'last' ? [follow] : []),
  ];
}

/**
 * The views of a session's window, in tabs: its conversation, its files, its browser, its published pages; then its sub-agents behind one
 * button, with how many are at work, whose menu opens on hover (a click on a touch screen) and opens one's thread.
 */
export function SessionTabs({ view, views, agents = [], agent = null, setAgent }: { view: PanelView; views: readonly WorkView[]; agents?: readonly Subagent[]; agent?: string | null; setAgent?: (agentId: string | null) => void }) {
  const showPanel = useSessions((s) => s.showPanel);
  const words = t.session.feed;
  const shownAgent = view === 'thread' ? agents.find((each) => each.agentId === agent) : undefined;
  const show = (target: PanelView) => { setAgent?.(null); showPanel(target); };
  const thread: WorkView = { view: 'thread', label: t.focus.tabs.thread, title: words.conversation, icon: <MessageIcon /> };
  return (
    <div className="cp-tabs">
      <div className="cp-tabs__list" role="tablist" aria-label={words.tabs}>
        {[thread, ...views].map((each) => (
          <button key={each.view} type="button" role="tab" aria-selected={view === each.view && !(each === thread && shownAgent)} data-live={each.live || undefined} data-asks={(each.asks && view !== each.view) || undefined} aria-label={each.label} title={each.title} onClick={() => show(each.view)}>
            <TabIcon {...each} /><span>{each.label}</span><TabCount {...each} />
          </button>
        ))}
      </div>
      {agents.length > 0 && <AgentsMenu agents={agents} shown={shownAgent} onOpen={(agentId) => { showPanel('thread'); setAgent?.(agentId); }} />}
    </div>
  );
}

const TabIcon = ({ live, icon }: WorkView) => (live ? <span className="cp-tabs__pulse">{icon}</span> : icon);
const TabCount = ({ count = 0 }: WorkView) => (count > 0 ? <span className="cp-tabs__count" data-quiet="true" aria-hidden="true">{count}</span> : null);

/** The sub-agents behind one button: those at work first, then the others, the last one first. */
function AgentsMenu({ agents, shown, onOpen }: { agents: readonly Subagent[]; shown: Subagent | undefined; onOpen: (agentId: string) => void }) {
  const [open, setOpen] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  const menu = useRef<HTMLUListElement>(null);
  const leaving = useRef<ReturnType<typeof setTimeout>>(undefined);
  /** what pressed the button: a mouse already opened the menu by passing over it */
  const pressedWith = useRef('');
  const close = useCallback(() => setOpen(false), []);
  useDismiss(open, box, close);
  useMenuBelow(open, box, menu);
  useEffect(() => () => clearTimeout(leaving.current), []);
  const working = agents.filter((each) => each.status === 'working');
  const listed = [...working, ...agents.filter((each) => each.status !== 'working').reverse()];
  const words = t.session.feed;
  // a mouse opens it by passing over it; a finger or a pen by a tap
  const hover = (entering: boolean, pointer: string) => {
    if (pointer !== 'mouse') return;
    clearTimeout(leaving.current);
    if (entering) setOpen(true);
    else leaving.current = setTimeout(close, LEAVE_DELAY_MS);
  };
  return (
    <div className="cp-tabs__agents" ref={box} onPointerEnter={(e) => hover(true, e.pointerType)} onPointerLeave={(e) => hover(false, e.pointerType)}>
      <button
        type="button" aria-expanded={open} aria-haspopup="menu" data-current={!!shown} aria-label={shown ? undefined : words.agents} title={words.agentsTitle(working.length, agents.length)}
        onPointerDown={(e) => { pressedWith.current = e.pointerType; }}
        onClick={() => { setOpen(pressedWith.current === 'mouse' || !open); pressedWith.current = ''; }}
      >
        <AgentIcon />
        {shown && <span>{shown.name}</span>}
        {working.length > 0 && <span className="cp-tabs__count" aria-hidden="true">{working.length}</span>}
        {shown && <ChevronDownIcon />}
      </button>
      {open && (
        <ul ref={menu} className="cp-detail__menu cp-tabs__menu" popover="manual" aria-label={words.agentsList}>
          {listed.map((each) => (
            <li key={each.agentId}>
              <button type="button" aria-current={shown?.agentId === each.agentId} onClick={() => { onOpen(each.agentId); close(); }}>
                <AgentFace agent={each} />
                <AgentTitle agent={each} />
                <span className="cp-feed__agent-status" data-status={each.status}>{words.subagentStatus[each.status]}</span>
              </button>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

export function WorkTabs({ view, views, agents, onClose }: { view: PanelView; views: readonly WorkView[]; agents?: readonly Subagent[]; onClose?: () => void }) {
  const showPanel = useSessions((s) => s.showPanel);
  const words = t.focus.tabs;
  const working = agents?.filter((each) => each.status === 'working').length;
  const shown: readonly WorkView[] = agents ? [...views, { view: 'agents', label: words.agents, title: words.agents, icon: <AgentIcon />, count: working || agents.length }] : views;
  return (
    <div className="cp-work__tabs">
      <div className="cp-segmented" role="tablist" aria-label={t.focus.panelTabs}>
        {shown.map((each) => (
          <button key={each.view} type="button" role="tab" aria-selected={view === each.view} data-live={each.live || undefined} data-asks={(each.asks && view !== each.view) || undefined} title={each.title} onClick={() => showPanel(each.view)}>
            <TabIcon {...each} /><span className="cp-work__label">{each.label}</span><TabCount {...each} />
          </button>
        ))}
      </div>
      {onClose && <button type="button" className="cp-icon-button cp-work__close" aria-label={t.focus.panelClose} title={t.focus.panelClose} onClick={onClose}><CloseIcon /></button>}
    </div>
  );
}

export function AgentsPanel({ agents, onOpen }: { agents: readonly Subagent[]; onOpen: (agentId: string) => void }) {
  const words = t.session.feed;
  const listed = [...agents.filter((each) => each.status === 'working'), ...agents.filter((each) => each.status !== 'working').reverse()];
  if (!listed.length) return <EmptyState icon={<AgentIcon />} title={t.common.empty.subagents.title} text={t.common.empty.subagents.text} />;
  return (
    <ul className="cp-work__agents">
      {listed.map((each) => (
        <li key={each.agentId}>
          <button type="button" title={t.focus.agentsOpen(each.name)} onClick={() => onOpen(each.agentId)}>
            <AgentFace agent={each} />
            <AgentTitle agent={each} />
            <span className="cp-feed__agent-status" data-status={each.status}>{words.subagentStatus[each.status]}</span>
          </button>
        </li>
      ))}
    </ul>
  );
}

const CHIPS_SHOWN = 1;

export function ChipLine({ compact, children }: { compact: boolean; children: ReactNode }) {
  const chips = Children.toArray(children);
  const [open, setOpen] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  const menu = useRef<HTMLDivElement>(null);
  const close = useCallback(() => setOpen(false), []);
  useDismiss(open, box, close);
  useMenuBelow(open, box, menu);
  if (!chips.length) return null;
  const kept = CHIPS_SHOWN;
  const folds = compact && chips.length > kept + 1;
  const shown = folds ? chips.slice(0, kept) : chips;
  const rest = folds ? chips.slice(kept) : [];
  return (
    <div className="cp-detail__line" data-compact={compact || undefined}>
      {shown}
      {rest.length > 0 && (
        <div className="cp-detail__more-chips" ref={box}>
          <button type="button" className="cp-tag cp-detail__chip" aria-expanded={open} aria-haspopup="dialog" title={t.focus.moreTitle} onClick={() => setOpen(!open)}>{t.focus.more(rest.length)}</button>
          {open && <div ref={menu} className="cp-detail__menu cp-detail__chip-menu" popover="manual" role="dialog" aria-label={t.focus.moreTitle}>{rest}</div>}
        </div>
      )}
    </div>
  );
}
