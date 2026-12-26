import { Children, type KeyboardEvent, type ReactNode, useCallback, useRef, useState } from 'react';
import { t } from '../i18n/index.ts';
import type { ComputerSignal } from '../state/computer.ts';
import { type PanelView, useSessions } from '../state/sessions.ts';
import { BranchIcon, ChevronLeftIcon, CloseIcon, FolderIcon, GlobeIcon, MacAppsIcon, MaximizeIcon, MinimizeIcon, PhoneIcon, PipelineIcon, PagesIcon, PlusIcon } from './Icons.tsx';
import { useBrowserTab } from './MachineBadge.tsx';
import { type Tab, useFitting, useToolTabs } from './useToolTabs.tsx';
import { Tooltip } from '../design/Tooltip.tsx';
import { MenuButton } from './PreviewBar.tsx';
import { useCan } from './useCan.ts';
import { useHasSimulator } from './useSimulator.ts';
import type { SessionInfo } from '../../shared/protocol.ts';
import { useDismiss } from './useDismiss.ts';
import { useMenuBelow } from './useMenuBelow.ts';

const computerTitle = (signal: ComputerSignal) => ({ quiet: t.computer.tab, acting: t.computer.tabLive, asks: t.computer.tabAsks })[signal];

interface ViewsProps { session: SessionInfo | undefined; pages: number; driving: boolean; /** the tab of the Mac's apps: absent without it */ computer?: ComputerSignal; flow?: 'first' | 'last'; changes?: number }
export interface WorkView { view: PanelView; label: string; title: string; icon: ReactNode; count?: number; live?: boolean; asks?: boolean }

/** The arrows, Home and End walk a row of tabs or a menu. */
export function walkWithArrows(event: KeyboardEvent<HTMLElement>) {
  const items = [...event.currentTarget.querySelectorAll<HTMLElement>('[role="tab"], [role="menuitemradio"]')];
  const at = items.indexOf(document.activeElement as HTMLElement);
  const to = event.key === 'ArrowRight' || event.key === 'ArrowDown' ? at + 1 : event.key === 'ArrowLeft' || event.key === 'ArrowUp' ? at - 1 : event.key === 'Home' ? 0 : event.key === 'End' ? items.length - 1 : null;
  if (to === null || at < 0) return;
  event.preventDefault();
  items[(to + items.length) % items.length].focus();
}

export const tabLabel = ({ label, count, live, asks }: Pick<WorkView, 'label' | 'count' | 'live' | 'asks'>) =>
  [label, count ? String(count) : '', asks ? t.focus.agentAsks : live ? t.focus.agentHere : ''].filter(Boolean).join(', ');

export function useWorkViews({ session, pages, driving, computer, flow, changes = 0 }: ViewsProps): WorkView[] {
  const browser = useBrowserTab(session?.machine);
  const simulates = useHasSimulator(session);
  const touching = useSessions((s) => !!session && !!s.simulators[session.id]?.act);
  // a linked phone browses the files only when the desktop allows it (server/src/devices/linked/device_scope.rs)
  const browsesFiles = useCan('listFolder');
  const words = t.focus.tabs;
  const live = t.session.feed;
  const follow: WorkView = { view: 'flow', label: words.flow, title: words.flow, icon: <PipelineIcon /> };
  return [
    ...(flow === 'first' ? [follow] : []),
    { view: 'changes', label: words.changes, title: words.changes, icon: <BranchIcon />, count: changes },
    ...(browsesFiles ? [{ view: 'files' as const, label: words.files, title: words.files, icon: <FolderIcon /> }] : []),
    ...(browser.shown ? [{ view: 'browser' as const, label: words.browser, title: browser.missing ?? (driving ? live.browserLive : words.browser), icon: <GlobeIcon />, live: driving }] : []),
    ...(simulates ? [{ view: 'simulator' as const, label: words.simulator, title: touching ? live.simulatorLive : words.simulator, icon: <PhoneIcon />, live: touching }] : []),
    ...(computer === undefined ? [] : [{ view: 'computer' as const, label: t.computer.tab, title: computerTitle(computer), icon: <MacAppsIcon />, live: computer === 'acting', asks: computer === 'asks' }]),
    ...(pages > 0 ? [{ view: 'pages' as const, label: words.pages, title: words.pages, icon: <PagesIcon />, count: pages }] : []),
    ...(flow === 'last' ? [follow] : []),
  ];
}

