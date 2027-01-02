import { type CSSProperties, type DragEvent, type KeyboardEvent, type MouseEvent, Fragment, type ReactNode, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import type { SessionInfo } from '../../shared/protocol.ts';
import { Tooltip } from '../design/Tooltip.tsx';
import { t } from '../i18n/index.ts';
import { TOUCH, useMedia, WIDE_LAYOUT } from '../lib/media.ts';
import { shortPath } from '../lib/format.ts';
import { readPreference, writePreference } from '../lib/preferences.ts';
import { draftedKeys, runDraft } from '../state/drafts.ts';
import { stateLabel, statusLabel } from '../state/labels.ts';
import { attentionKind, displayName, isWorking } from '../state/queue.ts';
import { hasWindowRoom, isCalm, selectSessionsCovered, tabsInOrder, useSessions } from '../state/sessions.ts';
import { mostTelling, runStatuses, sessionStatus, type Status } from '../state/status.ts';
import { fittingTabs, fixed, groupOf, neighbour } from '../state/tabs.ts';
import { runProgress } from '../state/teams.ts';
import { focusSession } from './focusSession.ts';
import { ContextMenu, moveInMenu, useContextMenu } from './ContextMenu.tsx';
import { BackIcon, CheckIcon, ChevronDownIcon, ChevronRightIcon, CloseIcon, ColumnsIcon, HistoryIcon, PencilIcon, PlusIcon, SendIcon } from './Icons.tsx';
import { MachineBadge, machineText } from './MachineBadge.tsx';
import { MenuItems, type MenuItem } from './MenuItems.tsx';
import { ScrollingName } from './ScrollingName.tsx';
import { StatusMark } from './SessionFace.tsx';
import { SessionMenuItems, useLeaving } from './SessionMenu.tsx';
import { Submenu } from './Submenu.tsx';
import { PageTabs, usePageTabs } from './TabStrip.tsx';
import { runLabel } from './TeamSalon.tsx';
import { useDismiss } from './useDismiss.ts';
import { useMenuBelow } from './useMenuBelow.ts';
import { useShortcutText } from './useShortcut.ts';

const TAB_TYPE = 'application/x-snowkite-tab';
/** a tab shrinks to this before it goes behind the button that lists the others */
const MIN_TAB = 88;
const MAX_TAB = 190;
const CHAR = 7;
const PADDING = 20;
const CROSS = 16;
const MARK = 20;
const GAP = 2;
/** the button that lists the others, a state in it, and the gap before it */
const MORE = 64;
const MAX_SECTION = 140;
const BUTTON = 30;
const GROUP_GAP = 8;
const GROUP_PADDING = 0;
/** a tab being renamed: room to read what is typed */
const RENAMING = 160;
/** the tab of the session being asked for */
const NEW_TAB = 164;

/** Whether this page shows the open sessions as tabs. */
export function useTabbed(): boolean {
  const on = useSessions((s) => s.tabs.on);
  return useMedia(WIDE_LAYOUT) && on;
}

/** The keyboard goes on from a tab, the one shown by default: the bar is another one once another session shows. */
function focusTab(id = useSessions.getState().selectedId) {
  if (id) requestAnimationFrame(() => document.querySelector<HTMLElement>(`:is(.cp-tab-strip, .cp-stack__slot:not([inert])) [data-tab="${CSS.escape(id)}"] > [role='tab']`)?.focus({ preventScroll: true }));
}

/** A tab with no room in the bar is shown to be renamed: the bar is another one by then. */
let renameNext: string | null = null;
/** How wide the bar was last: another tab shown has a bar of its own, which starts from there. */
let lastRoom = 0;
/** The tab carried by hand: what a drag brings can only be read once dropped. */
let carried: string | null = null;

/** `state`: its status in the words of the session list; `machine`: the other computer it is on, and whether it is out of reach. */
interface Tab { id: string; session: SessionInfo; name: string; status: Status; state: string; machine: string | null; preview: boolean; draft: boolean }

function Together({ tabs }: { tabs: readonly Tab[] }) {
  const status = mostTelling(tabs.map((tab) => tab.status));
  return status && <StatusMark status={status} label={statusLabel(status)} />;
}

const leastWidth = (tab: Tab) => Math.min(MIN_TAB, widthOf(tab));
const widthOf = (tab: Tab) => Math.min(MAX_TAB, PADDING + tab.name.length * CHAR + (tab.status ? MARK : 0) + (tab.draft ? MARK : 0));

/** The sections shown in the bar take their room only: the others are behind the button that lists their tabs. */
function sectionWidth({ name, folded, tabs }: { name: string | null; folded: boolean; tabs: readonly Tab[] }, first: boolean) {
  const inside = folded ? CHAR * String(tabs.length).length + 4 + (tabs.some((tab) => tab.status) ? MARK - 2 : 0) : 0;
  return (first ? 0 : GROUP_GAP) + GROUP_PADDING + (name === null ? 0 : 28 + Math.min(MAX_SECTION, name.length * CHAR) + inside + GAP);
}

function BarMenu({ label, className, button, children }: { label: string; className?: string; button: ReactNode; children: (close: () => void) => ReactNode }) {
  const [open, setOpen] = useState(false);
  const box = useRef<HTMLSpanElement>(null);
  const menu = useRef<HTMLDivElement>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const close = useCallback(() => {
    if (menu.current?.contains(document.activeElement)) trigger.current?.focus();
    setOpen(false);
  }, []);
  useDismiss(open, box, close);
  useMenuBelow(open, box, menu);
  useEffect(() => { if (open) menu.current?.querySelector<HTMLElement>('button')?.focus({ preventScroll: true }); }, [open]);
  return (
    <span className="cp-open-tabs__menu" ref={box}>
      <Tooltip text={label}>
        <button ref={trigger} type="button" className={className ?? 'cp-icon-button'} aria-label={label} aria-haspopup="menu" aria-expanded={open} onClick={() => setOpen(!open)}>{button}</button>
      </Tooltip>
      {open && <div ref={menu} className="cp-detail__menu cp-open-tabs__list" popover="manual" role="menu" aria-label={label} onKeyDown={(event) => moveInMenu(event, close)}>{children(close)}</div>}
    </span>
  );
}

function SessionRow({ session, name, status, state, onOpen, onMenu }: Tab & { onOpen: (event: MouseEvent) => void; onMenu: (event: MouseEvent) => void }) {
  const away = useSessions((s) => !!session.machine && s.machines[session.machine]?.state === 'offline');
  return (
    <button type="button" role="menuitem" onClick={onOpen} onContextMenu={onMenu}>
      <span className="cp-open-tabs__mark"><StatusMark status={status} label={state} /></span>
      <span className="cp-open-tabs__row-name">{name}</span>
      <MachineBadge session={session} />
      {!away && <small title={shortPath(session.cwd)}>{session.cwd.split(/[\\/]/).findLast(Boolean)}</small>}
    </button>
  );
}

/** The first time a tab of a session at work closes, the user learns that it goes on. */
function closeTabs(ids: readonly string[]) {
  const { sessions, closeTabs: close, toast } = useSessions.getState();
  const running = ids.find((id) => sessions[id] && isWorking(sessions[id]));
  close(ids);
  if (!running || readPreference('tab-close-told', false)) return;
  writePreference('tab-close-told', true);
  toast('info', t.focus.openTabs.goesOn(displayName(sessions[running])));
}

/** What the bar says of a session. A pipeline speaks for its run, not for the agent in front of it. */
function useFaces(current?: string) {
  const sessions = useSessions((s) => s.sessions);
  const seen = useSessions((s) => s.seen);
  const { runs, teams } = useSessions((s) => s.teams);
  const machines = useSessions((s) => s.machines);
  const previews = useSessions((s) => s.tabs.previews);
  const statuses = useMemo(() => runStatuses(runs, sessions, seen), [runs, sessions, seen]);
  const drafted = draftedKeys();
  return (id: string): Tab => {
    const session = sessions[id];
    const run = session.team ? runs.find((each) => each.id === session.team!.runId && !each.ended) : undefined;
    const ended = session.team && !run ? runs.find((each) => each.id === session.team!.runId) : undefined;
    const machine = session.machine ? machines[session.machine] : undefined;
    return {
      id, session, name: (run ?? ended)?.teamName || session.team?.name || session.title || displayName(session),
      status: run ? statuses.get(run.id) ?? null : sessionStatus(session, seen),
      state: run ? runLabel(run, teams.find((each) => each.id === run.teamId), runProgress(run, sessions, seen)) : stateLabel(session, attentionKind(session, seen)),
      machine: machine ? machineText(machine) : null, preview: previews.includes(id),
      draft: id !== current && drafted.has(session.team ? runDraft(session.team.runId) : id),
    };
  };
}

/** The tabs closed lately, to open them again; nothing without any. */
export function ClosedTabs() {
  const inTabs = useTabbed();
  const closed = useSessions((s) => s.tabs.closed);
  const sessions = useSessions((s) => s.sessions);
  const known = closed.filter((id) => sessions[id] && sessions[id].state !== 'closed');
  return inTabs && known.length > 0 && <div className="cp-closed-tabs"><ClosedMenu ids={known} /></div>;
}

function ClosedMenu({ ids, onMenu }: { ids: readonly string[]; onMenu?: (id: string, event: MouseEvent) => void }) {
  const faceOf = useFaces();
  const touch = useMedia(TOUCH);
  const words = t.focus.openTabs;
  return (
    <BarMenu label={words.closed} button={<HistoryIcon />}>
      {(close) => (
        <>
          <h3>{words.closed}</h3>
          {ids.map((id) => (
            <SessionRow
              key={id} {...faceOf(id)} onOpen={(event) => { close(); useSessions.getState().openTab(id, true); if (event.detail > 0 && !touch) focusSession(id); else focusTab(id); }}
              onMenu={(event) => { event.preventDefault(); if (onMenu) { onMenu(id, event); close(); } }}
            />
          ))}
        </>
      )}
    </BarMenu>
  );
}

/**
 * The sessions open in a window, as tabs in place of its title: gathered by section of the session list, those that do
 * not fit behind a button. Their order changes only when one is dragged. `adding`: a new session is being asked for in
 * this window, in a tab of its own.
 */
export function OpenTabs({ sessionId, adding = false, onTop = false }: { sessionId: string; adding?: boolean; onTop?: boolean }) {
  const covered = useSessions(selectSessionsCovered);
  const pages = usePageTabs();
  const pagesWidth = onTop ? pages.reduce((sum, { name }) => sum + Math.min(MAX_TAB, name.length * CHAR + 58) + GAP, 0) : 0;
  const current = adding || (onTop && covered) ? undefined : sessionId;
  const tabs = useSessions((s) => s.tabs);
  const sessions = useSessions((s) => s.sessions);
  const seen = useSessions((s) => s.seen);
  const teams = useSessions((s) => s.teams);
  const preferences = useSessions((s) => s.preferences);
  const openIds = useSessions((s) => s.openIds);
  const newKeys = useShortcutText('newSession');
  const bar = useRef<HTMLDivElement>(null);
  const [room, setRoom] = useState(lastRoom);
  const [over, setOver] = useState<{ id: string | null; after: boolean } | null>(null);
  const { menu, close: closeMenu, triggers, openAt } = useContextMenu<string>();
  const { leave, dialog } = useLeaving((id) => useSessions.getState().closeOpen(id));
  const [renaming, setRenaming] = useState(() => (renameNext === sessionId ? sessionId : null));
  const touch = useMedia(TOUCH);
  const words = t.focus.openTabs;
  const { show, keepTab, setTabs, moveTab, toggleOpen, openTab, openNewSession, closeLauncher, send } = useSessions.getState();

  useLayoutEffect(() => {
    const element = bar.current;
    if (!element) return;
    const measure = () => { lastRoom = element.clientWidth; setRoom(lastRoom); };
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    measure();
    renameNext = null;
    return () => observer.disconnect();
  }, [sessionId]);

  const drafted = draftedKeys();
  const faceOf = useFaces(current);
  const group = groupOf(tabs, sessionId) ?? [sessionId];
  const sections = tabsInOrder({ sessions, preferences, teams }, group)
    .map((section) => ({ ...section, foldable: section.name !== null, folded: section.name !== null && tabs.folded.includes(section.key), tabs: section.ids.map(faceOf) }));
  const laidOut = sections.flatMap((section) => section.tabs.filter((tab) => !section.folded || tab.id === current));
  const closed = tabs.closed.filter((id) => sessions[id] && sessions[id].state !== 'closed');
  const needed = (tab: Tab) => (tab.id === renaming ? RENAMING : leastWidth(tab) + (tab.id === current ? CROSS : 0));
  const fitting = (among: typeof sections) => {
    const chips = among.reduce((sum, section, index) => sum + sectionWidth(section, index === 0), 0);
    const ids = new Set(among.flatMap((section) => section.ids));
    return fittingTabs(
      laidOut.filter((tab) => ids.has(tab.id)).map((tab) => ({ id: tab.id, need: needed(tab) + GAP, visited: tab.id === renaming ? Infinity : tabs.visited[tab.id] })), current,
      room - chips - BUTTON * (closed.length ? 2 : 1) - (adding ? NEW_TAB : 0) - pagesWidth - (ids.size < group.length ? MORE : 0), MORE,
    );
  };
  const first = fitting(sections);
  const fit = fitting(sections.filter((section) => section.folded || section.ids.some((id) => first.has(id))));
  const hidden = laidOut.filter((tab) => !fit.has(tab.id));
  const order = laidOut.filter((tab) => fit.has(tab.id)).map((tab) => tab.id);
  const calm = group.filter((id) => id !== sessionId && isCalm({ sessions, seen, teams }, id, drafted));

  const fold = (key: string) => setTabs({ ...tabs, folded: tabs.folded.includes(key) ? tabs.folded.filter((each) => each !== key) : [...tabs.folded, key] });
  /** Clicked with a mouse, a tab hands the keyboard to its session; from the keyboard, or under a finger, it keeps it. */
  const openHidden = (id: string, event: MouseEvent) => { show(id); if (event.detail > 0 && !touch) focusSession(id); else focusTab(id); };
  const renameTab = (id: string) => {
    if (order.includes(id)) { setRenaming(id); return; }
    renameNext = id;
    openTab(id, true);
  };
  const pressTwice = (tab: Tab, event: MouseEvent) => {
    if (tab.preview) keepTab(tab.id);
    else if (!tab.session.team && !event.metaKey && !event.ctrlKey) renameTab(tab.id);
  };
  const closeFromKeyboard = (id: string) => {
    const next = neighbour(order, id);
    closeTabs([id]);
    focusTab(id === current ? undefined : next);
  };
  // the arrows go along the tabs, Enter opens: showing one reads it, which would take it out of what waits
  const onKeyDown = (id: string) => (event: KeyboardEvent<HTMLElement>) => {
    if (event.metaKey || event.altKey || event.ctrlKey) return;
    if (event.key === 'Delete') { event.preventDefault(); if (!event.repeat) closeFromKeyboard(id); return; }
    const at = order.indexOf(id);
    const to = { ArrowRight: (at + 1) % order.length, ArrowLeft: (at - 1 + order.length) % order.length, Home: 0, End: order.length - 1 }[event.key];
    if (to === undefined) return;
    event.preventDefault();
    focusTab(order[to]);
  };
  const sectionOf = (id: string) => sections.find((section) => section.ids.includes(id));
  // in its own window a tab keeps to its section: the bar follows the list's
  const lands = (id: string | null) => id === null || !carried || !group.includes(carried) || sectionOf(carried)?.ids.includes(id);
  const carries = (event: DragEvent, id: string | null) => event.dataTransfer.types.includes(TAB_TYPE) && lands(id);
  /** Where a tab carried over the bar would land: beside the tab under the pointer, or the nearest one from a gap; last past them all. */
  const spotOf = (event: DragEvent<HTMLElement>): { id: string | null; after: boolean } => {
    const boxes = [...bar.current?.querySelectorAll<HTMLElement>('[data-tab]') ?? []].map((element) => ({ id: element.dataset.tab!, box: element.getBoundingClientRect() }));
    const x = event.clientX;
    if (!boxes.some(({ box }) => x <= box.right)) return { id: null, after: false };
    const away = ({ left, right }: DOMRect) => Math.max(left - x, x - right, 0);
    const { id, box } = boxes.reduce((nearest, each) => (away(each.box) < away(nearest.box) ? each : nearest));
    return { id, after: x > box.left + box.width / 2 };
  };
  const dropTarget = {
    onDragOver: (event: DragEvent<HTMLElement>) => {
      const { id, after } = spotOf(event);
      if (!carries(event, id)) { if (over) setOver(null); return; }
      event.preventDefault();
      event.stopPropagation();
      if (over?.id !== id || over.after !== after) setOver({ id, after });
    },
    onDrop: (event: DragEvent<HTMLElement>) => {
      const { id, after } = spotOf(event);
      if (!carries(event, id)) return;
      event.preventDefault();
      event.stopPropagation();
      setOver(null);
      moveTab(event.dataTransfer.getData(TAB_TYPE), sessionId, after ? group[group.indexOf(id!) + 1] ?? null : id);
    },
  };

  const tabItems = (id: string): MenuItem[] => {
    if (!group.includes(id)) return [{ label: words.reopen, icon: <HistoryIcon />, run: () => { openTab(id, true); focusTab(id); } }];
    const beside = sectionOf(id)?.ids ?? [], at = beside.indexOf(id);
    return [
      ...(tabs.previews.includes(id) ? [{ label: words.keep, icon: <CheckIcon />, run: () => setTabs(fixed(useSessions.getState().tabs, id)) }] : []),
      ...(at > 0 ? [{ label: words.moveLeft, icon: <BackIcon />, run: () => { moveTab(id, sessionId, beside[at - 1]); focusTab(id); } }] : []),
      ...(at < beside.length - 1 ? [{ label: words.moveRight, icon: <SendIcon />, run: () => { moveTab(id, sessionId, group[group.indexOf(beside[at + 1]) + 1] ?? null); focusTab(id); } }] : []),
      ...(group.length > 1 ? [{ label: words.otherWindow, icon: <ColumnsIcon />, ...(hasWindowRoom(useSessions.getState(), id) ? {} : { disabled: true, title: words.noWindowRoom }), run: () => { toggleOpen(id); focusTab(id); } }] : []),
      { label: words.close, icon: <CloseIcon />, run: () => closeFromKeyboard(id) },
    ];
  };
  const windowsFor = (id: string): MenuItem[] => openIds.flatMap((other, at) => (group.includes(other) || !sessions[other] ? [] : [{
    label: words.windowOf(at + 1, faceOf(other).name), icon: <ColumnsIcon />, run: () => { moveTab(id, other, null); focusTab(id); },
  }]));
  const othersOf = (id: string): MenuItem[] => {
    const quiet = calm.filter((other) => other !== id);
    return [
      ...(group.length > 1 ? [{ label: words.closeOthers, icon: <CloseIcon />, run: () => closeTabs(group.filter((other) => other !== id)) }] : []),
      ...(quiet.length ? [{ label: words.closeCalm, icon: <CloseIcon />, run: () => closeTabs(quiet) }] : []),
    ];
  };

  const nameField = (tab: Tab) => (
    <input
      className="cp-open-tab__rename" defaultValue={displayName(tab.session).slice(0, 40)} maxLength={40} aria-label={t.session.detail.newName} autoFocus onFocus={(event) => event.currentTarget.select()}
      onBlur={(event) => { if (event.currentTarget.value !== event.currentTarget.defaultValue) rename(tab.session, event.currentTarget.value); else setRenaming(null); }}
      onKeyDown={(event) => {
        event.stopPropagation();
        if (event.key === 'Enter') { event.currentTarget.blur(); focusTab(tab.id); }
        if (event.key === 'Escape') { setRenaming(null); focusTab(tab.id); }
      }}
    />
  );
  const rename = (session: SessionInfo, typed: string) => {
    setRenaming(null);
    const name = typed.trim();
    if (name && name !== displayName(session)) send({ t: 'rename', sessionId: session.id, name });
  };

  const tabButton = (tab: Tab) => {
    const shown = tab.id === current;
    const { onKeyDown: menuKey, ...others } = triggers(tab.id);
    return (
      <div
        key={tab.id} className="cp-open-tab" style={{ '--tab-min': `${needed(tab)}px` } as CSSProperties} data-tab={tab.id} data-renaming={renaming === tab.id || undefined} data-shown={shown || undefined} data-preview={tab.preview || undefined} data-drop={over?.id === tab.id ? (over.after ? 'after' : 'before') : undefined}
        draggable={!touch && renaming !== tab.id} onDragStart={(event) => { carried = tab.id; event.dataTransfer.setData(TAB_TYPE, tab.id); event.dataTransfer.effectAllowed = 'move'; }} onDragEnd={() => { carried = null; setOver(null); }} {...others}
        onAuxClick={(event) => { if (event.button === 1) { event.preventDefault(); closeTabs([tab.id]); } }}
      >
        {renaming === tab.id ? nameField(tab) : <button
          type="button" role="tab" className="cp-open-tab__name" aria-selected={shown} aria-keyshortcuts="Delete" tabIndex={shown || (adding && tab.id === order[0]) ? 0 : -1}
          onClick={(event) => { if (event.metaKey || event.ctrlKey) toggleOpen(tab.id); else if (!shown || event.detail < 2) openHidden(tab.id, event); }} onDoubleClick={(event) => { event.stopPropagation(); pressTwice(tab, event); }}
          onKeyDown={(event) => { menuKey(event); onKeyDown(tab.id)(event); }}
        >
          {tab.status && <span className="cp-open-tabs__mark"><StatusMark status={tab.status} label={tab.state} /></span>}
          <ScrollingName className="cp-open-tab__text">{tab.name}</ScrollingName>
          {tab.machine && <span className="cp-sr-only">{tab.machine}</span>}
          {tab.preview && <span className="cp-sr-only">{words.preview}</span>}
          {tab.draft && <span className="cp-open-tab__draft" role="img" aria-label={words.draft}><PencilIcon /></span>}
        </button>}
        <button type="button" className="cp-open-tab__close" tabIndex={-1} aria-label={words.closeOne(tab.name)} title={words.close} onClick={() => closeFromKeyboard(tab.id)}><CloseIcon /></button>
      </div>
    );
  };

  return (
    <div
      className="cp-open-tabs" ref={bar} data-drop={over && over.id === null ? 'end' : undefined} {...dropTarget}
      onDragLeave={(event) => { if (!event.currentTarget.contains(event.relatedTarget as Node | null)) setOver(null); }}
    >
      {sections.map((section) => {
        const inBar = section.tabs.filter((tab) => fit.has(tab.id) && (!section.folded || tab.id === current));
        const away = section.tabs.filter((tab) => !inBar.includes(tab));
        if (!inBar.length && !section.folded) return null;
        return (
          <div key={section.key} className="cp-open-tabs__group" style={{ '--group-min': `${inBar.reduce((sum, tab) => sum + needed(tab) + GAP, sectionWidth(section, true))}px` } as CSSProperties}>
            {section.foldable && (
              <button type="button" className="cp-open-tabs__section" aria-expanded={!section.folded} title={section.folded ? words.unfold(section.name!) : words.fold(section.name!)} onClick={() => fold(section.key)}>
                {section.folded ? <ChevronRightIcon /> : <ChevronDownIcon />}<span className="cp-open-tabs__section-name">{section.name}</span>
                {section.folded && away.length > 0 && <small>{away.length}</small>}
                {section.folded && <Together tabs={away} />}
              </button>
            )}
            {inBar.length > 0 && <div className="cp-open-tabs__tabs" role="tablist" aria-label={section.name ?? words.label}>{inBar.map(tabButton)}</div>}
          </div>
        );
      })}
      {hidden.length > 0 && (
        <BarMenu label={words.more(hidden.length)} className="cp-open-tabs__more" button={<>+{hidden.length}<Together tabs={hidden} /></>}>
          {(close) => (
            <>
              <h3>{words.noRoom}</h3>
              {sections.map((section) => ({ ...section, tabs: section.tabs.filter((tab) => hidden.includes(tab)) })).filter((section) => section.tabs.length > 0).map((section) => (
                <Fragment key={section.key}>
                  {section.name !== null && <h3>{section.name}</h3>}
                  {section.tabs.map((tab) => <SessionRow key={tab.id} {...tab} onOpen={(event) => { close(); openHidden(tab.id, event); }} onMenu={(event) => { openAt(tab.id, event); close(); }} />)}
                </Fragment>
              ))}
              {calm.length > 0 && <hr className="cp-detail__separator" />}
              {calm.length > 0 && <MenuItems close={close} items={[{ label: words.closeAllCalm, icon: <CloseIcon />, run: () => closeTabs(calm) }]} />}
            </>
          )}
        </BarMenu>
      )}
      {onTop && <PageTabs />}
      {adding ? (
        <div className="cp-open-tabs__group" data-adding="true"><div className="cp-open-tab" data-shown="true">
          <span className="cp-open-tab__name"><PencilIcon /><span className="cp-open-tab__text">{t.focus.newSession}</span></span>
          <button type="button" className="cp-open-tab__close" aria-label={words.closeOne(t.focus.newSession)} title={words.close} onClick={() => { closeLauncher(); focusTab(); }}><CloseIcon /></button>
        </div></div>
      ) : (
        <Tooltip text={words.add(newKeys)}>
          <button type="button" className="cp-icon-button" aria-label={t.focus.newSession} onClick={() => openNewSession({})}><PlusIcon /></button>
        </Tooltip>
      )}
      {closed.length > 0 && <ClosedMenu ids={closed} onMenu={openAt} />}
      {menu && sessions[menu.target] && (
        <ContextMenu key={menu.id} menu={menu} label={faceOf(menu.target).name} onClose={closeMenu}>
          <MenuItems items={tabItems(menu.target)} close={closeMenu} />
          {group.includes(menu.target) && windowsFor(menu.target).length > 0 && <Submenu icon={<ColumnsIcon />} label={words.moveTo}><MenuItems items={windowsFor(menu.target)} close={closeMenu} /></Submenu>}
          {group.includes(menu.target) && othersOf(menu.target).length > 0 && <Submenu icon={<CloseIcon />} label={words.closeMore}><MenuItems items={othersOf(menu.target)} close={closeMenu} /></Submenu>}
          <hr className="cp-list__menu-line" />
          <SessionMenuItems
            inList session={sessions[menu.target]} close={closeMenu} onRename={sessions[menu.target].team ? undefined : () => renameTab(menu.target)}
            onLeave={sessions[menu.target].team ? undefined : (leaving) => leave(sessions[menu.target], leaving)}
          />
        </ContextMenu>
      )}
      {dialog}
    </div>
  );
}
