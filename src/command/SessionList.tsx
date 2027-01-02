// Focus mode's list of every session: those in no section, then the user's sections (src/state/list-groups.ts), and at the
// bottom those that rest. Each with its state as a tile, how long it has been so and its tags. A click opens it beside
// the open ones; a right click (a long press on a touch screen) has everything else.
import { asksUser, type TeamRun } from '../../shared/teams.ts';
import { fromSentence } from '../../shared/activity.ts';
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type DragEvent, type HTMLAttributes, type ReactNode } from 'react';
import { t } from '../i18n/index.ts';
import { formatAge, plainText } from '../lib/format.ts';
import { useMedia, WIDE_LAYOUT, TOUCH } from '../lib/media.ts';
import { CacheDot } from './CacheDot.tsx';
import { readPreference, writePreference } from '../lib/preferences.ts';
import { useNow } from '../lib/useNow.ts';
import { restingSessions, runStatus, runStatuses, sessionStatus } from '../state/status.ts';
import { backgroundWork, stateLabel } from '../state/labels.ts';
import { attentionKind, displayName, isWorking } from '../state/queue.ts';
import { LIST_SHOWS, LIST_SORTS, type ListShow, listGroups, listRank, needOf, type Kept, type ListGroup, type ListSort, type SectionSorts } from '../state/list-groups.ts';
import { putAway, tabbed, useSessions } from '../state/sessions.ts';
import { tabFor } from '../state/tabs.ts';
import type { SessionInfo } from '../../shared/protocol.ts';
import { addSection, filedRuns, isPinned, moveSection, NO_SECTIONS, removeSection, renameSection, shiftSection, type ListSections } from '../../shared/list-sections.ts';
import { useShortcutText } from './useShortcut.ts';
import { BranchMark } from './BranchCard.tsx';
import { ContextMenu, useContextMenu } from './ContextMenu.tsx';
import { fileSession, newSectionId, SessionMenuItems, useLeaving } from './SessionMenu.tsx';
import { RunMenuItems, useSwitchOffRun } from './RunMenu.tsx';
import { useBelow } from './useBelow.ts';
import { CheckIcon, ChevronDownIcon, ChevronRightIcon, ChevronUpIcon, SortIcon, NewFolderIcon, PencilIcon, PinIcon, PlanIcon, PlusIcon, RestIcon, SessionsIcon, RemoveIcon } from './Icons.tsx';
import { EmptyState } from './PrefsRow.tsx';
import { FirstSteps } from './FirstSteps.tsx';
import { askFirstSteps } from '../state/tour-open.ts';
import { usePhone } from '../lib/phone.ts';
import { useCanSet } from './useCan.ts';
import { useDismiss } from './useDismiss.ts';
import { outsideEndedRuns, runProgress } from '../state/teams.ts';
import { ResizeHandle } from './ResizeHandle.tsx';
import { SessionTitle } from './SessionTitle.tsx';
import { useMenuBelow } from './useMenuBelow.ts';
import { peopleOf, runLabel } from './TeamSalon.tsx';
import { ScrollingName } from './ScrollingName.tsx';
import { RowAnswers, RunGo } from './RowAnswers.tsx';
import { RowCard, useRowCard } from './RowCard.tsx';
import { ListRow } from './ListRow.tsx';
import { MenuItems, type MenuItem } from './MenuItems.tsx';
import { Submenu } from './Submenu.tsx';
import { answersWhole, lineAbove } from '../state/row-answer.ts';
import { askerOf, sessionLine } from '../state/session-line.ts';
import { NameField } from './NameField.tsx';
import { MachineMark, MachineOffline } from './MachineBadge.tsx';
import { ListSkeleton } from './Skeleton.tsx';
import { askSure } from '../state/sure.ts';

const AGENTS_SHOWN = 3;
const LIST_WIDTH = { min: 220, max: 480 };

type Carried = { kind: 'session' | 'section'; id: string };
type MenuTarget = { kind: 'session' | 'section'; id: string } | { kind: 'list' };

const DOUBLE_CLICK_MS = 500;

