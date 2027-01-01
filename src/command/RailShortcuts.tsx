import { useMemo, useState, type ReactNode } from 'react';
import { MAX_RAIL_MODS, type ModInfo } from '../../shared/mods.ts';
import { MAX_RAIL_SHORTCUTS, sameShortcut, type RailShortcut, type RailShortcutKind } from '../../shared/rail.ts';
import { Tooltip } from '../design/Tooltip.tsx';
import { t } from '../i18n/index.ts';
import { defaultFolder, folderName } from '../lib/format.ts';
import { SMALL_SCREEN, useMedia } from '../lib/media.ts';
import { typedName } from '../state/commands.ts';
import { displayName } from '../state/queue.ts';
import { useSessions } from '../state/sessions.ts';
import { notHidden } from '../state/teams.ts';
import { markIcon } from './AgentMark.tsx';
import { scheduleLabel } from './AutomataDialog.tsx';
import { ContextMenu, useContextMenu } from './ContextMenu.tsx';
import { AutomatonIcon, EnterIcon, ModsIcon, MoreIcon, PipelineIcon, PlayIcon, PlusIcon, RailIcon, SearchIcon, SessionsIcon, TerminalIcon, UnpinIcon } from './Icons.tsx';
import { MenuItems, type MenuItem } from './MenuItems.tsx';
import { Modal } from './Modal.tsx';
import { useHiddenPageItems, useRailPageItems } from './RailPages.tsx';
import { Submenu } from './Submenu.tsx';
import { useCan, useCanSet } from './useCan.ts';
import { ModMark } from './ModLogo.tsx';

const NO_SHORTCUTS: readonly RailShortcut[] = [];
const NO_PINS: readonly string[] = [];
const NO_MODS: readonly ModInfo[] = [];
const SHOWN_CHOICES = 8;
const SHOWN_MODS = 6;
const POPUPS = '[role="menu"], [role="dialog"], [popover]';

const KIND_ICONS: Record<RailShortcutKind, () => ReactNode> = { pipeline: PipelineIcon, trigger: AutomatonIcon, command: TerminalIcon, session: SessionsIcon };

interface Choice extends RailShortcut { name: string; detail: string }

function useChoices(kind: RailShortcutKind): Choice[] {
  const teams = useSessions((s) => s.teams.teams);
  const triggers = useSessions((s) => s.triggers.triggers);
  const commands = useSessions((s) => s.commands);
  const sessions = useSessions((s) => s.sessions);
  return useMemo(() => {
    switch (kind) {
      case 'pipeline': return teams.map((team) => ({ kind, id: team.id, name: team.name, detail: team.note || t.teams.list.agents(team.members.filter((member) => !member.script).length) }));
      case 'trigger': return triggers.map((trigger) => ({ kind, id: trigger.id, name: trigger.name, detail: scheduleLabel(trigger) }));
      case 'command': return commands.map((command) => ({ kind, id: typedName(command), name: `/${typedName(command)}`, detail: command.description ?? '' }));
      case 'session': return Object.values(sessions).filter(notHidden).sort((a, b) => b.stateSince - a.stateSince).map((session) => ({ kind, id: session.id, name: session.title ?? displayName(session), detail: folderName(session.cwd) }));
    }
  }, [kind, teams, triggers, commands, sessions]);
}

function useShortcutName(shortcut: RailShortcut) {
  return useSessions((s) => {
    switch (shortcut.kind) {
      case 'pipeline': return s.teams.teams.find((team) => team.id === shortcut.id)?.name;
      case 'trigger': return s.triggers.triggers.find((trigger) => trigger.id === shortcut.id)?.name;
      case 'command': return `/${shortcut.id}`;
      case 'session': { const session = s.sessions[shortcut.id]; return session && (session.title ?? displayName(session)); }
    }
  });
}

function runShortcut({ kind, id }: RailShortcut, name: string, alone: boolean) {
  const s = useSessions.getState();
  switch (kind) {
    case 'pipeline': s.askTeamLaunch(id); break;
    case 'trigger': if (s.runTrigger(id)) s.toast('info', t.mods.shortcuts.started(name)); break;
    case 'command': {
      const { model, effort, permissionMode } = s.preferences;
      s.createSession({ cwd: defaultFolder(s.roots, s.preferences.defaultFolder), model, ...(effort ? { effort } : {}), permissionMode, text: `/${id}` });
      break;
    }
    case 'session': if (alone) s.showAlone(id); else s.show(id); break;
  }
}

function useAllowed(): Record<RailShortcutKind, boolean> {
  return { pipeline: useCan('launchTeam'), trigger: useCan('runTrigger'), command: useCan('create'), session: true };
}

