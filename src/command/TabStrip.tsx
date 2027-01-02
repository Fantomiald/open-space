import type { ReactNode } from 'react';
import type { RailPage } from '../../shared/rail.ts';
import { t } from '../i18n/index.ts';
import { modOfTab, pageTabOf } from '../state/page-tabs.ts';
import { selectSessionsCovered, tabsOnTop, useSessions } from '../state/sessions.ts';
import { ContextMenu, useContextMenu } from './ContextMenu.tsx';
import { AutomatonIcon, CloseIcon, DashboardIcon, ToolsIcon, ModsIcon, PipelineIcon, SessionsIcon } from './Icons.tsx';
import { MenuItems } from './MenuItems.tsx';
import { ModMark } from './ModLogo.tsx';
import { OpenTabs, useTabbed } from './OpenTabs.tsx';
import { ScrollingName } from './ScrollingName.tsx';

const ICONS: Record<RailPage, ReactNode> = { pipelines: <PipelineIcon />, automata: <AutomatonIcon />, tools: <ToolsIcon />, mods: <ModsIcon />, dashboards: <DashboardIcon /> };

/** Whether the tabs of the sessions are at the top of the page; side by side, each window has the bar of its own. */
export function useTabsOnTop(): boolean {
  const on = useSessions(tabsOnTop);
  return useTabbed() && on;
}

/** The pages opened from the rail that are still there, with their names. */
export function usePageTabs(): { tab: string; name: string; mark: ReactNode }[] {
  const tabs = useSessions((s) => s.pageTabs);
  const mods = useSessions((s) => s.mods);
  const words = t.common.header;
  const names: Record<RailPage, string> = { pipelines: words.teamsTab, automata: words.automataTab, tools: words.tools, mods: words.mods, dashboards: words.dashboards };
  return tabs.flatMap((tab) => {
    const id = modOfTab(tab);
    if (id === null) return [{ tab, name: names[tab as RailPage], mark: ICONS[tab as RailPage] }];
    const mod = mods?.find((each) => each.id === id);
    return mod ? [{ tab, name: mod.name, mark: <ModMark mod={mod} /> }] : [];
  });
}

/** The tab of each page open. */
export function PageTabs() {
  const pages = usePageTabs();
  const shown = useSessions(pageTabOf);
  const { menu, close, triggers } = useContextMenu<string>();
  const { showPageTab, closePageTab } = useSessions.getState();
  const words = t.focus.openTabs;
  const others = pages.filter(({ tab }) => tab !== menu?.target);
  return (
    <>
      {pages.map(({ tab, name, mark }) => (
        <div key={tab} className="cp-open-tab" data-page={tab} data-shown={tab === shown || undefined} {...triggers(tab)} onAuxClick={(event) => { if (event.button === 1) { event.preventDefault(); closePageTab(tab); } }}>
          <button type="button" role="tab" className="cp-open-tab__name" aria-selected={tab === shown} aria-keyshortcuts="Delete" onClick={() => showPageTab(tab)} onKeyDown={(event) => { if (event.key === 'Delete') { event.preventDefault(); closePageTab(tab); } }}>
            {mark}<ScrollingName className="cp-open-tab__text">{name}</ScrollingName>
          </button>
          <button type="button" className="cp-open-tab__close" tabIndex={-1} aria-label={words.closeOne(name)} title={words.close} onClick={() => closePageTab(tab)}><CloseIcon /></button>
        </div>
      ))}
      {menu && (
        <ContextMenu key={menu.id} menu={menu} label={pages.find(({ tab }) => tab === menu.target)?.name ?? ''} onClose={close}>
          <MenuItems close={close} items={[
            { label: words.close, icon: <CloseIcon />, run: () => closePageTab(menu.target) },
            ...(others.length ? [{ label: words.closePages, icon: <CloseIcon />, run: () => { for (const { tab } of others) closePageTab(tab); } }] : []),
          ]} />
        </ContextMenu>
      )}
    </>
  );
}

/** At the top of the page: the sessions, when one window shows them all, and the pages opened from the rail. */
export function TabStrip() {
  const inTabs = useTabbed();
  const onTop = useTabsOnTop();
  const selected = useSessions((s) => s.selectedId);
  const windows = useSessions((s) => s.openIds.length);
  const covered = useSessions(selectSessionsCovered);
  const asking = useSessions((s) => s.launcherOpen);
  const settings = useSessions((s) => s.settingsOpen);
  const pages = usePageTabs();
  const sessions = onTop && selected !== null;
  if (!inTabs || settings || (!sessions && !pages.length)) return null;
  return (
    <div className="cp-tab-strip">
      {sessions ? <OpenTabs key={selected} sessionId={selected} adding={asking && !covered} onTop /> : (
        <div className="cp-open-tabs" role="tablist" aria-label={t.focus.openTabs.pages}>
          {windows > 0 && (
            <div className="cp-open-tab" data-shown={!covered || undefined} data-whole="true">
              <button type="button" role="tab" className="cp-open-tab__name" aria-selected={!covered} onClick={() => useSessions.getState().showSessions()}>
                <SessionsIcon /><ScrollingName className="cp-open-tab__text">{t.common.header.sessionsTab}</ScrollingName>{windows > 1 && <small>{windows}</small>}
              </button>
            </div>
          )}
          <PageTabs />
        </div>
      )}
    </div>
  );
}
