import { useMemo, type ReactNode } from 'react';
import type { RailPage } from '../../shared/rail.ts';
import { t } from '../i18n/index.ts';
import { SMALL_SCREEN, useMedia } from '../lib/media.ts';
import { dashboardsShown } from '../state/dashboards-shown.ts';
import { isPageShown, togglePage, type PageHere } from '../state/rail.ts';
import { isLimited } from '../state/scope.ts';
import { useSessions } from '../state/sessions.ts';
import { ContextMenu, useContextMenu } from './ContextMenu.tsx';
import { AutomatonIcon, DashboardIcon, ToolsIcon, ModsIcon, PipelineIcon, RailHideIcon } from './Icons.tsx';
import { MenuItems, type MenuItem } from './MenuItems.tsx';
import { useCan, useCanSet } from './useCan.ts';

const NONE: readonly RailPage[] = [];

export const toggleRailPage = (page: RailPage) => {
  const { preferences, setPreferences } = useSessions.getState();
  return setPreferences({ railHidden: togglePage(page, preferences.railHidden ?? NONE) });
};

const buttonBeside = (slot: HTMLElement) => {
  const beside = slot.nextElementSibling ?? slot.previousElementSibling;
  return beside?.matches('button') ? beside as HTMLElement : beside?.querySelector('button');
};

/** The pages this rail can show here, hidden or not: a linked phone or a Snowkite without a mod lacks some. */
export function useRailPages(): { page: PageHere; label: string; icon: ReactNode }[] {
  const tools = useCan('addTool');
  const mods = useSessions((s) => !isLimited(s.scope) || !!s.mods?.length);
  const dashboards = useSessions(dashboardsShown);
  const words = t.common.header;
  return useMemo(() => [
    { page: 'pipelines', label: words.teamsTab, icon: <PipelineIcon /> },
    { page: 'automata', label: words.automataTab, icon: <AutomatonIcon /> },
    ...(tools ? [{ page: 'tools' as const, label: words.tools, icon: <ToolsIcon /> }] : []),
    ...(mods ? [{ page: 'mods' as const, label: words.mods, icon: <ModsIcon /> }] : []),
    ...(dashboards ? [{ page: 'dashboards' as const, label: words.dashboards, icon: <DashboardIcon /> }] : []),
  ], [tools, mods, dashboards, words]);
}

/** One line per page in the rail's own menu, ticked when it shows. */
export function useRailPageItems(): MenuItem[] {
  const hidden = useSessions((s) => s.preferences.railHidden ?? NONE);
  return useRailPages().map(({ page, label, icon }) => ({ label, icon, checked: !hidden.includes(page), many: true, run: () => { toggleRailPage(page); } }));
}

/** The pages that are not in the rail, to open them without putting them back. */
export function useHiddenPageItems(pages: Record<PageHere, { pressed: boolean; onClick: () => void }>): MenuItem[] {
  const hidden = useSessions((s) => s.preferences.railHidden ?? NONE);
  return useRailPages().filter(({ page }) => hidden.includes(page) && !pages[page].pressed).map(({ page, label, icon }) => ({ label, icon, run: pages[page].onClick }));
}

/** A page's button in the rail, with the menu that hides it. On a small screen the rail is a header without menus. */
export function RailPageSlot({ page, label, isOpen, children }: { page: RailPage; label: string; isOpen: boolean; children: ReactNode }) {
  const hidden = useSessions((s) => s.preferences.railHidden ?? NONE);
  const hides = useCanSet('railHidden');
  const small = useMedia(SMALL_SCREEN);
  const { menu, close, triggers } = useContextMenu<RailPage>();
  const hide = (slot: HTMLElement) => {
    if (!toggleRailPage(page)) return;
    useSessions.getState().toast('info', isOpen ? t.mods.railHiddenLater(label) : t.mods.railHidden(label));
    if (!isOpen) buttonBeside(slot)?.focus();
  };
  if (!isPageShown(page, { hidden, isOpen, small, mayHide: hides })) return null;
  if (small) return children;
  return (
    <span className="cp-header__pin" {...(hides && !hidden.includes(page) ? triggers(page, true) : {})}>
      {children}
      {menu && <ContextMenu key={menu.id} menu={menu} label={label} onClose={close}><MenuItems items={[{ label: t.mods.railHide, icon: <RailHideIcon />, run: () => hide(menu.anchor) }]} close={close} /></ContextMenu>}
    </span>
  );
}
