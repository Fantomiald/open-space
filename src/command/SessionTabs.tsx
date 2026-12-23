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

/**
 * The views of a session's window, in tabs: its conversation, its files, its browser, its published pages; then its sub-agents behind one
 * button, with how many are at work, whose menu opens on hover (a click on a touch screen) and opens one's thread.
 */
export function SessionTabs({ session, view, pages, driving, computer, agents, agent, setAgent, flow = false, changes = 0 }: { session: SessionInfo; view: PanelView; pages: number; driving: boolean; /** the tab of the Mac's apps: absent without it */ computer?: ComputerSignal; agents: readonly Subagent[]; agent: string | null; setAgent: (agentId: string | null) => void; flow?: boolean; changes?: number }) {
  const showPanel = useSessions((s) => s.showPanel);
  const browser = useBrowserTab(session.machine);
  const simulates = useHasSimulator(session);
  const touching = useSessions((s) => !!s.simulators[session.id]?.act);
  // a linked phone browses the files only when the desktop allows it (server/device-scope.ts)
  const browsesFiles = useCan('listFolder');
  const words = t.session.feed;
  const shownAgent = view === 'thread' ? agents.find((each) => each.agentId === agent) : undefined;
  const show = (target: PanelView) => { setAgent(null); showPanel(target); };
  return (
    <div className="cp-tabs">
      <div className="cp-tabs__list" role="tablist" aria-label={words.tabs}>
        <button type="button" role="tab" aria-selected={view === 'thread' && !shownAgent} aria-label={t.focus.tabs.thread} title={words.conversation} onClick={() => show('thread')}><MessageIcon /><span>{t.focus.tabs.thread}</span></button>
        <button type="button" role="tab" aria-selected={view === 'changes'} aria-label={t.focus.tabs.changes} title={t.focus.tabs.changes} onClick={() => show('changes')}><DiffIcon /><span>{t.focus.tabs.changes}</span>{changes > 0 && <span className="cp-tabs__count" data-quiet="true" aria-hidden="true">{changes}</span>}</button>
        {browsesFiles && <button type="button" role="tab" aria-selected={view === 'files'} aria-label={words.filesTab} title={words.filesTab} onClick={() => show('files')}><FolderIcon /><span>{words.filesTab}</span></button>}
        {browser.shown && <button type="button" role="tab" aria-selected={view === 'browser'} data-live={driving} aria-label={words.browserTab} title={browser.missing ?? (driving ? words.browserLive : words.browserTab)} onClick={() => show('browser')}>{driving ? <span className="cp-tabs__pulse"><GlobeIcon /></span> : <GlobeIcon />}<span>{words.browserTab}</span></button>}
        {simulates && <button type="button" role="tab" aria-selected={view === 'simulator'} data-live={touching} aria-label={words.simulatorTab} title={touching ? words.simulatorLive : words.simulatorTab} onClick={() => show('simulator')}><span className="cp-tabs__pulse"><PhoneIcon /></span><span>{words.simulatorTab}</span></button>}
        {computer !== undefined && <button type="button" role="tab" aria-selected={view === 'computer'} data-live={computer === 'acting'} data-asks={(computer === 'asks' && view !== 'computer') || undefined} aria-label={computerTitle(computer)} title={computerTitle(computer)} onClick={() => show('computer')}>{computer === 'acting' ? <span className="cp-tabs__pulse"><MacAppsIcon /></span> : <MacAppsIcon />}<span>{t.computer.tab}</span></button>}
        {(pages > 0 || !!window.openSpaceDesktop) && <button type="button" role="tab" aria-selected={view === 'pages'} aria-label={words.pagesTab} title={words.pagesTab} onClick={() => show('pages')}><PagesIcon /><span>{words.pagesTab}</span>{pages > 0 && <span className="cp-tabs__count" data-quiet="true" aria-hidden="true">{pages}</span>}</button>}
        {flow && <button type="button" role="tab" aria-selected={view === 'flow'} aria-label={words.flowTab} title={words.flowTab} onClick={() => show('flow')}><PipelineIcon /><span>{words.flowTab}</span></button>}
      </div>
      {agents.length > 0 && <AgentsMenu agents={agents} shown={shownAgent} onOpen={(agentId) => { showPanel('thread'); setAgent(agentId); }} />}
    </div>
  );
}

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

export function WorkTabs({ session, view, pages, driving, computer, agents, flow, changes, onClose }: { session: SessionInfo; view: PanelView; pages: number; driving: boolean; computer?: ComputerSignal; agents: readonly Subagent[]; flow: boolean; changes: number; onClose: () => void }) {
  const showPanel = useSessions((s) => s.showPanel);
  const browser = useBrowserTab(session.machine);
  const simulates = useHasSimulator(session);
  const touching = useSessions((s) => !!s.simulators[session.id]?.act);
  const browsesFiles = useCan('listFolder');
  const words = t.focus.tabs;
  const working = agents.filter((each) => each.status === 'working').length;
  const tab = (target: PanelView, label: string, icon: ReactNode, count = 0, live = false, asks = false, title = label) => (
    <button key={target} type="button" role="tab" aria-selected={view === target} data-live={live || undefined} data-asks={(asks && view !== target) || undefined} title={title} onClick={() => showPanel(target)}>
      {live ? <span className="cp-tabs__pulse">{icon}</span> : icon}<span className="cp-work__label">{label}</span>{count > 0 && <span className="cp-tabs__count" data-quiet="true" aria-hidden="true">{count}</span>}
    </button>
  );
  return (
    <div className="cp-work__tabs">
      <div className="cp-segmented" role="tablist" aria-label={t.focus.panelTabs}>
        {tab('changes', words.changes, <DiffIcon />, changes)}
        {browsesFiles && tab('files', words.files, <FolderIcon />)}
        {browser.shown && tab('browser', words.browser, <GlobeIcon />, 0, driving, false, browser.missing ?? words.browser)}
        {simulates && tab('simulator', words.simulator, <PhoneIcon />, 0, touching)}
        {computer !== undefined && tab('computer', t.computer.tab, <MacAppsIcon />, 0, computer === 'acting', computer === 'asks', computerTitle(computer))}
        {(pages > 0 || !!window.openSpaceDesktop) && tab('pages', words.pages, <PagesIcon />, pages)}
        {flow ? tab('flow', words.flow, <PipelineIcon />) : tab('agents', words.agents, <AgentIcon />, working || agents.length)}
      </div>
      <button type="button" className="cp-icon-button cp-work__close" aria-label={t.focus.panelClose} title={t.focus.panelClose} onClick={onClose}><CloseIcon /></button>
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
