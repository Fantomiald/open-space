import { type DragEvent, type KeyboardEvent, type ReactNode, useCallback, useLayoutEffect, useMemo, useRef, useState } from 'react';
import type { SessionInfo } from '../../shared/protocol.ts';
import { Tooltip } from '../design/Tooltip.tsx';
import { t } from '../i18n/index.ts';
import { useMedia, WIDE_LAYOUT } from '../lib/media.ts';
import { homeRelative } from '../lib/format.ts';
import { readPreference, writePreference } from '../lib/preferences.ts';
import { readDraft, runDraft } from '../state/drafts.ts';
import { isRunning, stateLabel } from '../state/labels.ts';
import { mostUrgent, needOf, type Need } from '../state/list-groups.ts';
import { attentionKind, displayName } from '../state/queue.ts';
import { isCalm, tabsInOrder, useSessions } from '../state/sessions.ts';
import { runStatuses, sessionStatus, type Status } from '../state/status.ts';
import { fittingTabs, fixed, groupOf } from '../state/tabs.ts';
import { ContextMenu, useContextMenu } from './ContextMenu.tsx';
import { CheckIcon, ChevronDownIcon, ChevronRightIcon, CloseIcon, ColumnsIcon, HistoryIcon, PencilIcon, PlusIcon } from './Icons.tsx';
import { MenuItems, type MenuItem } from './MenuItems.tsx';
import { StatusMark } from './SessionFace.tsx';
import { SessionMenuItems, useLeaving } from './SessionMenu.tsx';
import { Submenu } from './Submenu.tsx';
import { useDismiss } from './useDismiss.ts';
import { useMenuBelow } from './useMenuBelow.ts';
import { useShortcutText } from './useShortcut.ts';

const TAB_TYPE = 'application/x-atrium-tab';
/** a tab shrinks to this before it goes behind the button that lists the others */
const MIN_TAB = 88;
const MAX_TAB = 184;
const CHAR = 7;
const PADDING = 22;
const MARK = 20;
const GAP = 2;
const MORE = 50;
const BUTTON = 30;
/** the tab of the session being asked for */
const NEW_TAB = 140;

/** Whether this page shows the open sessions as tabs. */
export function useTabbed(): boolean {
  const on = useSessions((s) => s.tabs.on);
  return useMedia(WIDE_LAYOUT) && on;
}

/** The tab chosen in the bar: the bar is another one once its session shows, and the keyboard goes on from there. */
let focusNext: string | null = null;

interface Tab { id: string; session: SessionInfo; name: string; status: Status; need: Need | null; preview: boolean; draft: boolean }

const STATUS_OF: Readonly<Record<Need, Status>> = { ask: 'permission', error: 'error', finished: 'finished' };

/** What several tabs say together: what waits for the user first, then who works. */
function together(tabs: readonly Tab[]): Status {
  const need = mostUrgent(tabs.map((tab) => tab.need));
  if (need) return STATUS_OF[need];
  return tabs.some((tab) => tab.status === 'working' || tab.status === 'compacting') ? 'working' : null;
}

const widthOf = (tab: Tab) => Math.min(MAX_TAB, PADDING + tab.name.length * CHAR + (tab.status ? MARK : 0) + (tab.draft ? MARK : 0));

function BarMenu({ label, className, button, children }: { label: string; className?: string; button: ReactNode; children: (close: () => void) => ReactNode }) {
  const [open, setOpen] = useState(false);
  const box = useRef<HTMLSpanElement>(null);
  const menu = useRef<HTMLDivElement>(null);
  const close = useCallback(() => setOpen(false), []);
  useDismiss(open, box, close);
  useMenuBelow(open, box, menu);
  return (
    <span className="cp-open-tabs__menu" ref={box}>
      <Tooltip text={label}>
        <button type="button" className={className ?? 'cp-icon-button'} aria-label={label} aria-haspopup="menu" aria-expanded={open} onClick={() => setOpen(!open)}>{button}</button>
      </Tooltip>
      {open && <div ref={menu} className="cp-detail__menu cp-open-tabs__list" popover="manual" role="menu" aria-label={label}>{children(close)}</div>}
    </span>
  );
}