export function SessionList() {
  const sessions = useSessions((s) => s.sessions);
  const known = useSessions((s) => s.claude !== null);
  const seen = useSessions((s) => s.seen);
  const openIds = useSessions((s) => s.openIds);
  // in tabs, a new session being asked for is what shows
  const selectedId = useSessions((s) => (s.launcherOpen && tabbed(s) ? null : s.selectedId));
  const show = useSessions((s) => s.show);
  const openNewSession = useSessions((s) => s.openNewSession);
  const [folded, setFolded] = useState(() => readPreference<string[]>('listFolded', []));
  const saveFolded = (next: string[]) => { writePreference('listFolded', next); setFolded(next); };
  const fold = (group: string) => saveFolded(folded.includes(group) ? folded.filter((other) => other !== group) : [...folded, group]);
  // the launcher beside the list, or under it in the one-column layout: where the empty list says to start one
  const wide = useMedia(WIDE_LAYOUT);
  const list = useRef<HTMLElement>(null);
  const [width, setWidth] = useState(() => readPreference<number | null>('listWidth', null));
  const dragged = useRef(width);
  useLayoutEffect(() => {
    const main = list.current?.closest<HTMLElement>('.cp-main');
    if (!main) return;
    if (width) main.style.setProperty('--list-chosen', `${width}px`);
    else main.style.removeProperty('--list-chosen');
  }, [width]);
  const dragTo = (x: number) => {
    const left = list.current?.getBoundingClientRect().left ?? 0;
    const wanted = x - left;
    const next = Math.round(Math.min(Math.max(wanted, LIST_WIDTH.min), LIST_WIDTH.max));
    dragged.current = next;
    setWidth(next);
  };
  const endDrag = () => {
    writePreference('listWidth', dragged.current);
  };
  const resetWidth = () => {
    writePreference('listWidth', null);
    dragged.current = null;
    setWidth(null);
  };
  const [unfolded, setUnfolded] = useState<ReadonlySet<string>>(new Set());
  const unfold = (id: string) => setUnfolded((current) => { const next = new Set(current); if (!next.delete(id)) next.add(id); return next; });
  const [restShown, setRestShown] = useState(() => readPreference<boolean>('listRestShown', false));
  const toggleRest = () => { writePreference('listRestShown', !restShown); setRestShown(!restShown); };
  const [agentsShown, setAgentsShown] = useState(() => readPreference<boolean>('listAgents', false));
  const toggleAgents = () => { writePreference('listAgents', !agentsShown); setAgentsShown(!agentsShown); };
  const [sort, setSort] = useState<ListSort>(() => { const saved = readPreference<ListSort>('listSort', 'state'); return LIST_SORTS.includes(saved) ? saved : 'state'; });
  const [hides, setHides] = useState<readonly ListShow[]>(() => LIST_SHOWS.filter((each) => readPreference<unknown[]>('listHides', []).includes(each)));
  const toggleShow = (what: ListShow) => { const next = hides.includes(what) ? hides.filter((each) => each !== what) : [...hides, what]; writePreference('listHides', next); setHides(next); };
  const sortBy = (next: ListSort) => { writePreference('listSort', next); setSort(next); };
  const [sectionSorts, setSectionSorts] = useState<SectionSorts>(() => Object.fromEntries(Object.entries(readPreference<SectionSorts>('listSectionSorts', {})).filter(([, each]) => LIST_SORTS.includes(each))));
  const sortSection = (id: string, next: ListSort | null) => {
    const { [id]: _, ...others } = sectionSorts;
    const sorts = next ? { ...others, [id]: next } : others;
    writePreference('listSectionSorts', sorts);
    setSectionSorts(sorts);
  };
  // the one opened stays at its rank while it is the one in front
  const [kept, setKept] = useState<readonly Kept[]>([]);
  const [settling, setSettling] = useState(false);
  // for the time of a double click the one left stays too: the list would move under the pointer between the two clicks
  const keptNow = useMemo(() => (settling ? kept : kept.filter((each) => each.id === selectedId)), [kept, settling, selectedId]);
  useEffect(() => {
    if (!settling) return;
    const timer = window.setTimeout(() => setSettling(false), DOUBLE_CLICK_MS);
    return () => window.clearTimeout(timer);
  }, [settling, kept]);
  const sections = useSessions((s) => s.preferences.listSections ?? NO_SECTIONS);
  const edits = useCanSet('listSections');
  const touch = useMedia(TOUCH);
  const saveSections = (next: ListSections) => { if (next !== sections) useSessions.getState().setPreferences({ listSections: next }); };
  const byTag = useSessions((s) => s.preferences.sectionsByTag ?? true);
  const savedTags = useSessions((s) => s.preferences.savedTags);
  const namingSection = useSessions((s) => s.namingSection);
  const nameSection = (id: string | null) => useSessions.setState({ namingSection: id });
  const [renaming, setRenaming] = useState<string | null>(null);
  const [carried, setCarried] = useState<Carried | null>(null);
  const [over, setOver] = useState<string | null>(null);
  const { menu, close: closeMenu, triggers } = useContextMenu<MenuTarget>();
  const { leave, dialog } = useLeaving(putAway);
  const runs = useSessions((s) => s.teams.runs);
  const putRunAway = (run: TeamRun) => { for (const session of Object.values(sessions)) if (session.team?.runId === run.id) putAway(session.id); };
  const { switchOff, dialog: runDialog } = useSwitchOffRun(putRunAway);
  const machines = useSessions((s) => s.machines);
  const away = (session: SessionInfo) => (session.machine && machines[session.machine]?.state === 'offline') || undefined;
  const statuses = useMemo(() => runStatuses(runs, sessions, seen), [runs, sessions, seen]);
  const filed = useMemo(() => filedRuns(sections), [sections]);
  const faces = useMemo(() => new Map(runs.map((run) => [run.id, { name: run.teamName, tags: run.tags ?? [] }])), [runs]);
  const groups = useMemo(
    () => listGroups(outsideEndedRuns(Object.values(sessions), runs, filed), seen, { sections, kept: keptNow, runs: statuses, byTag, sort, sectionSorts, faces, savedTags }),
    [sessions, runs, filed, seen, sections, keptNow, statuses, byTag, sort, sectionSorts, faces, savedTags],
  );
  const resting = useMemo(
    () => restingSessions(Object.values(sessions).filter((session) => !(session.team && statuses.get(session.team.runId))), runs, seen, filed).reverse(),
    [sessions, runs, seen, filed, statuses],
  );
  const newSection = () => {
    const id = newSectionId();
    const next = addSection(sections, id, words.newSection);
    if (next === sections) return;
    saveSections(next);
    nameSection(id);
  };
  const newSessionIn = (group: ListGroup) => {
    if (folded.includes(group.key)) fold(group.key);
    openNewSession({ section: group.section });
  };
  const restAll = (group: ListGroup) => {
    const { send } = useSessions.getState();
    for (const session of group.sessions) {
      if (session.team || session.permissions.length || isWorking(session) || backgroundWork(session).length) continue;
      send({ t: 'rest', sessionId: session.id });
      putAway(session.id);
    }
  };
  const endCarry = () => { setCarried(null); setOver(null); };
  const carry = (kind: Carried['kind'], id: string) => (event: DragEvent<HTMLElement>) => {
    event.stopPropagation();
    event.dataTransfer.effectAllowed = 'move';
    event.dataTransfer.setData('text/plain', id);
    setCarried({ kind, id });
  };
  const accepts = (group: ListGroup) => carried !== null && (group.kind === 'section' || (group.kind === 'unsorted' && carried.kind === 'session'));
  const dropTarget = (group: ListGroup) => ({
    onDragOver: (event: DragEvent<HTMLElement>) => {
      if (!accepts(group)) return;
      event.preventDefault();
      if (over !== group.key) setOver(group.key);
    },
    onDragLeave: (event: DragEvent<HTMLElement>) => {
      if (!event.currentTarget.contains(event.relatedTarget as Node | null) && over === group.key) setOver(null);
    },
    onDrop: (event: DragEvent<HTMLElement>) => {
      if (!carried || !accepts(group)) return;
      event.preventDefault();
      const moved = sessions[carried.id];
      if (carried.kind === 'section') saveSections(moveSection(sections, carried.id, group.section ?? null));
      else if (moved) fileSession(sections, moved, group.section ?? null);
      endCarry();
    },
  });
  const open = (id: string, alone = false) => {
    const session = sessions[id];
    if (session && id !== selectedId) { setKept([{ id, rank: listRank(session, seen, statuses) }, ...keptNow.filter((each) => each.id !== id)]); setSettling(true); }
    if (alone) useSessions.getState().showAlone(id);
    else show(id);
  };
  // the times go on by the second while someone works, by the minute otherwise
  const now = useNow(15_000);
  const words = t.session.list;
  const newKeys = useShortcutText('newSession');
  const scroller = useRef<HTMLDivElement>(null);
  const below = useBelow(scroller);
  const target = menu?.target;
  const menuSession = target?.kind === 'session' ? sessions[target.id] : undefined;
  const menuRun = menuSession?.team && runs.find((run) => run.id === menuSession.team?.runId);
  const menuGroup = target?.kind === 'section' ? groups.find((group) => group.section === target.id) : undefined;
  const sortItems = (id: string): MenuItem[] => [
    { label: words.sortAsList(words.sorts[sort]), checked: !sectionSorts[id], run: () => sortSection(id, null) },
    ...LIST_SORTS.map((each) => ({ label: words.sorts[each], checked: sectionSorts[id] === each, run: () => sortSection(id, each) })),
  ];
  const saveName = (session: SessionInfo) => (name: string) => {
    if (name.trim() && name.trim() !== displayName(session)) useSessions.getState().send({ t: 'rename', sessionId: session.id, name: name.trim() });
    setRenaming(null);
  };
  const saveRunName = (run: TeamRun) => (name: string) => {
    if (name.trim() && name.trim() !== run.teamName) useSessions.getState().send({ t: 'renameTeamRun', runId: run.id, name: name.trim() });
    setRenaming(null);
  };
  const draggable = edits && !touch;
  const keep = (id: string) => { const { tabs, sessions: all, keepTab } = useSessions.getState(); keepTab(tabFor(tabs, all, id)); };
  const card = useRowCard();
  const answersInRow = !wide || touch;
  const asker = (session: SessionInfo) => {
    const found = askerOf(session.team ? Object.values(sessions).filter((each) => each.team?.runId === session.team?.runId) : [session]);
    return found && !away(found) && !(wide && (openIds.includes(session.id) || openIds.includes(found.id))) ? found : undefined;
  };
  const layout = groups.flatMap((group) => (folded.includes(group.key) ? [] : group.sessions.map((session) => `${session.id}${asker(session)?.permissions[0]?.requestId ?? ''}`))).join();
  const row = (session: SessionInfo) => {
    const status = sessionStatus(session, seen);
    const kind = attentionKind(session, seen);
    const elapsed = now - (isWorking(session) ? session.busySince ?? session.stateSince : session.stateSince);
    const pin = isPinned(sections, session) ? <span className="cp-list__pinned" title={words.pinned}><PinIcon /></span> : null;
    const carries = draggable && !session.trigger;
    const asking = asker(session);
    const cardFor = answersInRow ? undefined : asking?.id;
    const entry = {
      className: 'cp-list__entry cp-entry', 'data-list-session': session.id, onDoubleClick: () => keep(session.id), draggable: carries, 'data-need': needOf(session, seen, statuses) ?? 'none', 'data-carried': carried?.id === session.id || undefined,
      onDragStart: carries ? carry('session', session.id) : undefined, onDragEnd: carries ? endCarry : undefined, ...triggers({ kind: 'session', id: session.id }), ...card.over(cardFor), 'data-card': cardFor && card.card?.id === cardFor ? '' : undefined, 'data-active': session.id === selectedId || undefined,
    };
    const named = session.team && renaming === session.team.runId ? runs.find((run) => run.id === renaming) : undefined;
    if (named) return <li key={session.id} className="cp-list__entry"><NameField name={named.teamName} longest={60} label={t.session.detail.newName} onDone={saveRunName(named)} onCancel={() => setRenaming(null)} /></li>;
    if (session.team) return <TeamEntry key={session.id} entry={entry} front={session} asking={asking} layout={layout} answersInRow={answersInRow} elapsed={elapsed} selectedId={selectedId} openIds={openIds} hides={hides} onOpen={open} pin={pin} />;
    if (renaming === session.id) return <li key={session.id} className="cp-list__entry"><NameField name={displayName(session)} label={t.session.detail.newName} onDone={saveName(session)} onCancel={() => setRenaming(null)} /></li>;
    return (
      <li key={session.id} {...entry}>
        <ListRow
          status={status} state={stateLabel(session, kind)} name={<SessionTitle session={session} className="cp-listed__name" />} age={hides.includes('time') ? '' : formatAge(elapsed)} after={<CacheDot session={session} />}
          marks={<>{pin}{!away(session) && <MachineMark session={session} />}</>} tags={hides.includes('tags') ? [] : session.tags ?? []} suggested={hides.includes('tags') ? undefined : session.suggestedTag}
          subagents={agentsShown ? [] : session.subagents} pullRequests={hides.includes('pulls') ? [] : session.pullRequests ?? []}
          branch={session.worktree && !session.pullRequests?.length && <BranchMark branch={session.worktree.branch} named={false} />}
          line={answersInRow ? lineAbove(session, seen) : sessionLine(session, seen)} whole={!!asking && answersWhole(asking.permissions[0])} offline={away(session) ? <MachineOffline session={session} /> : undefined}
          active={session.id === selectedId} open={openIds.includes(session.id)}
          onClick={(event) => { if (tabbed(useSessions.getState()) && (event.metaKey || event.ctrlKey)) useSessions.getState().toggleOpen(session.id); else open(session.id, event.shiftKey); }}
        />
        <RowAnswers session={asking} layout={layout} roomy={answersInRow} onOpen={open} />
        {agentsShown && session.subagents.length > 0 && (
          <ul className="cp-list__subagents" onClick={(event) => open(session.id, event.shiftKey)}>
            {(unfolded.has(session.id) ? session.subagents : session.subagents.slice(0, AGENTS_SHOWN)).map((agent) => (
              <li key={agent.id} className="cp-list__subagent">
                <span className="cp-list__subagent-dot" />
                <span className="cp-list__subagent-name">{agent.name}</span>
                {agent.task && agent.task !== agent.name && <span className="cp-list__subagent-task">{agent.task}</span>}
              </li>
            ))}
            {session.subagents.length > AGENTS_SHOWN && (
              <li>
                <button type="button" className="cp-list__subagents-more" onClick={(event) => { event.stopPropagation(); unfold(session.id); }}>
                  {unfolded.has(session.id) ? words.agentsLess : words.agentsMore(session.subagents.length - AGENTS_SHOWN)}
                </button>
              </li>
            )}
          </ul>
        )}
      </li>
    );
  };

  return (
    <nav ref={list} className="cp-list" aria-label={words.title} {...triggers({ kind: 'list' })}>
      {wide && <ResizeHandle className="cp-list__resize" label={words.resize} onMove={dragTo} onEnd={endDrag} onReset={resetWidth} />}
      <div className="cp-list__head">
        <h2 className="cp-list__heading">{words.title}</h2>
        <OptionsMenu sort={sort} onSort={sortBy} agentsShown={agentsShown} onToggleAgents={toggleAgents} hides={hides} onToggleShow={toggleShow} onNewSection={edits ? newSection : undefined} />
        <button type="button" className="cp-icon-button cp-list__new" aria-label={t.focus.newSession} title={newKeys ? `${t.focus.newSession} (${newKeys})` : t.focus.newSession} onClick={() => openNewSession({})}><PlusIcon /></button>
      </div>
      <div className="cp-list__scroller">
        <div ref={scroller} className="cp-list__body">
          {!known && <ListSkeleton label={words.loading} />}
          {groups.map((group) => {
            const closed = group.kind !== 'unsorted' && folded.includes(group.key);
            const id = `list-${group.key}`;
            return (
              <section key={group.key} className="cp-list__group" data-group={group.kind} data-drop={over === group.key ? carried?.kind : undefined} {...dropTarget(group)}>
                {group.section && (
                  namingSection === group.section
                    ? <h2 className="cp-list__title"><NameField name={group.label ?? ''} label={words.sectionName} onDone={(name) => { saveSections(renameSection(sections, group.section ?? '', name)); nameSection(null); }} onCancel={() => nameSection(null)} /></h2>
                    : (
                      <h2
                        className="cp-list__title" draggable={draggable} data-carried={carried?.id === group.section || undefined}
                        onDragStart={carry('section', group.section)} onDragEnd={endCarry} {...triggers({ kind: 'section', id: group.section })}
                      >
                        <FoldButton group={group} title={group.label ?? ''} ownSort={sectionSorts[group.section] === sort ? undefined : sectionSorts[group.section]} closed={closed} controls={id} onFold={() => fold(group.key)} onRename={edits ? () => nameSection(group.section ?? null) : undefined} />
                        <button type="button" className="cp-list__add" aria-label={words.newIn(group.label ?? '')} title={words.newIn(group.label ?? '')} onClick={() => newSessionIn(group)}><PlusIcon /></button>
                      </h2>
                    )
                )}
                {group.kind === 'automata' && <h2 className="cp-list__title"><FoldButton group={group} title={words.automata} closed={closed} controls={id} onFold={() => fold(group.key)} /></h2>}
                <ul className="cp-list__items" id={id} hidden={closed}>
                  {group.sessions.map(row)}
                  {!group.sessions.length && <li className="cp-list__empty">{words.emptySection}</li>}
                </ul>
              </section>
            );
          })}
          {known && !groups.some((group) => group.sessions.length > 0) && !sections.sections.length && <EmptyState icon={<SessionsIcon />} title={t.common.empty.sessions} text={wide ? words.empty : words.emptyBelow} />}
        </div>
        {below && (
          <button type="button" className="cp-list__below" data-need={below.need ?? undefined} onClick={below.reveal}>
            {below.need === 'finished' ? words.finishedBelow(below.count) : below.need ? words.waitingBelow(below.count) : words.moreBelow(below.count)}<ChevronDownIcon />
          </button>
        )}
      </div>
      {resting.length > 0 && (
        <section className="cp-list__resting" data-open={restShown}>
          <button type="button" className="cp-list__rest" aria-expanded={restShown} aria-controls="list-resting" title={restShown ? t.focus.restingHide : t.focus.restingShow} onClick={toggleRest}>
            <RestIcon />
            <span>{t.focus.resting(resting.length)}</span>
            {restShown ? <ChevronDownIcon /> : <ChevronRightIcon />}
          </button>
          {restShown && (
            <ul className="cp-list__items cp-list__resting-items" id="list-resting">
              {resting.map((session) => (renaming === session.id
                ? <li key={session.id} className="cp-list__entry"><NameField name={displayName(session)} label={t.session.detail.newName} onDone={saveName(session)} onCancel={() => setRenaming(null)} /></li>
                : (
                  <li key={session.id} className="cp-list__entry" data-list-session={session.id} {...triggers({ kind: 'session', id: session.id })}>
                    <button type="button" className="cp-list__item" data-status="idle" data-resting="true" data-active={session.id === selectedId} data-away={away(session)} aria-current={openIds.includes(session.id)} onClick={(event) => open(session.id, event.shiftKey)}>
                      <SessionTitle session={session} className="cp-list__name" />
                      <MachineMark session={session} />
                      <span className="cp-list__time">{formatAge(now - session.stateSince)}</span>
                    </button>
                  </li>
                )))}
            </ul>
          )}
        </section>
      )}
      <FirstSteps />
      {menu && (menuSession || menuGroup || target?.kind === 'list') && (
        <ContextMenu key={menu.id} menu={menu} label={menuSession ? displayName(menuSession) : menuGroup?.label ?? words.title} onClose={closeMenu}>
          {menuSession && (
            <SessionMenuItems
              inList session={menuSession} close={closeMenu} onRename={menuSession.team ? undefined : () => setRenaming(menuSession.id)}
              onLeave={menuSession.team ? undefined : (leaving) => leave(menuSession, leaving)}
            />
          )}
          {menuRun && <RunMenuItems run={menuRun} close={closeMenu} onRename={() => setRenaming(menuRun.id)} onOff={putRunAway} onSwitchOff={switchOff} />}
          {menuGroup && (
            <>
              <button type="button" role="menuitem" onClick={() => { closeMenu(); newSessionIn(menuGroup); }}><PlusIcon />{words.newHere}</button>
              {edits && <button type="button" role="menuitem" onClick={() => { closeMenu(); nameSection(menuGroup.section ?? null); }}><PencilIcon />{words.renameSection}</button>}
              {menuGroup.section && <Submenu icon={<SortIcon />} label={words.sortBy}><MenuItems items={sortItems(menuGroup.section)} close={closeMenu} /></Submenu>}
              {edits && sections.sections.length > 1 && (
                <>
                  <button type="button" role="menuitem" disabled={menuGroup.section === sections.sections[0].id} onClick={() => { closeMenu(); saveSections(shiftSection(sections, menuGroup.section ?? '', -1)); }}><ChevronUpIcon />{words.sectionUp}</button>
                  <button type="button" role="menuitem" disabled={menuGroup.section === sections.sections.at(-1)?.id} onClick={() => { closeMenu(); saveSections(shiftSection(sections, menuGroup.section ?? '', 1)); }}><ChevronDownIcon />{words.sectionDown}</button>
                </>
              )}
              <button type="button" role="menuitem" title={words.restAllTitle} disabled={!menuGroup.sessions.length} onClick={() => { closeMenu(); restAll(menuGroup); }}><RestIcon />{words.restAll}</button>
              {edits && <hr className="cp-list__menu-line" />}
              {edits && <button type="button" role="menuitem" data-variant="danger" title={words.removeSectionTitle} onClick={() => { const id = menuGroup.section ?? ''; closeMenu(); askSure({ title: t.common.sure.delete(sections.sections.find((section) => section.id === id)?.name ?? ''), said: words.removeSectionTitle, yes: t.common.sure.deleteYes, act: () => saveSections(removeSection(sections, id)) }); }}><RemoveIcon />{words.removeSection}</button>}
            </>
          )}
          {target?.kind === 'list' && <button type="button" role="menuitem" onClick={() => { closeMenu(); openNewSession({}); }}><PlusIcon />{t.focus.newSession}</button>}
          {target?.kind === 'list' && edits && <button type="button" role="menuitem" onClick={() => { closeMenu(); newSection(); }}><NewFolderIcon />{words.newSection}</button>}
        </ContextMenu>
      )}
      {dialog}
      {runDialog}
      {card.card && <RowCard key={card.card.id} card={card.card} hold={card.hold} leave={card.leave} keep={card.keep} drop={card.drop} />}
    </nav>
  );
}

