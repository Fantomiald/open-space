import { type DragEvent, type HTMLAttributes, type ReactNode, type RefObject, useRef, useState } from 'react';
import { t } from '../i18n/index.ts';
import { TOUCH, useMedia } from '../lib/media.ts';
import { groupOf } from '../state/tabs.ts';
import { modOfTab, pageTabOf } from '../state/page-tabs.ts';
import type { PageHere } from '../state/rail.ts';
import { lineOf, selectSessionsCovered, tabLanding, tabsInOrder, tabsOnTop, tabSteps, useSessions } from '../state/sessions.ts';
import { ContextMenu, useContextMenu } from './ContextMenu.tsx';
import { AutomatonIcon, BackIcon, CloseIcon, DashboardIcon, ToolsIcon, ModsIcon, PipelineIcon, SendIcon, SessionsIcon } from './Icons.tsx';
import { MenuItems, type MenuItem } from './MenuItems.tsx';
import { ModMark } from './ModLogo.tsx';
import { OpenTabs, useTabbed } from './OpenTabs.tsx';
import { ScrollingName } from './ScrollingName.tsx';

const TAB_TYPE = 'application/x-snowkite-tab';
/** The tab carried by hand: what a drag brings can only be read once dropped. */
let held: string | null = null;

/** Where the tab carried would land: beside this one, or after them all (null). */
export interface Spot { id: string | null; after: boolean }

/** What lets the pointer carry a tab; `onEnd` once the drag is over, wherever it ends. */
export const carriable = (id: string, onEnd: () => void): HTMLAttributes<HTMLElement> => ({
  draggable: true,
  onDragStart: (event) => { held = id; event.dataTransfer.setData(TAB_TYPE, id); event.dataTransfer.effectAllowed = 'move'; },
  onDragEnd: () => { held = null; onEnd(); },
});

/** A bar that takes the tabs carried over it. `shows`: the session its window shows; null for the pages alone. */
export function useTabDrop(bar: RefObject<HTMLDivElement | null>, shows: string | null) {
  const [over, setOver] = useState<Spot | null>(null);
  /** Beside the tab under the pointer, or the nearest one from a gap; last past them all. */
  const spotOf = (x: number): Spot => {
    const boxes = [...bar.current?.querySelectorAll<HTMLElement>('[data-tab]') ?? []].map((element) => ({ id: element.dataset.tab!, box: element.getBoundingClientRect() }));
    if (!boxes.some(({ box }) => x <= box.right)) return { id: null, after: false };
    const away = ({ left, right }: DOMRect) => Math.max(left - x, x - right, 0);
    const { id, box } = boxes.reduce((nearest, each) => (away(each.box) < away(nearest.box) ? each : nearest));
    return { id, after: x > box.left + box.width / 2 };
  };
  const beforeOf = ({ id, after }: Spot) => {
    const line = lineOf(useSessions.getState(), shows);
    return after && id !== null ? line[line.indexOf(id) + 1] ?? null : id;
  };
  /** In its own window a session keeps to its section: beside none of another. */
  const lands = (tab: string, spot: Spot) => {
    const s = useSessions.getState();
    const sections = tabsInOrder(s, (shows !== null && groupOf(s.tabs, shows)) || []);
    const of = (id: string | null) => sections.find(({ ids }) => id !== null && ids.includes(id));
    const own = of(tab), other = of(spot.id);
    return !(own && other && own !== other) && tabLanding(s, tab, shows, beforeOf(spot)) !== undefined;
  };
  const target = {
    onDragOver: (event: DragEvent<HTMLElement>) => {
      const spot = spotOf(event.clientX);
      if (!event.dataTransfer.types.includes(TAB_TYPE) || (held !== null && !lands(held, spot))) { if (over) setOver(null); return; }
      event.preventDefault();
      event.stopPropagation();
      if (over?.id !== spot.id || over.after !== spot.after) setOver(spot);
    },
    onDrop: (event: DragEvent<HTMLElement>) => {
      if (!event.dataTransfer.types.includes(TAB_TYPE)) return;
      event.preventDefault();
      event.stopPropagation();
      setOver(null);
      const tab = event.dataTransfer.getData(TAB_TYPE), spot = spotOf(event.clientX);
      if (lands(tab, spot)) useSessions.getState().carryTab(tab, shows, beforeOf(spot));
    },
    onDragLeave: (event: DragEvent<HTMLElement>) => { if (!event.currentTarget.contains(event.relatedTarget as Node | null)) setOver(null); },
  };
  return { over, setOver, target };
}

