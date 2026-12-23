import { MAX_RAIL_MODS, type ModInfo } from '../../shared/mods.ts';
import { Tooltip } from '../design/Tooltip.tsx';
import { t } from '../i18n/index.ts';
import { isModShown, modOpening, MOD_OPENINGS, openModAs, toggleMod } from '../state/mod-opening.ts';
import { useSessions } from '../state/sessions.ts';
import { ContextMenu, useContextMenu } from './ContextMenu.tsx';
import { CheckIcon, ColumnsIcon, MaximizeIcon, PencilIcon, PinIcon, PipIcon, PlusIcon, PopOutIcon, SettingsIcon, UnpinIcon } from './Icons.tsx';
import { MenuItems, type MenuItem } from './MenuItems.tsx';
import { usePhone } from '../lib/phone.ts';
import { useCan, useCanSet } from './useCan.ts';
import { ModMark } from './ModLogo.tsx';

const NONE: readonly string[] = [];
const NO_MODS: readonly ModInfo[] = [];
const OPENING_ICONS = { page: MaximizeIcon, beside: ColumnsIcon, floating: PipIcon };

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
  const usual = modOpening(mod.id);
  const phone = usePhone();
  const configures = useCan('configureMod');
  const pin = useRailPin(mod.id);
  const installs = useCan('installMod');
  const { popOut, openModSettings, editMod, installAnother } = useSessions.getState();
  return [
    ...MOD_OPENINGS.map((how) => {
      const Icon = how === usual ? CheckIcon : OPENING_ICONS[how];
      return { label: t.mods.openings[how], icon: <Icon />, run: () => openModAs(mod.id, how) };
    }),
    ...(phone ? [] : [{ label: t.common.out.popOut, icon: <PopOutIcon />, run: () => popOut({ kind: 'mod', modId: mod.id }) }]),
    ...pin.map((item) => ({ ...item, apart: true })),
    ...(configures ? [
      { label: t.mods.settings, icon: <SettingsIcon />, run: () => openModSettings(mod.id), apart: true },
      { label: t.mods.settingsView.editWithAgent, icon: <PencilIcon />, run: () => editMod(mod.id) },
    ] : []),
    ...(installs && mod.catalog && mod.connection ? [{ label: t.mods.catalog.another, title: t.mods.catalog.anotherTitle(t.mods.connect.services[mod.connection]), icon: <PlusIcon />, run: () => installAnother(mod.catalog!.id), apart: true }] : []),
  ];
}

export function ModMenu({ mod, close }: { mod: ModInfo; close: () => void }) {
  return <MenuItems items={useModItems(mod)} close={close} />;
}

export function RailMods() {
  const pins = useSessions((s) => s.preferences.railMods ?? NONE);
  const mods = useSessions((s) => s.mods ?? NO_MODS);
  const openMods = useSessions((s) => s.openMods);
  const modPage = useSessions((s) => s.modPage);
  const { menu, close, triggers } = useContextMenu<string>();
  const shown = pins.flatMap((id) => mods.find((mod) => mod.id === id) ?? []);
  if (!shown.length) return null;
  const chosen = menu && shown.find((mod) => mod.id === menu.target);
  return (
    <nav className="cp-header__tabs cp-header__pins" aria-label={t.mods.rail}>
      {shown.map((mod) => {
        const isOpen = isModShown({ openMods, modPage }, mod.id);
        return (
          <span key={mod.id} className="cp-header__pin" {...triggers(mod.id, true)}>
            <Tooltip text={mod.name}>
              <button type="button" className="cp-header__tab" aria-pressed={isOpen} aria-label={mod.name} data-news={(mod.unread && !isOpen) || undefined} onClick={() => toggleMod(mod.id)}><ModMark mod={mod} /></button>
            </Tooltip>
          </span>
        );
      })}
      {menu && chosen && <ContextMenu key={menu.id} menu={menu} label={t.mods.menu(chosen.name)} onClose={close}><ModMenu mod={chosen} close={close} /></ContextMenu>}
    </nav>
  );
}
