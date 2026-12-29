import { usableSnippets } from '../state/snippets.ts';
import { writeSnippet } from './writeSnippet.ts';
import { useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import type { ModInfo } from '../../shared/mods.ts';
import type { RailPage } from '../../shared/rail.ts';
import { foldQuery } from '../../shared/search.ts';
import { locale, t } from '../i18n/index.ts';
import { defaultFolder, folderName, formatClock, plainText } from '../lib/format.ts';
import { shownFolder } from '../state/worktrees.ts';
import { nativeView, ownCommand, typedName, withOwnCommands } from '../state/commands.ts';
import { FILTERS, filterCounts, isCommandQuery, searchResults, type Action, type Filter, type Group, type Result } from '../state/search.ts';
import { openModAsUsual } from '../state/mod-opening.ts';
import { commandsIn, useSessions } from '../state/sessions.ts';
import { SMALL_SCREEN, useMedia } from '../lib/media.ts';
import { usePhone } from '../lib/phone.ts';
import { can, canSet, isLimited } from '../state/scope.ts';
import type { DeviceScope } from '../../shared/devices.ts';
import { MODIFIER } from '../lib/platform.ts';
import { openTerminal } from '../state/terminals.ts';
import { settingEntries } from '../state/settings-index.ts';
import {
  CheckIcon, AutomatonIcon, BellIcon, BranchIcon, ChartIcon, CostIcon, EnterIcon, FileIcon, KeyboardIcon, McpIcon, ModsIcon, NotesIcon, PipelineIcon, PlusIcon, RailIcon, SearchIcon, SettingsIcon, SoundIcon, TerminalIcon, TidyIcon, WeekIcon, DashboardIcon } from './Icons.tsx';
import { Modal } from './Modal.tsx';
import { runOwnCommand } from './ownCommands.ts';
import { toggleRailPage, useRailPages } from './RailPages.tsx';
import { SessionPin } from './SessionFace.tsx';
import { SessionTitle } from './SessionTitle.tsx';
import { MachineBadge } from './MachineBadge.tsx';
import { Segmented } from './Segmented.tsx';
import { Snippet } from './Snippet.tsx';
import { TagChips } from './TagChips.tsx';
import { useShortcutText } from './useShortcut.ts';
import { dashboardsShown } from '../state/dashboards-shown.ts';
import { ModMark } from './ModLogo.tsx';

const NO_MODS: ModInfo[] = [];
/** The id of the action that opens a mod: this, then the mod's id. */
const MOD_ACTION = 'mod:';
/** The id of the action that puts a hidden page back in the rail: this, then the page. */
const RAIL_ACTION = 'rail:';
const SNIPPET_ACTION = 'snippet:';
const NO_PAGES: readonly RailPage[] = [];
/** How long the field waits after a key before it searches the threads again. */
const TYPING_PAUSE_MS = 140;

/** Everything the palette can do on its own, in the order shown when nothing is typed. */
const ACTION_IDS = ['newSession', 'openFile', 'searchFiles', 'tools', 'mods', 'pipelines', 'dashboards', 'usage', 'rewind', 'settings', 'board', 'tidyWindows', 'recap', 'automata', 'newAutomaton', 'shortcuts', 'terminal', 'branches', 'sound', 'notifications'] as const;
type ActionId = (typeof ACTION_IDS)[number];

const DESKTOP_ONLY: ReadonlySet<ActionId> = new Set(['tidyWindows', 'shortcuts', 'terminal']);

/** What an action sends, for those a linked phone may lack (src/state/scope.ts): the others only open a view of this page. */
const ACTION_NEEDS: Partial<Record<ActionId, (scope: DeviceScope | null) => boolean>> = {
  newSession: (scope) => can(scope, 'create'), usage: (scope) => can(scope, 'costs'), rewind: (scope) => can(scope, 'costs'),
  board: (scope) => can(scope, 'notes'), automata: (scope) => can(scope, 'saveTrigger') || can(scope, 'runTrigger'), newAutomaton: (scope) => can(scope, 'saveTrigger'),
  openFile: (scope) => can(scope, 'searchText'), searchFiles: (scope) => can(scope, 'searchText'),
  terminal: (scope) => can(scope, 'openTerminal'), tools: (scope) => can(scope, 'tools'), branches: (scope) => can(scope, 'branches'), notifications: (scope) => canSet(scope, 'notifications'),
  // the keyboard's shortcuts mean nothing on a linked phone, unless it has full access (a tablet with a keyboard)
  shortcuts: (scope) => !isLimited(scope),
};

const ACTION_ICONS: Record<ActionId, () => ReactNode> = {
  newSession: PlusIcon, openFile: FileIcon, searchFiles: SearchIcon, tools: McpIcon, mods: ModsIcon, pipelines: PipelineIcon, dashboards: DashboardIcon, usage: ChartIcon, rewind: WeekIcon, settings: SettingsIcon, board: NotesIcon, tidyWindows: TidyIcon,
  recap: CheckIcon, automata: AutomatonIcon, newAutomaton: PlusIcon, shortcuts: KeyboardIcon, terminal: TerminalIcon, branches: BranchIcon, sound: () => <SoundIcon muted={false} />, notifications: () => <BellIcon muted={false} />,
};

/** The search over everything (⌘K): sessions, what was said in their threads, commands, actions and settings. */
export function SearchPalette() {
  const open = useSessions((s) => s.paletteOpen);
  return open ? <PaletteContent /> : null;
}

/** "14:29" today, "Mon 19" this week, "Oct 3" before. */
function when(at: number, now: Date) {
  const date = new Date(at);
  if (date.toDateString() === now.toDateString()) return formatClock(at);
  if (now.getTime() - at < 6 * 86_400_000) return date.toLocaleDateString(locale(), { weekday: 'short', day: 'numeric' });
  return date.toLocaleDateString(locale(), { day: 'numeric', month: 'short' });
}


function PaletteContent() {
  const sessions = useSessions((s) => s.sessions);
  const selected = useSessions((s) => (s.selectedId ? s.sessions[s.selectedId] : undefined));
  const sound = useSessions((s) => s.sound);
  const notifications = useSessions((s) => s.preferences.notifications);
  const mods = useSessions((s) => s.mods) ?? NO_MODS;
  const searchResultsState = useSessions((s) => s.searchResults);
  const initial = useSessions((s) => s.paletteQuery);
  const scope = useSessions((s) => s.scope);
  const machines = useSessions((s) => s.machines);
  const phone = usePhone();
  const [query, setQuery] = useState(initial);
  const [filter, setFilter] = useState<Filter>('all');
  const [target, setTarget] = useState<'selected' | 'new'>(selected ? 'selected' : 'new');
  const folderCommands = useSessions((s) => commandsIn(s, target === 'selected' ? selected?.cwd : undefined, target === 'selected' ? selected?.machine : undefined));
  const forSession = target === 'selected' && selected ? selected : undefined;
  const searchKeys = useShortcutText('search');
  const commands = useMemo(() => withOwnCommands(folderCommands, !!forSession, searchKeys, forSession?.provider), [folderCommands, forSession, searchKeys]);
  const [active, setActive] = useState(0);
  const list = useRef<HTMLDivElement>(null);
  const field = useRef<HTMLInputElement>(null);
  const store = useSessions.getState;
  const words = t.search;
  const now = new Date();

  const commandMode = isCommandQuery(query);
  const typed = query.trim();
  const threadQuery = !commandMode && foldQuery(typed).length >= 2 ? typed : '';

  // the threads are searched by the server, a moment after the last key
  useEffect(() => {
    if (!threadQuery) return;
    const timer = window.setTimeout(() => store().searchThreads(threadQuery), TYPING_PAUSE_MS);
    return () => window.clearTimeout(timer);
  }, [threadQuery, store]);
  const hits = threadQuery && searchResultsState?.query === threadQuery ? searchResultsState.hits : [];
  const searching = threadQuery !== '' && searchResultsState?.query !== threadQuery;

  const hasDashboards = useSessions(dashboardsShown);
  const hidden = useSessions((s) => s.preferences.railHidden ?? NO_PAGES);
  const railPages = useRailPages();
  const small = useMedia(SMALL_SCREEN);
  const railActions = useMemo<Action[]>(
    () => (small || !canSet(scope, 'railHidden') ? [] : railPages.filter(({ page }) => hidden.includes(page)).map(({ page, label }) => ({ id: `${RAIL_ACTION}${page}`, label: words.showInRail(label), words: words.showInRailWords }))),
    [small, scope, railPages, hidden, words],
  );
  const saved = useSessions((s) => s.preferences.snippets);
  const snippetActions = useMemo((): Action[] => usableSnippets(saved).map((snippet) => ({ id: `${SNIPPET_ACTION}${snippet.id}`, label: snippet.name, words: `${t.settings.prefs.sections.snippets} ${snippet.text}` })), [saved]);
  // a linked phone without a mod has no mods to open (Header.tsx hides their button)
  const actions = useMemo<Action[]>(() => ACTION_IDS.filter((id) => (ACTION_NEEDS[id]?.(scope) ?? true) && !(phone && DESKTOP_ONLY.has(id)) && (id !== 'mods' || !isLimited(scope) || mods.length > 0) && (id !== 'dashboards' || hasDashboards) && (!!selected || (id !== 'openFile' && id !== 'searchFiles'))).map((id): Action => {
    const label = id === 'sound' ? (sound ? words.actions.soundOff : words.actions.soundOn)
      : id === 'notifications' ? (notifications ? words.actions.notificationsOff : words.actions.notificationsOn) : words.actions[id];
    const more = id === 'sound' ? words.actionWords.soundOn : id === 'notifications' ? words.actionWords.notificationsOn : words.actionWords[id];
    return { id, label, words: more };
    // each mod opens or comes to the front by its name
  }).concat(railActions, snippetActions, mods.map((mod) => ({ id: `${MOD_ACTION}${mod.id}`, label: mod.name, words: `mod ${mod.description}` }))), [sound, notifications, words, mods, scope, phone, hasDashboards, selected, railActions, snippetActions]);
  const settings = useMemo(() => settingEntries(scope), [scope]);
  const teams = useSessions((s) => s.teams.teams);
  const pipelines = useMemo(() => (can(scope, 'launchTeam') ? teams.map((team) => ({ id: team.id, name: team.name, agents: team.members.length })) : []), [teams, scope]);

  const everything = useMemo(
    () => searchResults({ query, filter: 'all', sessions: Object.values(sessions), hits, commands, actions, settings, pipelines, machines }),
    [query, sessions, hits, commands, actions, settings, pipelines, machines],
  );
  const counts = { ...filterCounts(everything), pipeline: typed && !commandMode ? Math.min(pipelines.length, 8) : 0 };
  const groups: Group[] = typed && !commandMode && filter !== 'pipeline'
    ? everything.filter((group) => filter === 'all' || group.id === filter || (filter === 'action' && group.id === 'setting'))
    : searchResults({ query, filter, sessions: Object.values(sessions), hits, commands, actions, settings, pipelines, machines });
  const flat = groups.flatMap((group) => group.results);
  const current = flat[Math.min(active, flat.length - 1)];

  useEffect(() => { setActive(0); }, [query, filter]);
  useEffect(() => {
    list.current?.querySelector('[data-active="true"]')?.scrollIntoView({ block: 'nearest' });
  }, [active, query, filter]);

  const close = () => store().openPalette(false);

  const runCommand = (text: string) => {
    const s = store();
    close();
    // Snowkite's own (/focus, /tag…): never sent to a session, nor to a new one
    const own = ownCommand(text, forSession?.provider);
    if (own) { runOwnCommand(own.name, own.argument, forSession); return; }
    // a view of Snowkite's own for the open session (/mcp, /context, /usage), rather than Claude Code's line of text
    const view = nativeView(text, forSession?.provider);
    if (target === 'selected' && selected && view) s.showPanel(view);
    else if (target === 'selected' && selected) s.sendText(selected.id, text);
    else s.openNewSession({ command: text });
  };

  const runAction = (id: string) => {
    const s = store();
    close();
    if (id.startsWith(MOD_ACTION)) { openModAsUsual(id.slice(MOD_ACTION.length)); return; }
    if (id.startsWith(SNIPPET_ACTION)) { writeSnippet(id.slice(SNIPPET_ACTION.length)); return; }
    if (id.startsWith(RAIL_ACTION)) { toggleRailPage(id.slice(RAIL_ACTION.length) as RailPage); return; }
    switch (id as ActionId) {
      case 'newSession': s.openNewSession({}); break;
      case 'openFile': s.openProjectSearch('files'); break;
      case 'searchFiles': s.openProjectSearch('text'); break;
      case 'tools': s.openAddons('tools'); break;
      case 'mods': s.openAddons('mods'); break;
      case 'pipelines': s.openTeams(true); break;
      case 'dashboards': s.setView('dashboards'); break;
      case 'usage': s.openSettings(true, 'usage'); break;
      case 'rewind': s.openSettings(true, 'usage', 'rewind'); break;
      case 'settings': s.openSettings(true); break;
      case 'board': s.openBoard(true); break;
      case 'tidyWindows': s.tidyWindows(); break;
      case 'recap': s.openRecap(true); break;
      case 'automata': s.openAutomata(true); break;
      case 'newAutomaton': s.openAutomata(true, null, null, true); break;
      case 'shortcuts': s.openSettings(true, 'shortcuts'); break;
      case 'terminal': openTerminal(s.selectedId); break;
      // the project of the open session, else of the default folder
      case 'branches': {
        const open = s.selectedId ? s.sessions[s.selectedId] : undefined;
        s.openBranches(open ? shownFolder(open) : defaultFolder(s.roots, s.preferences.defaultFolder), open?.machine);
        break;
      }
      case 'sound': s.toggleSound(); break;
      case 'notifications': s.toggleNotifications(); break;
    }
  };

  const pick = (result: Result) => {
    const s = store();
    switch (result.kind) {
      case 'session': close(); s.show(result.session.id); break;
      case 'message': close(); s.show(result.session.id); s.openSearch(true, typed); break;
      case 'setting': close(); s.openSettings(true, result.section, result.row); break;
      case 'action': runAction(result.action); break;
      case 'pipeline':
        if (!result.request) { setQuery(`${result.pipeline.name} `); field.current?.focus(); break; }
        close();
        s.launchTeam(result.pipeline.id, result.request);
        break;
      case 'command': {
        const name = `/${typedName(result.command)}`;
        // a command that takes arguments waits for them in the field
        if (result.command.argumentHint && !/\s/.test(typed)) { setQuery(`${name} `); field.current?.focus(); }
        else runCommand(/\s/.test(typed) && typed.split(/\s/)[0] === name ? typed : name);
        break;
      }
    }
  };

  const onKeyDown = (event: React.KeyboardEvent) => {
    if (event.key === 'ArrowDown') { event.preventDefault(); setActive((index) => Math.min(index + 1, flat.length - 1)); }
    else if (event.key === 'ArrowUp') { event.preventDefault(); setActive((index) => Math.max(index - 1, 0)); }
    else if (event.key === 'Enter') {
      event.preventDefault();
      // "/command its arguments" goes as typed, even when the list shows another command
      if (commandMode && /\s/.test(typed)) runCommand(typed);
      else if (current?.kind === 'pipeline' && !(event.metaKey || event.ctrlKey)) return;
      else if (current) pick(current);
    } else if (event.key === 'Tab' && commandMode) {
      event.preventDefault();
      if (current?.kind === 'command') setQuery(`/${typedName(current.command)} `);
    } else if (event.key === 'Tab' && typed) {
      event.preventDefault();
      const shown = FILTERS.filter((id) => id === 'all' || counts[id] > 0);
      const at = shown.indexOf(filter);
      setFilter(shown[(at + (event.shiftKey ? shown.length - 1 : 1)) % shown.length]);
    }
  };

  const line = (result: Result, index: number) => {
    const attributes = {
      id: `palette-${index}`, role: 'option', 'aria-selected': index === active, 'data-active': index === active, 'data-kind': result.kind,
      className: 'cp-find__row', onMouseMove: () => { if (index !== active) setActive(index); }, onClick: () => pick(result),
    } as const;
    switch (result.kind) {
      case 'session': return (
        <div key={result.key} {...attributes}>
          <SessionPin session={result.session} resting={result.session.resting === true} tile />
          <span className="cp-find__text">
            <span className="cp-find__line">
              <SessionTitle session={result.session} className="cp-find__name" />
              <MachineBadge session={result.session} />
              <TagChips tags={result.session.tags} />
              <span className="cp-find__when">{when(result.session.stateSince, now)}</span>
            </span>
            <span className="cp-find__detail"><span className="cp-find__folder">{folderName(shownFolder(result.session))}</span>{result.session.lastMessage && <> · {plainText(result.session.lastMessage)}</>}</span>
          </span>
        </div>
      );
      case 'message': return (
        <div key={result.key} {...attributes}>
          <SessionPin session={result.session} resting={result.session.resting === true} tile />
          <span className="cp-find__text">
            <span className="cp-find__line">
              <SessionTitle session={result.session} className="cp-find__name" />
              <MachineBadge session={result.session} />
              {result.hit.who !== 'agent' && <span className="cp-find__who" data-who={result.hit.who}>{result.hit.who === 'user' ? words.you : words.peer}</span>}
              <span className="cp-find__when">{when(result.hit.at, now)}</span>
            </span>
            <span className="cp-find__detail"><Snippet text={result.hit.snippet} start={result.hit.start} length={result.hit.length} /></span>
          </span>
        </div>
      );
      case 'pipeline': return (
        <div key={result.key} {...attributes}>
          <span className="cp-find__icon"><PipelineIcon /></span>
          <span className="cp-find__text">
            <span className="cp-find__line">
              <span className="cp-find__name">{words.launchPipeline(result.pipeline.name)}</span>
              <span className="cp-find__hint">{result.request ? words.asRequest(result.request) : words.typeRequest}</span>
              <span className="cp-find__when">{words.agents(result.pipeline.agents)}</span>
              {result.request && <kbd className="cp-kbd">{MODIFIER}<EnterIcon /></kbd>}
            </span>
          </span>
        </div>
      );
      case 'command': return (
        <div key={result.key} {...attributes}>
          <span className="cp-find__text">
            <span className="cp-find__line"><span className="cp-find__name cp-find__mono">/{typedName(result.command)}</span>{result.command.argumentHint && <span className="cp-find__hint">{result.command.argumentHint}</span>}</span>
            {result.command.description && <span className="cp-find__detail">{result.command.description}</span>}
          </span>
        </div>
      );
      case 'action': {
        const mod = result.action.startsWith(MOD_ACTION) ? mods.find((each) => `${MOD_ACTION}${each.id}` === result.action) : undefined;
        const ActionIcon = result.action.startsWith(RAIL_ACTION) ? RailIcon : result.action.startsWith(SNIPPET_ACTION) ? NotesIcon : ACTION_ICONS[result.action as ActionId];
        return (
          <div key={result.key} {...attributes}>
            <span className="cp-find__icon">{mod ? <ModMark mod={mod} /> : ActionIcon ? <ActionIcon /> : <CostIcon />}</span>
            <span className="cp-find__text"><span className="cp-find__line"><span className="cp-find__name">{result.label}</span></span></span>
          </div>
        );
      }
      case 'setting': return (
        <div key={result.key} {...attributes}>
          <span className="cp-find__icon"><SettingsIcon /></span>
          <span className="cp-find__text"><span className="cp-find__line"><span className="cp-find__name">{result.label}</span><span className="cp-find__when">{result.sectionLabel}</span></span></span>
        </div>
      );
    }
  };

  let index = 0;
  return (
    <Modal title={words.title} onClose={close} look="palette">
      <div className="cp-find" onKeyDown={onKeyDown}>
        <div className="cp-find__field">
          <SearchIcon />
          <label className="cp-sr-only" htmlFor="palette-query">{words.field}</label>
          <input
            ref={field} id="palette-query" value={query} autoFocus autoComplete="off" spellCheck={false}
            placeholder={commandMode ? words.commandPlaceholder : words.placeholder}
            onChange={(event) => setQuery(event.target.value)}
            role="combobox" aria-expanded="true" aria-controls="palette-list" aria-activedescendant={current ? `palette-${flat.indexOf(current)}` : undefined}
          />
        </div>
        {commandMode ? (
          <div className="cp-find__bar">
            <span className="cp-find__label">{words.sendTo}</span>
            <div className="cp-segmented" role="radiogroup" aria-label={words.sendTo}>
              {selected && <button type="button" role="radio" aria-checked={target === 'selected'} onClick={() => setTarget('selected')}>{selected.name}</button>}
              <button type="button" role="radio" aria-checked={target === 'new' || !selected} onClick={() => setTarget('new')}>{words.newSession}</button>
            </div>
          </div>
        ) : typed ? (
          <div className="cp-find__bar">
            <Segmented label={words.filtersLabel} value={filter} onChange={(id) => { setFilter(id); field.current?.focus(); }} items={FILTERS.filter((id) => id === 'all' || counts[id] > 0 || id === filter).map((id) => ({
              key: id, label: <>{words.filters[id]} <span className="cp-find__count">{counts[id]}</span></>,
            }))} />
            {searching && <span className="cp-find__busy" role="status">{words.searching}</span>}
          </div>
        ) : null}
        <div className="cp-find__list" id="palette-list" role="listbox" aria-label={words.results} ref={list}>
          {groups.map((group) => (
            <section key={group.id} className="cp-find__group" aria-label={words.groups[group.id]}>
              <h3 className="cp-find__heading">{words.groups[group.id]}</h3>
              {group.results.map((result) => line(result, index++))}
            </section>
          ))}
          {flat.length === 0 && !searching && (
            <div className="cp-find__empty">
              <p>{commandMode ? words.noCommand : words.noResult(typed)}</p>
              {!commandMode && <p className="cp-muted">{words.noResultHint}</p>}
            </div>
          )}
        </div>
        <footer className="cp-find__keys">
          <span><kbd className="cp-kbd">↑</kbd><kbd className="cp-kbd">↓</kbd> {words.keys.navigate}</span>
          <span><kbd className="cp-kbd"><EnterIcon /></kbd> {words.keys.open}</span>
          {(typed || commandMode) && <span><kbd className="cp-kbd">tab</kbd> {commandMode ? words.keys.complete : words.keys.filter}</span>}
          <span><kbd className="cp-kbd">esc</kbd> {words.keys.close}</span>
        </footer>
      </div>
    </Modal>
  );
}