function TabRow({ sessionId, view, views }: PanelProps) {
  const row = useRef<HTMLDivElement>(null);
  const { shown, rest, isCurrent, open, close } = useToolTabs(sessionId, views, view);
  const { fitting, hidden } = useFitting(row, shown, isCurrent);
  const item = (tab: Tab, apart = false) => ({ label: tab.label, icon: tab.icon, run: () => open(tab), apart });
  const waiting = [...hidden.map((tab) => item(tab)), ...rest.map((tab, index) => item(tab, index === 0 && hidden.length > 0))];
  return (
    <>
      <div ref={row} className="cp-doc-tabs" role="tablist" aria-label={t.focus.panelTabs} onKeyDown={walkWithArrows}>
        {fitting.map((tab) => {
          const current = isCurrent(tab);
          return (
            <span key={tab.key} className="cp-doc-tab" data-current={current || undefined} onAuxClick={(event) => { if (event.button === 1 && !tab.fixed) close(tab); }}>
              <button type="button" role="tab" aria-selected={current} aria-label={tabLabel(tab)} onClick={() => open(tab)}>
                {(tab.live || (tab.asks && !current)) && <i className="cp-doc-tab__dot" data-asks={tab.asks || undefined} />}
                <span>{tab.label}</span>
                {!!tab.count && tab.view === 'changes' && <small>{tab.count}</small>}
              </button>
              {!tab.fixed && <button type="button" className="cp-doc-tab__close" tabIndex={-1} aria-label={t.focus.closeTab(tab.label)} onClick={() => close(tab)}><CloseIcon /></button>}
            </span>
          );
        })}
      </div>
      {waiting.length > 0 && <MenuButton label={t.focus.openTab} icon={<PlusIcon />} align="start" items={waiting} className={`cp-icon-button cp-doc-tabs__add${[...hidden, ...rest].some((tab) => tab.live || tab.asks) ? ' cp-doc-tabs__add--live' : ''}`} />}
    </>
  );
}

interface PanelProps { sessionId: string; view: PanelView; views: readonly WorkView[] }

export function PanelTabs({ sessionId, view, views, onBack, onClose, expanded, onExpand }: PanelProps & { onBack?: () => void; onClose?: () => void; expanded: boolean; onExpand?: () => void }) {
  const label = expanded ? t.focus.panelReduce : t.focus.panelExpand;
  return (
    <div className="cp-work__tabs cp-panel-tabs" data-tabs-room>
      {onBack && <button type="button" className="cp-panel-tabs__back" data-beside-tabs onClick={onBack}><ChevronLeftIcon />{t.focus.panelChat}</button>}
      <TabRow sessionId={sessionId} view={view} views={views} />
      {onExpand && (
        <Tooltip text={label}>
          <button type="button" className="cp-icon-button cp-work__close" data-beside-tabs aria-label={label} onClick={onExpand}>{expanded ? <MinimizeIcon /> : <MaximizeIcon />}</button>
        </Tooltip>
      )}
      {onClose && (
        <Tooltip text={t.focus.panelClose}>
          <button type="button" className="cp-icon-button" data-beside-tabs aria-label={t.focus.panelClose} onClick={onClose}><CloseIcon /></button>
        </Tooltip>
      )}
    </div>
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
    <div className="cp-detail__line" data-beside-tabs data-compact={compact || undefined}>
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