function FoldButton({ group, title, ownSort, closed, controls, onFold, onRename }: { group: ListGroup; title: string; ownSort?: ListSort; closed: boolean; controls: string; onFold: () => void; onRename?: () => void }) {
  const words = t.session.list;
  return (
    <button
      type="button" className="cp-list__fold" data-section={group.section ? true : undefined} aria-expanded={!closed} aria-controls={controls} title={onRename ? words.sectionTitle : words.collapse(title)} onClick={onFold}
      onDoubleClick={onRename && ((event) => { event.preventDefault(); onRename(); })}
    >
      <ChevronDownIcon /> <span className="cp-list__label">{title}</span>
      <span className="cp-list__hint">{group.sessions.length}</span>
      {ownSort && <span className="cp-list__sorted" role="img" aria-label={words.sortedBy(words.sorts[ownSort])} title={words.sortedBy(words.sorts[ownSort])}><SortIcon /></span>}
      {closed && group.need && <span className="cp-list__waiting" data-need={group.need} data-count={group.waiting} title={words.waitingCount(group.waiting)}>{group.waiting}</span>}
    </button>
  );
}

function OptionsMenu({ sort, onSort, agentsShown, onToggleAgents, hides, onToggleShow, onNewSection }: { sort: ListSort; onSort: (sort: ListSort) => void; agentsShown: boolean; onToggleAgents: () => void; hides: readonly ListShow[]; onToggleShow: (what: ListShow) => void; onNewSection?: () => void }) {
  const [open, setOpen] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  const menu = useRef<HTMLDivElement>(null);
  const close = useCallback(() => setOpen(false), []);
  useDismiss(open, box, close);
  useMenuBelow(open, box, menu);
  const words = t.session.list;
  const phone = usePhone();
  return (
    <div className="cp-list__grouping" ref={box}>
      <button type="button" className="cp-icon-button" aria-expanded={open} aria-haspopup="menu" data-pressed={sort !== 'state' || undefined} aria-label={words.options} title={words.options} onClick={() => setOpen(!open)}><SortIcon /></button>
      {open && (
        <div ref={menu} className="cp-detail__menu" popover="manual" role="menu" aria-label={words.options}>
          <div className="cp-list__sorts" role="group" aria-labelledby="list-sorts">
            <p className="cp-list__menu-title" id="list-sorts">{words.sortBy}</p>
            {LIST_SORTS.map((each) => (
              <button key={each} type="button" role="menuitemradio" aria-checked={sort === each} onClick={() => { onSort(each); close(); }}>
                <span className="cp-list__check">{sort === each && <CheckIcon />}</span>{words.sorts[each]}
              </button>
            ))}
          </div>
          <p className="cp-list__menu-title">{words.shown}</p>
          {LIST_SHOWS.map((each) => (
            <button key={each} type="button" role="menuitemcheckbox" aria-checked={!hides.includes(each)} onClick={() => onToggleShow(each)}>
              <span className="cp-list__check">{!hides.includes(each) && <CheckIcon />}</span>{words.shows[each]}
            </button>
          ))}
          <button type="button" role="menuitemcheckbox" aria-checked={agentsShown} onClick={onToggleAgents}>
            <span className="cp-list__check">{agentsShown && <CheckIcon />}</span>{words.showAgents}
          </button>
          {onNewSection && <hr className="cp-list__menu-line" />}
          {onNewSection && <button type="button" role="menuitem" onClick={() => { close(); onNewSection(); }}><span className="cp-list__check"><PlusIcon /></span>{words.newSection}</button>}
          {!phone && <button type="button" role="menuitem" data-item="first-steps" onClick={() => { close(); askFirstSteps(); }}><span className="cp-list__check"><PlanIcon /></span>{t.tour.first.title}</button>}
        </div>
      )}
    </div>
  );
}

