import { useEffect, useRef, useState, type CSSProperties, type DragEvent } from 'react';
import { MAX_RAIL_MODS, type ModInfo } from '../../shared/mods.ts';
import { Tooltip } from '../design/Tooltip.tsx';
import { t } from '../i18n/index.ts';
import { useMedia } from '../lib/media.ts';
import { isModShown, modOpening, MOD_OPENINGS, openModAs, toggleMod } from '../state/mod-opening.ts';
import { moveOnto, pinAt } from '../state/rail.ts';
import { useSessions } from '../state/sessions.ts';
import { ContextMenu, useContextMenu } from './ContextMenu.tsx';
import { CheckIcon, ChevronDownIcon, ChevronUpIcon, ColumnsIcon, MaximizeIcon, PencilIcon, PinIcon, PipIcon, PlusIcon, PopOutIcon, SettingsIcon, UnpinIcon } from './Icons.tsx';
import { MenuItems, type MenuItem } from './MenuItems.tsx';
import { usePhone } from '../lib/phone.ts';
import { useCan, useCanSet } from './useCan.ts';
import { ModMark } from './ModLogo.tsx';

const NONE: readonly string[] = [];
const NO_MODS: readonly ModInfo[] = [];
/** its own type: a text field does not take a carried mod for text */
const CARRIED_MOD = 'application/x-snowkite-mod';
const TOUCH = '(pointer: coarse)';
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

/** The menu of a mod pinned in the rail: its place there too, for the keyboard and what cannot drag. */
function RailModMenu({ mod, ids, move, close }: { mod: ModInfo; ids: readonly string[]; move: (mod: ModInfo, to: number) => void; close: () => void }) {
  const at = ids.indexOf(mod.id);
  const moves: MenuItem[] = ids.length > 1 && at >= 0 ? [
    { label: t.mods.railUp, icon: <ChevronUpIcon />, disabled: at === 0, run: () => move(mod, at - 1), apart: true },
    { label: t.mods.railDown, icon: <ChevronDownIcon />, disabled: at === ids.length - 1, run: () => move(mod, at + 1) },
  ] : [];
  return <MenuItems items={[...useModItems(mod), ...(useCanSet('railMods') ? moves : [])]} close={close} />;
}

export function RailMods() {
  const pins = useSessions((s) => s.preferences.railMods ?? NONE);
  const mods = useSessions((s) => s.mods ?? NO_MODS);
  const openMods = useSessions((s) => s.openMods);
  const modPage = useSessions((s) => s.modPage);
  const { menu, close, triggers } = useContextMenu<string>();
  const moves = useCanSet('railMods');
  const touch = useMedia(TOUCH);
  const group = useRef<HTMLElement>(null);
  const [placed, setPlaced] = useState('');
  const [carried, setCarried] = useState<string | null>(null);
  // the order while a mod is carried, then until the server has saved it: shown by CSS alone (--place), since moving the
  // carried element in the page makes Chromium give the drag up
  const [order, setOrder] = useState<string[] | null>(null);
  // by what it says: the server sends the same settings again, in a new array, whenever another one changes
  const saved = pins.join();
  useEffect(() => { setOrder(null); }, [saved]);
  const shown = pins.flatMap((id) => mods.find((mod) => mod.id === id) ?? []);
  const known = shown.map((mod) => mod.id);
  const ids = order?.filter((id) => known.includes(id)) ?? known;
  const isGone = carried !== null && !known.includes(carried);
  useEffect(() => { if (isGone) { setCarried(null); setOrder(null); } }, [isGone]);
  const save = (next: string[]) => {
    const sent = next.join() !== known.join() && useSessions.getState().setPreferences({ railMods: next });
    setOrder(sent ? next : null);
    return sent;
  };
  const move = (mod: ModInfo, to: number) => {
    if (save(moveOnto(ids, mod.id, ids[to]))) setPlaced(t.mods.railPlace(mod.name, to + 1, ids.length));
  };
  const carry = (id: string) => (event: DragEvent<HTMLElement>) => {
    event.stopPropagation();
    event.dataTransfer.effectAllowed = 'move';
    event.dataTransfer.setData(CARRIED_MOD, id);
    setCarried(id);
  };
  const railOf = (nav: HTMLElement) => nav.closest('.cp-header') ?? nav;
  const under = (event: globalThis.DragEvent) => {
    const nav = group.current;
    if (!nav) return null;
    const pinned = [...nav.querySelectorAll<HTMLElement>('[data-pin]')].map((pin) => {
      const { top, bottom } = pin.getBoundingClientRect();
      return { id: pin.dataset.pin ?? '', top, bottom };
    });
    return pinAt({ x: event.clientX, y: event.clientY }, railOf(nav).getBoundingClientRect(), nav.getBoundingClientRect(), pinned);
  };
  useEffect(() => {
    if (!carried) return;
    const over = (event: globalThis.DragEvent) => {
      const target = under(event);
      if (!target) { setOrder(null); return; }
      event.preventDefault();
      if (target !== carried) setOrder(moveOnto(ids, carried, target));
    };
    const leave = (event: globalThis.DragEvent) => {
      const to = event.relatedTarget;
      if (!group.current || !(to instanceof Node) || !railOf(group.current).contains(to)) setOrder(null);
    };
    const drop = (event: globalThis.DragEvent) => {
      if (!under(event)) return;
      event.preventDefault();
      event.stopPropagation();
      setCarried(null);
      save(ids);
    };
    document.addEventListener('dragover', over, true);
    document.addEventListener('dragleave', leave, true);
    document.addEventListener('drop', drop, true);
    return () => {
      document.removeEventListener('dragover', over, true);
      document.removeEventListener('dragleave', leave, true);
      document.removeEventListener('drop', drop, true);
    };
  });
  const giveUp = () => {
    if (!carried) return;
    setCarried(null);
    setOrder(null);
  };
  if (!shown.length) return null;
  const chosen = menu && shown.find((mod) => mod.id === menu.target);
  return (
    <nav className="cp-header__tabs cp-header__pins" aria-label={t.mods.rail} ref={group}>
      {shown.map((mod) => {
        const isOpen = isModShown({ openMods, modPage }, mod.id);
        return (
          <span key={mod.id} className="cp-header__pin" data-pin={mod.id} style={order ? { '--place': ids.indexOf(mod.id) + 1 } as CSSProperties : undefined} data-carried={carried === mod.id || undefined} draggable={moves && !touch && shown.length > 1} onDragStart={carry(mod.id)} onDragEnd={giveUp} {...triggers(mod.id, true)}>
            <Tooltip text={mod.name}>
              <button type="button" className="cp-header__tab" aria-pressed={isOpen} aria-label={mod.name} data-news={(mod.unread && !isOpen) || undefined} onClick={() => toggleMod(mod.id)}><ModMark mod={mod} /></button>
            </Tooltip>
          </span>
        );
      })}
      {menu && chosen && <ContextMenu key={menu.id} menu={menu} label={t.mods.menu(chosen.name)} onClose={close}><RailModMenu mod={chosen} ids={ids} move={move} close={close} /></ContextMenu>}
      <span className="cp-sr-only" role="status">{placed}</span>
    </nav>
  );
}