function SessionRow({ session, name, status, onOpen }: { session: SessionInfo; name: string; status: Status; onOpen: () => void }) {
  return (
    <button type="button" role="menuitem" onClick={onOpen}>
      <span className="cp-open-tabs__mark">{status ? <StatusMark status={status} /> : <i />}</span>
      <span className="cp-open-tabs__row-name">{name}</span>
      <small title={homeRelative(session.cwd)}>{session.cwd.split(/[\\/]/).findLast(Boolean)}</small>
    </button>
  );
}

/** The first time a tab of a session at work closes, the user learns that it goes on. */
function closeTabs(ids: readonly string[]) {
  const { sessions, closeTabs: close, toast } = useSessions.getState();
  const running = ids.find((id) => sessions[id] && isRunning(sessions[id]));
  close(ids);
  if (!running || readPreference('tab-close-told', false)) return;
  writePreference('tab-close-told', true);
  toast('info', t.focus.openTabs.goesOn(displayName(sessions[running])));
}

/**
 * The sessions open in a window, as tabs in place of its title: gathered by section of the session list, those that do
 * not fit behind a button. Their order changes only when one is dragged. `adding`: a new session is being asked for in
 * this window, in a tab of its own.
 */
export function OpenTabs({ sessionId, adding = false }: { sessionId: string; adding?: boolean }) {
  const current = adding ? undefined : sessionId;
  const tabs = useSessions((s) => s.tabs);
  const sessions = useSessions((s) => s.sessions);
  const seen = useSessions((s) => s.seen);
  const teams = useSessions((s) => s.teams);
  const { runs } = teams;
  const preferences = useSessions((s) => s.preferences);
  const newKeys = useShortcutText('newSession');
  const bar = useRef<HTMLDivElement>(null);
  const [room, setRoom] = useState(0);
  const [over, setOver] = useState<{ id: string | null; after: boolean } | null>(null);
  const { menu, close: closeMenu, triggers } = useContextMenu<string>();
  const { leave, dialog } = useLeaving((id) => useSessions.getState().closeOpen(id));
  const [renaming, setRenaming] = useState<string | null>(null);
  const words = t.focus.openTabs;
  const { show, keepTab, setTabs, moveTab, toggleOpen, openTab, openNewSession, closeLauncher, send } = useSessions.getState();

  useLayoutEffect(() => {
    const element = bar.current;
    if (!element) return;
    const measure = () => setRoom(element.clientWidth);
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    measure();
    if (focusNext === sessionId) element.querySelector<HTMLElement>('[role="tab"][aria-selected="true"]')?.focus();
    focusNext = null;
    return () => observer.disconnect();
  }, [sessionId]);

  const statuses = useMemo(() => runStatuses(runs, sessions, seen), [runs, sessions, seen]);
  const faceOf = (id: string): Tab => {
    const session = sessions[id];
    const run = session.team ? runs.find((each) => each.id === session.team!.runId) : undefined;
    return {
      id, session, name: run?.teamName || session.team?.name || session.title || displayName(session),
      status: run && !run.ended ? statuses.get(run.id) ?? null : sessionStatus(session, seen),
      need: needOf(session, seen, statuses), preview: tabs.previews.includes(id),
      draft: id !== current && readDraft(session.team ? runDraft(session.team.runId) : id) !== '',
    };
  };
  const group = groupOf(tabs, sessionId) ?? [sessionId];
  const sections = tabsInOrder({ sessions, preferences, teams }, group)
    .map((section) => ({ ...section, foldable: section.name !== null, folded: section.name !== null && tabs.folded.includes(section.key), tabs: section.ids.map(faceOf) }));
  const laidOut = sections.flatMap((section) => section.tabs.filter((tab) => !section.folded || tab.id === current));
  const chips = sections.reduce((sum, { name, folded }, index) => sum + (index ? 13 : 0) + (name === null ? 0 : 24 + name.length * CHAR + (folded ? 28 : 0)), 0);
  const closed = tabs.closed.filter((id) => sessions[id] && sessions[id].state !== 'closed');
  const fit = fittingTabs(laidOut.map((tab) => ({ id: tab.id, need: Math.min(MIN_TAB, widthOf(tab)) + GAP })), current, room - chips - BUTTON * (closed.length ? 2 : 1) - (adding ? NEW_TAB : 0), MORE);
  const hidden = laidOut.filter((tab) => !fit.has(tab.id));
  const order = laidOut.filter((tab) => fit.has(tab.id)).map((tab) => tab.id);
  const calm = group.filter((id) => id !== sessionId && isCalm({ sessions, seen }, id));

  const fold = (key: string) => setTabs({ ...tabs, folded: tabs.folded.includes(key) ? tabs.folded.filter((each) => each !== key) : [...tabs.folded, key] });
  const onKeyDown = (id: string) => (event: KeyboardEvent<HTMLElement>) => {
    if (event.key === 'Delete' || event.key === 'Backspace') { event.preventDefault(); closeTabs([id]); return; }
    const step = { ArrowRight: 1, ArrowLeft: -1 }[event.key];
    if (!step || event.metaKey || event.altKey || event.ctrlKey) return;
    event.preventDefault();
    const next = order[(order.indexOf(id) + step + order.length) % order.length];
    if (next === id) return;
    focusNext = next;
    show(next);
  };
  const carries = (event: DragEvent) => event.dataTransfer.types.includes(TAB_TYPE);
  const isAfter = (event: DragEvent<HTMLElement>) => { const box = event.currentTarget.getBoundingClientRect(); return event.clientX > box.left + box.width / 2; };
  const dropOn = (id: string | null) => ({
    onDragOver: (event: DragEvent<HTMLElement>) => {
      if (!carries(event)) return;
      event.preventDefault();
      event.stopPropagation();
      const after = id !== null && isAfter(event);
      if (over?.id !== id || over.after !== after) setOver({ id, after });
    },
    onDrop: (event: DragEvent<HTMLElement>) => {
      if (!carries(event)) return;
      event.preventDefault();
      event.stopPropagation();
      const after = id !== null && isAfter(event);
      setOver(null);
      moveTab(event.dataTransfer.getData(TAB_TYPE), sessionId, after ? group[group.indexOf(id!) + 1] ?? null : id);
    },
  });

  const tabItems = (id: string): MenuItem[] => [
    ...(tabs.previews.includes(id) ? [{ label: words.keep, icon: <CheckIcon />, run: () => setTabs(fixed(useSessions.getState().tabs, id)) }] : []),
    ...(group.length > 1 ? [{ label: words.otherWindow, icon: <ColumnsIcon />, run: () => toggleOpen(id) }] : []),
    { label: words.close, icon: <CloseIcon />, run: () => closeTabs([id]) },
  ];
  const othersOf = (id: string): MenuItem[] => [
    ...(group.length > 1 ? [{ label: words.closeOthers, icon: <CloseIcon />, run: () => closeTabs(group.filter((other) => other !== id)) }] : []),
    ...(calm.length ? [{ label: words.closeCalm, icon: <CloseIcon />, run: () => closeTabs(calm) }] : []),
  ];

  const nameField = (tab: Tab) => (
    <input
      className="cp-open-tab__rename" defaultValue={displayName(tab.session).slice(0, 40)} maxLength={40} aria-label={t.session.detail.newName} autoFocus onFocus={(event) => event.currentTarget.select()}
      onBlur={(event) => rename(tab.session, event.currentTarget.value)}
      onKeyDown={(event) => {
        event.stopPropagation();
        if (event.key === 'Enter') event.currentTarget.blur();
        if (event.key === 'Escape') setRenaming(null);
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
        key={tab.id} className="cp-open-tab" data-shown={shown || undefined} data-preview={tab.preview || undefined} data-drop={over?.id === tab.id ? (over.after ? 'after' : 'before') : undefined}
        draggable={renaming !== tab.id} onDragStart={(event) => { event.dataTransfer.setData(TAB_TYPE, tab.id); event.dataTransfer.effectAllowed = 'move'; }} onDragEnd={() => setOver(null)} {...dropOn(tab.id)} {...others}
        onAuxClick={(event) => { if (event.button === 1) { event.preventDefault(); closeTabs([tab.id]); } }}
      >
        {renaming === tab.id ? nameField(tab) : <button
          type="button" role="tab" className="cp-open-tab__name" aria-selected={shown} tabIndex={shown ? 0 : -1} title={`${tab.name}\n${stateLabel(tab.session, attentionKind(tab.session, seen))}${tab.preview ? `\n${words.previewHint}` : ''}`}
          onClick={(event) => { if (event.metaKey || event.ctrlKey) toggleOpen(tab.id); else if (!shown) { focusNext = tab.id; show(tab.id); } }} onDoubleClick={(event) => { event.stopPropagation(); keepTab(tab.id); }}
          onKeyDown={(event) => { menuKey(event); onKeyDown(tab.id)(event); }}
        >
          {tab.status && <span className="cp-open-tabs__mark"><StatusMark status={tab.status} /></span>}
          <span className="cp-open-tab__text">{tab.name}</span>
          {tab.draft && <span className="cp-open-tab__draft" role="img" aria-label={words.draft} title={words.draft}><PencilIcon /></span>}
        </button>}
        <button type="button" className="cp-open-tab__close" tabIndex={-1} aria-label={words.closeOne(tab.name)} title={words.close} onClick={() => closeTabs([tab.id])}><CloseIcon /></button>
      </div>
    );
  };

  return (
    <div
      className="cp-open-tabs" ref={bar} data-drop={over && over.id === null ? 'end' : undefined} {...dropOn(null)}
      onDragLeave={(event) => { if (!event.currentTarget.contains(event.relatedTarget as Node | null)) setOver(null); }}
    >
      {sections.map((section) => {
        const inBar = section.tabs.filter((tab) => fit.has(tab.id) && (!section.folded || tab.id === current));
        const away = section.tabs.filter((tab) => !inBar.includes(tab));
        if (!inBar.length && !section.folded) return null;
        return (
          <div key={section.key} className="cp-open-tabs__group">
            {section.foldable && (
              <button type="button" className="cp-open-tabs__section" aria-expanded={!section.folded} title={section.folded ? words.unfold(section.name!) : words.fold(section.name!)} onClick={() => fold(section.key)}>
                {section.folded ? <ChevronRightIcon /> : <ChevronDownIcon />}{section.name}
                {section.folded && away.length > 0 && <small>{away.length}</small>}
                {section.folded && together(away) && <StatusMark status={together(away)} />}
              </button>
            )}
            {inBar.length > 0 && <div className="cp-open-tabs__tabs" role="tablist" aria-label={section.name ?? words.label}>{inBar.map(tabButton)}</div>}
          </div>
        );
      })}
      {hidden.length > 0 && (
        <BarMenu label={words.more(hidden.length)} className="cp-open-tabs__more" button={<>+{hidden.length}{together(hidden) && <StatusMark status={together(hidden)} />}</>}>
          {(close) => (
            <>
              <h3>{words.noRoom}</h3>
              {hidden.map((tab) => <SessionRow key={tab.id} {...tab} onOpen={() => { close(); show(tab.id); }} />)}
              {calm.length > 0 && <hr className="cp-detail__separator" />}
              {calm.length > 0 && <MenuItems close={close} items={[{ label: words.closeAllCalm, icon: <CloseIcon />, run: () => closeTabs(calm) }]} />}
            </>
          )}
        </BarMenu>
      )}
      {adding ? (
        <div className="cp-open-tab" data-shown="true" data-new="true">
          <span className="cp-open-tab__name"><span className="cp-open-tab__text">{t.focus.newSession}</span></span>
          <button type="button" className="cp-open-tab__close" aria-label={words.closeOne(t.focus.newSession)} title={words.close} onClick={closeLauncher}><CloseIcon /></button>
        </div>
      ) : (
        <Tooltip text={words.add(newKeys)}>
          <button type="button" className="cp-icon-button" aria-label={t.focus.newSession} onClick={() => openNewSession({})}><PlusIcon /></button>
        </Tooltip>
      )}
      {closed.length > 0 && (
        <BarMenu label={words.closed} button={<HistoryIcon />}>
          {(close) => (
            <>
              <h3>{words.closed}</h3>
              {closed.map((id) => <SessionRow key={id} {...faceOf(id)} onOpen={() => { close(); openTab(id, true); }} />)}
            </>
          )}
        </BarMenu>
      )}
      {menu && sessions[menu.target] && (
        <ContextMenu key={menu.id} menu={menu} label={faceOf(menu.target).name} onClose={closeMenu}>
          <MenuItems items={tabItems(menu.target)} close={closeMenu} />
          {othersOf(menu.target).length > 0 && <Submenu icon={<CloseIcon />} label={words.closeMore}><MenuItems items={othersOf(menu.target)} close={closeMenu} /></Submenu>}
          <hr className="cp-list__menu-line" />
          <SessionMenuItems
            inList session={sessions[menu.target]} close={closeMenu} onRename={sessions[menu.target].team ? undefined : () => setRenaming(menu.target)}
            onLeave={sessions[menu.target].team ? undefined : (leaving) => leave(sessions[menu.target], leaving)}
          />
        </ContextMenu>
      )}
      {dialog}
    </div>
  );
}
