import { MAX_RAIL_MODS, type ModInfo } from '../../shared/mods.ts';
import { Tooltip } from '../design/Tooltip.tsx';
import { t } from '../i18n/index.ts';
import { useSessions } from '../state/sessions.ts';
import { ContextMenu, useContextMenu } from './ContextMenu.tsx';
import { CloseIcon, MOD_ICONS, PencilIcon, PinIcon, PopOutIcon, SettingsIcon, UnpinIcon } from './Icons.tsx';
import { MenuItems, type MenuItem } from './MenuItems.tsx';
import { useCan, useCanSet } from './useCan.ts';

const NONE: readonly string[] = [];
const NO_MODS: readonly ModInfo[] = [];

export function useRailPin(modId: string): MenuItem[] {
  const pins = useSessions((s) => s.preferences.railMods ?? NONE);
  const mods = useSessions((s) => s.mods ?? NO_MODS);
  if (!useCanSet('railMods')) return [];
  const known = pins.filter((id) => mods.some((mod) => mod.id === id));
  const pinned = known.includes(modId);
  const full = !pinned && known.length >= MAX_RAIL_MODS;
  return [{
    label: pinned ? t.mods.unpin : t.mods.pin, icon: pinned ? <UnpinIcon /> : <PinIcon />, disabled: full, title: full ? t.mods.railFull(MAX_RAIL_MODS) : undefined,
    run: () => useSessions.getState().setPreferences({ railMods: pinned ? known.filter((id) => id !== modId) : [...known, modId] }),
  }];
}

export function useModItems(mod: ModInfo): MenuItem[] {
  const isOpen = useSessions((s) => s.openMods.includes(mod.id));
  const configures = useCan('configureMod');
  const pin = useRailPin(mod.id);
  const { openMod, closeMod, openModSettings, editMod } = useSessions.getState();
  return [
    isOpen
      ? { label: t.mods.dashboards.closeWindow, icon: <CloseIcon />, run: () => closeMod(mod.id) }
      : { label: t.mods.dashboards.openWindow, icon: <PopOutIcon />, run: () => openMod(mod.id) },
    ...pin,
    ...(configures ? [
      { label: t.mods.settings, icon: <SettingsIcon />, run: () => openModSettings(mod.id), apart: true },
      { label: t.mods.settingsView.editWithAgent, icon: <PencilIcon />, run: () => editMod(mod.id) },
    ] : []),
  ];
}

export function ModMenu({ mod, close }: { mod: ModInfo; close: () => void }) {
  return <MenuItems items={useModItems(mod)} close={close} />;
}

export function RailMods() {
  const pins = useSessions((s) => s.preferences.railMods ?? NONE);
  const mods = useSessions((s) => s.mods ?? NO_MODS);
  const openMods = useSessions((s) => s.openMods);
  const { menu, close, triggers } = useContextMenu<string>();
  const shown = pins.flatMap((id) => mods.find((mod) => mod.id === id) ?? []);
  if (!shown.length) return null;
  const chosen = menu && shown.find((mod) => mod.id === menu.target);
  return (
    <nav className="cp-header__tabs cp-header__pins" aria-label={t.mods.rail}>
      {shown.map((mod) => {
        const Icon = MOD_ICONS[mod.icon];
        const isOpen = openMods.includes(mod.id);
        return (
          <span key={mod.id} className="cp-header__pin" {...triggers(mod.id, true)}>
            <Tooltip text={mod.name}>
              <button type="button" className="cp-header__tab" aria-pressed={isOpen} aria-label={mod.name} data-news={(mod.unread && !isOpen) || undefined} onClick={() => { const s = useSessions.getState(); if (isOpen) s.closeMod(mod.id); else s.openMod(mod.id); }}><Icon /></button>
            </Tooltip>
          </span>
        );
      })}
      {menu && chosen && <ContextMenu key={menu.id} menu={menu} label={t.mods.menu(chosen.name)} onClose={close}><ModMenu mod={chosen} close={close} /></ContextMenu>}
    </nav>
  );
}