function TeamEntry({ entry, front, asking: found, layout, answersInRow, elapsed, selectedId, openIds, hides, onOpen, pin }: {
  entry: HTMLAttributes<HTMLLIElement>; front: SessionInfo; asking: SessionInfo | undefined; layout: string; answersInRow: boolean; elapsed: number; selectedId: string | null; openIds: readonly string[]; hides: readonly string[]; onOpen: (id: string, alone?: boolean) => void; pin: ReactNode;
}) {
  const run = useSessions((s) => s.teams.runs.find((each) => each.id === front.team?.runId));
  const team = useSessions((s) => s.teams.teams.find((each) => each.id === front.team?.teamId));
  const sessions = useSessions((s) => s.sessions);
  const seen = useSessions((s) => s.seen);
  const words = t.teams;
  const people = run ? peopleOf(run, team) : [];
  const nameOf = (id: string | undefined) => people.find((person) => person.id === id)?.name ?? '';
  const all = [run?.leadSessionId, ...(run?.members.map((member) => member.sessionId) ?? [])].flatMap((id) => (id && sessions[id] ? [sessions[id]] : []));
  const own = all.filter((session) => session.state !== 'closed');
  const lead = run?.leadSessionId ? sessions[run.leadSessionId] : undefined;
  const target = lead && lead.state !== 'closed' ? lead : front;
  const tags = run?.tags ?? [];
  const pullRequests = [...new Map(all.flatMap((session) => session.pullRequests ?? []).map((pull) => [pull.url, pull])).values()];
  const ready = run && !run.ended ? run.members.filter((member) => asksUser(run, member)) : [];
  const spoken = [...(run?.feed ?? [])].reverse().find((post) => post.text && (post.kind === 'say' || post.kind === 'message' || post.kind === 'user'));
  const last = ready.length ? words.list.waitsForYou(ready.map((member) => nameOf(member.memberId)).join(', '))
    : spoken ? (spoken.kind === 'user' ? `${words.list.you}: ${plainText(spoken.text)}` : `${nameOf(spoken.from)}: ${plainText(spoken.text)}`)
    : fromSentence(plainText(front.lastMessage)) || stateLabel(front, attentionKind(front, seen));
  const name = run?.teamName || front.team?.name || team?.name || '';
  const progress = run && !run.ended ? runProgress(run, sessions, seen) : null;
  const status = progress ? runStatus(progress.reason) : sessionStatus(front, seen);
  const state = progress ? runLabel(run!, team, progress) : stateLabel(front, attentionKind(front, seen));
  const asking = askerOf(own);
  const line = asking ? (answersInRow ? lineAbove : sessionLine)(asking, seen) : { tone: ready.length ? 'asks' as const : 'quiet' as const, text: last };
  const goes = !!run && !run.halted && ready.length > 0;
  return (
    <li {...entry} data-active={own.some((session) => session.id === selectedId) || undefined}>
      <ListRow
        status={status} state={state} name={<ScrollingName className="cp-listed__name">{name}</ScrollingName>} age={hides.includes('time') ? '' : formatAge(elapsed)} marks={pin} tags={hides.includes('tags') ? [] : tags} pullRequests={hides.includes('pulls') ? [] : pullRequests}
        line={line} who={asking && displayName(asking)} whole={!!found && answersWhole(found.permissions[0])}
        active={own.some((session) => session.id === selectedId)} open={own.some((session) => openIds.includes(session.id))}
        onClick={(event) => { if (run && !event.shiftKey) useSessions.getState().teamTab(run.id, target.id, null, target.id); else onOpen(target.id, event.shiftKey); }}
      />
      <RowAnswers session={found} layout={layout} roomy={answersInRow} onOpen={onOpen} />
      {goes && !asking && <RunGo run={run.id} members={ready.map((member) => member.memberId)} title={t.focus.goOnTitle(ready.map((member) => nameOf(member.memberId)).join(', '))} layout={layout} />}
    </li>
  );
}
