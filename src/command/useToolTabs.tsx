import { useEffect, useLayoutEffect, useState, type RefObject } from 'react';
import { t } from '../i18n/index.ts';
import { useOpenedTools } from '../state/left-off.ts';
import { type PanelView, useSessions } from '../state/sessions.ts';
import type { SessionInfo } from '../../shared/protocol.ts';
import { useLanes } from './BrowserView.tsx';
import { CrewIcon, GlobeIcon, ItsMeIcon } from './Icons.tsx';
import type { WorkView } from './SessionTabs.tsx';

export interface Tab extends WorkView { key: string; lane?: number; fixed?: boolean }
const NONE: string[] = [];
const CHARACTER = 6.9;
const TAB_PADDING = 22;
const COUNT = 14;
const DOT = 12;
const PADDING = 32;
const ADD_BUTTON = 32;
const BESIDE_GAP = 12;

export function useToolTabs(sessionId: string, views: readonly WorkView[], view: PanelView) {
  const session = useSessions((s) => s.sessions[sessionId]) ?? ({ id: sessionId, subagents: [] } as unknown as SessionInfo);
  const lanes = useLanes(session);
  const chosen = useSessions((s) => s.browserLanes[sessionId] ?? 0);
  const showLane = useSessions((s) => s.showBrowserLane);
  const showPanel = useSessions((s) => s.showPanel);
  const opened = useOpenedTools((s) => s.of[sessionId]) ?? NONE;
  const change = useOpenedTools((s) => s.change);

  const all: Tab[] = views.flatMap((each): Tab[] => {
    if (each.view !== 'browser') return [{ ...each, key: each.view, fixed: each.view === 'flow' }];
    return lanes.map((lane) => ({
      ...each, key: `browser-${lane.lane}`, lane: lane.lane, live: lane.live || (lane.lane === 0 && each.live),
      label: lane.name === t.session.browser.own ? each.label : lane.name === t.session.browser.shared ? t.focus.sharedBrowser : lane.name,
      icon: lane.name === t.session.browser.shared ? <CrewIcon /> : lane.name === t.session.browser.chrome ? <ItsMeIcon /> : <GlobeIcon />,
    }));
  });
  const isCurrent = (tab: Tab) => view === tab.view && (tab.lane === undefined || tab.lane === chosen);
  const isShown = (tab: Tab) => tab.fixed || isCurrent(tab) || opened.includes(tab.key);
  const current = all.find(isCurrent);
  const others = (key: string) => opened.filter((each) => each !== key);
  const remember = (key: string) => change(sessionId, [...others(key), key]);
  const currentKey = current && !current.fixed ? current.key : null;
  useEffect(() => { if (currentKey && !opened.includes(currentKey)) remember(currentKey); });

  const open = (tab: Tab) => {
    if (tab.lane !== undefined) showLane(sessionId, tab.lane);
    if (!tab.fixed) remember(tab.key);
    showPanel(tab.view);
  };
  const close = (tab: Tab) => {
    if (isCurrent(tab)) {
      const next = all.filter((each) => each !== tab && isShown(each)).at(-1);
      if (next) open(next);
      else showPanel('thread');
    }
    change(sessionId, others(tab.key));
  };
  return { all, shown: all.filter(isShown), rest: all.filter((tab) => !isShown(tab)), isCurrent, open, close };
}

/** How many tabs fit: those that do not wait in the "+" menu, the shown one always does. */
export function useFitting(row: RefObject<HTMLElement | null>, tabs: readonly Tab[], isCurrent: (tab: Tab) => boolean): { fitting: Tab[]; hidden: Tab[] } {
  const [room, setRoom] = useState(Number.POSITIVE_INFINITY);
  useLayoutEffect(() => {
    const element = row.current?.closest<HTMLElement>('[data-tabs-room]');
    if (!element) return;
    const measure = () => {
      const beside = [...element.querySelectorAll<HTMLElement>('[data-beside-tabs]')].reduce((sum, each) => sum + each.offsetWidth + BESIDE_GAP, 0);
      setRoom(element.clientWidth - PADDING - ADD_BUTTON - beside);
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    return () => observer.disconnect();
  }, [row]);
  let used = 0;
  const kept = tabs.filter((tab) => {
    used += tab.label.length * CHARACTER + (tab.count ? COUNT : 0) + (tab.live || tab.asks ? DOT : 0) + TAB_PADDING;
    return used <= room;
  });
  const current = tabs.find(isCurrent);
  const fitting = current && !kept.includes(current) ? [...kept.slice(0, -1), current] : kept;
  return { fitting, hidden: tabs.filter((tab) => !fitting.includes(tab)) };
}