export const dropOf = (over: Spot | null, id: string) => (over?.id === id ? (over.after ? 'after' : 'before') : undefined);

/** What moves a tab one place along its bar. */
export function stepItems(tab: string, shows: string | null, done: () => void = () => {}): MenuItem[] {
  const { left, right } = tabSteps(useSessions.getState(), tab, shows);
  const words = t.focus.openTabs;
  const to = (before: string | null) => () => { useSessions.getState().carryTab(tab, shows, before); done(); };
  return [
    ...(left !== undefined ? [{ label: words.moveLeft, icon: <BackIcon />, run: to(left) }] : []),
    ...(right !== undefined ? [{ label: words.moveRight, icon: <SendIcon />, run: to(right) }] : []),
  ];
}

const ICONS: Record<PageHere, ReactNode> = { pipelines: <PipelineIcon />, automata: <AutomatonIcon />, tools: <ToolsIcon />, mods: <ModsIcon />, dashboards: <DashboardIcon /> };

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
  const names: Record<PageHere, string> = { pipelines: words.teamsTab, automata: words.automataTab, tools: words.tools, mods: words.mods, dashboards: words.dashboards };
  return tabs.flatMap((tab) => {
    const id = modOfTab(tab);
    if (id === null) return [{ tab, name: names[tab as PageHere], mark: ICONS[tab as PageHere] }];
    const mod = mods?.find((each) => each.id === id);
    return mod ? [{ tab, name: mod.name, mark: <ModMark mod={mod} /> }] : [];
  });
}

/** The tab of each of these pages. `shows`: the session of the bar they are in, null when it has only pages. */
export function PageTabs({ pages, shows, over, onEnd }: { pages: ReturnType<typeof usePageTabs>; shows: string | null; over: Spot | null; onEnd: () => void }) {
  const all = usePageTabs();
  const touch = useMedia(TOUCH);
  const shown = useSessions(pageTabOf);
  const { menu, close, triggers } = useContextMenu<string>();
  const { showPageTab, closePageTab } = useSessions.getState();
  const words = t.focus.openTabs;
  const others = all.filter(({ tab }) => tab !== menu?.target);
  return (
    <>
      {pages.map(({ tab, name, mark }) => (
        <div key={tab} className="cp-open-tab" data-tab={tab} data-page={tab} data-shown={tab === shown || undefined} data-drop={dropOf(over, tab)} {...(touch ? {} : carriable(tab, onEnd))} {...triggers(tab)} onAuxClick={(event) => { if (event.button === 1) { event.preventDefault(); closePageTab(tab); } }}>
          <button type="button" role="tab" className="cp-open-tab__name" aria-selected={tab === shown} aria-keyshortcuts="Delete" onClick={() => showPageTab(tab)} onKeyDown={(event) => { if (event.key === 'Delete') { event.preventDefault(); closePageTab(tab); } }}>
            {mark}<ScrollingName className="cp-open-tab__text">{name}</ScrollingName>
          </button>
          <button type="button" className="cp-open-tab__close" tabIndex={-1} aria-label={words.closeOne(name)} title={words.close} onClick={() => closePageTab(tab)}><CloseIcon /></button>
        </div>
      ))}
      {menu && (
        <ContextMenu key={menu.id} menu={menu} label={pages.find(({ tab }) => tab === menu.target)?.name ?? ''} onClose={close}>
          <MenuItems close={close} items={[
            ...stepItems(menu.target, shows),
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
  const bar = useRef<HTMLDivElement>(null);
  const { over, setOver, target } = useTabDrop(bar, null);
  const sessions = onTop && selected !== null;
  if (!inTabs || settings || (!sessions && !pages.length)) return null;
  return (
    <div className="cp-tab-strip">
      {sessions ? <OpenTabs key={selected} sessionId={selected} adding={asking && !covered} onTop /> : (
        <div ref={bar} className="cp-open-tabs" role="tablist" aria-label={t.focus.openTabs.pages} data-drop={over && over.id === null ? 'end' : undefined} {...target}>
          {windows > 0 && (
            <div className="cp-open-tab" data-shown={!covered || undefined} data-whole="true">
              <button type="button" role="tab" className="cp-open-tab__name" aria-selected={!covered} onClick={() => useSessions.getState().showSessions()}>
                <SessionsIcon /><ScrollingName className="cp-open-tab__text">{t.common.header.sessionsTab}</ScrollingName>{windows > 1 && <small>{windows}</small>}
              </button>
            </div>
          )}
          <PageTabs pages={pages} shows={null} over={over} onEnd={() => setOver(null)} />
        </div>
      )}
    </div>
  );
}
