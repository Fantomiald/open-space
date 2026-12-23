import type { ReactNode } from 'react';
import type { RailPage } from '../../shared/rail.ts';
import { t } from '../i18n/index.ts';
import { SMALL_SCREEN, useMedia } from '../lib/media.ts';
import { dashboardsShown } from '../state/dashboards-shown.ts';
import { isPageShown, togglePage } from '../state/rail.ts';
import { isLimited } from '../state/scope.ts';
import { useSessions } from '../state/sessions.ts';
import { ContextMenu, useContextMenu } from './ContextMenu.tsx';
import { AutomatonIcon, DashboardIcon, HideIcon, McpIcon, ModsIcon, PipelineIcon } from './Icons.tsx';
import { MenuItems, type MenuItem } from './MenuItems.tsx';
import { useCan, useCanSet } from './useCan.ts';

const NONE: readonly RailPage[] = [];

const toggle = (page: RailPage) => {
  const { preferences, setPreferences } = useSessions.getState();
  setPreferences({ railHidden: togglePage(page, preferences.railHidden ?? NONE) });
};

/** The pages this rail can show here, hidden or not: a linked phone or an Atrium without a mod lacks some. */
export function useRailPages(): { page: RailPage; label: string; icon: ReactNode }[] {
  const tools = useCan('addTool');
  const mods = useSessions((s) => !isLimited(s.scope) || !!s.mods?.length);
  const dashboards = useSessions(dashboardsShown);
  const words = t.common.header;
  return [
    { page: 'pipelines', label: words.teamsTab, icon: <PipelineIcon /> },
    { page: 'automata', label: words.automataTab, icon: <AutomatonIcon /> },
    ...(tools ? [{ page: 'tools' as const, label: words.tools, icon: <McpIcon /> }] : []),
    ...(mods ? [{ page: 'mods' as const, label: words.mods, icon: <ModsIcon /> }] : []),
    ...(dashboards ? [{ page: 'dashboards' as const, label: words.dashboards, icon: <DashboardIcon /> }] : []),
  ];
}

/** One line per page in the rail's own menu, ticked when it shows. */
export function useRailPageItems(): MenuItem[] {
  const hidden = useSessions((s) => s.preferences.railHidden ?? NONE);
  return useRailPages().map(({ page, label, icon }) => ({ label, icon, checked: !hidden.includes(page), many: true, run: () => toggle(page) }));
}

/** A page's button in the rail, with the menu that hides it. On a small screen the rail is a header without menus: every page stays. */
export function RailPageSlot({ page, label, isOpen, children }: { page: RailPage; label: string; isOpen: boolean; children: ReactNode }) {
  const hidden = useSessions((s) => s.preferences.railHidden ?? NONE);
  const hides = useCanSet('railHidden');
  const small = useMedia(SMALL_SCREEN);
  const { menu, close, triggers } = useContextMenu<RailPage>();
  if (small) return children;
  if (!isPageShown(page, hidden, isOpen)) return null;
  return (
    <span className="cp-header__pin" {...(hides && !hidden.includes(page) ? triggers(page, true) : {})}>
      {children}
      {menu && <ContextMenu key={menu.id} menu={menu} label={label} onClose={close}><MenuItems items={[{ label: t.mods.railHide, icon: <HideIcon />, run: () => toggle(page) }]} close={close} /></ContextMenu>}
    </span>
  );
}