function ShortcutButton({ shortcut }: { shortcut: RailShortcut }) {
  const name = useShortcutName(shortcut);
  const allowed = useAllowed()[shortcut.kind];
  const edits = useCanSet('railShortcuts');
  const shown = useSessions((s) => shortcut.kind === 'session' && !s.modPage && s.openIds.includes(shortcut.id));
  const { menu, close, triggers } = useContextMenu<string>();
  if (!name || !allowed) return null;
  const words = t.mods.shortcuts;
  const label = words.labels[shortcut.kind](name);
  const Icon = shortcut.kind === 'session' ? SessionsIcon : markIcon(name) ?? KIND_ICONS[shortcut.kind];
  const run = (alone = false) => runShortcut(shortcut, name, alone);
  const remove = () => {
    const { preferences, setPreferences } = useSessions.getState();
    setPreferences({ railShortcuts: (preferences.railShortcuts ?? []).filter((each) => !sameShortcut(each, shortcut)) });
  };
  const items: MenuItem[] = [
    { label: shortcut.kind === 'session' ? words.open : words.run, icon: shortcut.kind === 'session' ? <SessionsIcon /> : <PlayIcon />, run: () => run() },
    ...(edits ? [{ label: t.mods.unpin, icon: <UnpinIcon />, run: remove, apart: true }] : []),
  ];
  return (
    <span className="cp-header__pin" {...triggers('shortcut', true)}>
      <Tooltip text={label}>
        <button type="button" className="cp-header__tab" aria-pressed={shown} aria-label={label} onClick={(event) => run(event.shiftKey)}><Icon /></button>
      </Tooltip>
      {menu && <ContextMenu key={menu.id} menu={menu} label={name} onClose={close}><MenuItems items={items} close={close} /></ContextMenu>}
    </span>
  );
}

export function RailShortcuts() {
  const shortcuts = useSessions((s) => s.preferences.railShortcuts ?? NO_SHORTCUTS);
  if (!shortcuts.length) return null;
  return (
    <nav className="cp-header__tabs cp-header__pins" aria-label={t.mods.shortcuts.title}>
      {shortcuts.map((shortcut) => <ShortcutButton key={`${shortcut.kind}:${shortcut.id}`} shortcut={shortcut} />)}
    </nav>
  );
}

export function useRailMenu(pages: Parameters<typeof useHiddenPageItems>[0]) {
  const { menu, close, triggers, openBeside } = useContextMenu<string>();
  const [adding, setAdding] = useState<RailShortcutKind | null>(null);
  const pins = useSessions((s) => s.preferences.railMods ?? NO_PINS);
  const count = useSessions((s) => s.preferences.railShortcuts?.length ?? 0);
  const mods = useSessions((s) => s.mods ?? NO_MODS);
  const pinsMods = useCanSet('railMods'), addsShortcuts = useCanSet('railShortcuts'), creates = useCan('createMod'), hidesPages = useCanSet('railHidden');
  const pageItems = useRailPageItems(), hiddenItems = useHiddenPageItems(pages);
  const allowed = useAllowed();
  const small = useMedia(SMALL_SCREEN);
  const { openAddons, setPreferences } = useSessions.getState();
  const words = t.mods.shortcuts;
  const known = pins.filter((id) => mods.some((mod) => mod.id === id));
  const free = mods.filter((mod) => !mod.draft && !pins.includes(mod.id));
  const modItems: MenuItem[] = [
    ...(known.length < MAX_RAIL_MODS ? free.slice(0, SHOWN_MODS) : []).map((mod) => ({ label: mod.name, icon: <ModMark mod={mod} />, run: () => setPreferences({ railMods: [...known, mod.id] }) })),
    { label: t.mods.dashboards.allMods, icon: <ModsIcon />, run: () => openAddons('mods'), apart: true },
  ];
  const kinds = (['pipeline', 'trigger', 'command', 'session'] as const).filter((kind) => allowed[kind]);
  const full = count >= MAX_RAIL_SHORTCUTS;
  const { onContextMenu, onKeyDown, ...press } = triggers('rail', 'focused');
  const inPopup = (target: EventTarget) => !!(target as Element).closest(POPUPS);
  const still = small || !(pinsMods || addsShortcuts || hidesPages);
  const railTriggers = still ? {} : {
    ...press,
    onContextMenu: (event: Parameters<typeof onContextMenu>[0]) => { if (!inPopup(event.target)) onContextMenu(event); },
    onKeyDown: (event: Parameters<typeof onKeyDown>[0]) => { if (!inPopup(event.target)) onKeyDown(event); },
  };
  const railMore = still ? null : (
    <Tooltip text={t.mods.railMore}>
      <button type="button" className="cp-header__tab" aria-label={t.mods.railMore} aria-haspopup="menu" aria-expanded={menu !== null} {...openBeside('rail')}><MoreIcon /></button>
    </Tooltip>
  );
  const railMenu = (
    <>
      {menu && (
        <ContextMenu key={menu.id} menu={menu} label={words.menu} onClose={close}>
          {hidesPages && hiddenItems.length > 0 && <><MenuItems close={close} items={hiddenItems} /><hr className="cp-list__menu-line" /></>}
          {hidesPages && <Submenu icon={<RailIcon />} label={t.mods.railPages}><MenuItems close={close} items={pageItems} /></Submenu>}
          {pinsMods && <Submenu icon={<ModsIcon />} label={words.addMod}><MenuItems close={close} items={modItems} /></Submenu>}
          {addsShortcuts && !full && (
            <Submenu icon={<PlusIcon />} label={words.add}>
              <MenuItems close={close} items={kinds.map((kind) => { const Icon = KIND_ICONS[kind]; return { label: words.kinds[kind], icon: <Icon />, run: () => setAdding(kind) }; })} />
            </Submenu>
          )}
          {addsShortcuts && full && <MenuItems close={close} items={[{ label: words.add, title: words.full(MAX_RAIL_SHORTCUTS), icon: <PlusIcon />, run: close, disabled: true }]} />}
          {creates && <MenuItems close={close} items={[{ label: t.mods.dashboards.newMod, icon: <PlusIcon />, run: () => openAddons('mods') }]} />}
        </ContextMenu>
      )}
      {adding && <ShortcutPicker kind={adding} onClose={() => setAdding(null)} />}
    </>
  );
  return { railTriggers, railMenu, railMore };
}

function ShortcutPicker({ kind, onClose }: { kind: RailShortcutKind; onClose: () => void }) {
  const placed = useSessions((s) => s.preferences.railShortcuts ?? NO_SHORTCUTS);
  const choices = useChoices(kind);
  const [query, setQuery] = useState('');
  const [active, setActive] = useState(0);
  const words = t.mods.shortcuts;
  const wanted = query.trim().toLowerCase();
  const free = choices.filter((choice) => !placed.some((each) => sameShortcut(each, choice)));
  const found = free.filter((choice) => !wanted || `${choice.name} ${choice.detail}`.toLowerCase().includes(wanted));
  const shown = found.slice(0, SHOWN_CHOICES);
  const at = Math.min(active, shown.length - 1);
  const pick = (choice: Choice) => {
    useSessions.getState().setPreferences({ railShortcuts: [...placed, { kind: choice.kind, id: choice.id }] });
    onClose();
  };
  return (
    <Modal title={words.pick[kind]} onClose={onClose} look="palette">
      <div
        className="cp-find" data-short onKeyDown={(event) => {
          if (event.key === 'ArrowDown') { event.preventDefault(); setActive(Math.min(at + 1, shown.length - 1)); }
          else if (event.key === 'ArrowUp') { event.preventDefault(); setActive(Math.max(at - 1, 0)); }
          else if (event.key === 'Enter' && shown[at]) { event.preventDefault(); pick(shown[at]); }
        }}
      >
        <div className="cp-find__field">
          <SearchIcon />
          <input
            value={query} autoFocus autoComplete="off" spellCheck={false} placeholder={words.pick[kind]} aria-label={words.pick[kind]} role="combobox" aria-expanded="true" aria-controls="rail-choices"
            aria-activedescendant={shown[at] ? `rail-choice-${at}` : undefined} onChange={(event) => { setQuery(event.target.value); setActive(0); }}
          />
        </div>
        <div className="cp-find__list" id="rail-choices" role="listbox" aria-label={words.pick[kind]}>
          {shown.map((choice, index) => {
            const Icon = kind === 'session' ? SessionsIcon : markIcon(choice.name) ?? KIND_ICONS[kind];
            return (
              <div key={choice.id} id={`rail-choice-${index}`} role="option" aria-selected={index === at} data-active={index === at} className="cp-find__row" onMouseMove={() => { if (index !== at) setActive(index); }} onClick={() => pick(choice)}>
                <span className="cp-find__icon"><Icon /></span>
                <span className="cp-find__text">
                  <span className="cp-find__line"><span className="cp-find__name">{choice.name}</span></span>
                  {choice.detail && <span className="cp-find__detail">{choice.detail}</span>}
                </span>
              </div>
            );
          })}
          {!shown.length && <div className="cp-find__empty"><p>{wanted ? t.search.noResult(query.trim()) : words.none[kind]}</p></div>}
        </div>
        <footer className="cp-find__keys">
          <span><kbd className="cp-kbd"><EnterIcon /></kbd> {words.addKey}</span>
          <span><kbd className="cp-kbd">esc</kbd> {t.search.keys.close}</span>
          {found.length > shown.length && <span>{words.more(found.length - shown.length)}</span>}
        </footer>
      </div>
    </Modal>
  );
}
