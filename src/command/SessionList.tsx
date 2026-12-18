// Focus mode's list of every session, in place of the room: who works, what waits for the user, who left something
// to finish, who is done, who rests (or the same by project, src/state/list-groups.ts). Each with its face (the crew member's
// look, as in the room), its state as a sign on the face, how long it has been so, and its tags (else its last words). A click opens it beside the open ones (or goes to it when open); a
// group folds away, and the whole list down to the faces (remembered in this browser). A project's + (on hover, or
// Alt+its digit, App.tsx) opens a new session in its folder.
import { asksUser } from '../../shared/teams.ts';
import { useCallback, useLayoutEffect, useMemo, useRef, useState, type CSSProperties, type DragEvent, type FocusEvent, type MouseEvent } from 'react';
import { t } from '../i18n/index.ts';
import { formatAge, plainText } from '../lib/format.ts';
import { useMedia, WIDE_LAYOUT } from '../lib/media.ts';
import { CacheDot } from './CacheDot.tsx';
import { OPTION } from '../lib/platform.ts';
import { readPreference, writePreference } from '../lib/preferences.ts';
import { useNow } from '../lib/useNow.ts';
import { sessionStatus, stateGroups } from '../room/cast.ts';
import { stateLabel } from '../state/labels.ts';
import { attentionKind, isWorking, type SeenSequences } from '../state/queue.ts';
import { LIST_GROUPINGS, listGroups, type Kept, type ListGroup, type ListGrouping } from '../state/list-groups.ts';
import { usePendingLater } from '../state/pending-later.ts';
import { inProject, projectDigit, projectsOf } from '../state/projects.ts';
import { useSessions } from '../state/sessions.ts';
import { useProjects } from '../state/useProjects.ts';
import type { SessionInfo } from '../../shared/protocol.ts';
import { addSection, filedRuns, moveSection, NO_SECTIONS, placeRun, placeSession, removeSection, renameSection, type ListSections } from '../../shared/list-sections.ts';
import { useShortcutText } from './useShortcut.ts';
import { HeaderTools } from './Header.tsx';
import { usePhone } from '../lib/phone.ts';
import { BranchMark } from './BranchCard.tsx';
import { PullRequestMark } from './PullRequestBadge.tsx';
import { Tooltip } from '../design/Tooltip.tsx';
import { CheckIcon, ChevronDownIcon, ChevronRightIcon, FilterIcon, PlayIcon, MessageIcon, FoldListIcon, MoreIcon, PlusIcon, UnfoldListIcon, SessionsIcon } from './Icons.tsx';
import { EmptyState } from './PrefsRow.tsx';
import { chibiHead, lookOfStranger } from '../room/chibi.ts';
import { useDismiss } from './useDismiss.ts';
import { outsideEndedRuns } from '../state/teams.ts';
import { ResizeHandle } from './ResizeHandle.tsx';
import { useMenuBelow } from './useMenuBelow.ts';
import { SessionFace, TeamFace } from './SessionFace.tsx';
import { peopleOf } from './TeamSalon.tsx';
import { FitTags, TagChips } from './TagChips.tsx';

const AGENTS_SHOWN = 3;
const LIST_WIDTH = { min: 220, max: 480, collapse: 160 };
const UNSORTED: ListGroup = { key: 'section:', section: null, sessions: [], waiting: 0 };

type Carried = { kind: 'session' | 'section'; id: string; runId?: string };

export function SessionList() {
  const sessions = useSessions((s) => s.sessions);
  const seen = useSessions((s) => s.seen);
  const openIds = useSessions((s) => s.openIds);
  const selectedId = useSessions((s) => s.selectedId);
  const show = useSessions((s) => s.show);
  const openNewSession = useSessions((s) => s.openNewSession);
  const [folded, setFolded] = useState(() => readPreference<string[]>('listFolded', []));
  const fold = (group: string) => {
    const next = folded.includes(group) ? folded.filter((other) => other !== group) : [...folded, group];
    writePreference('listFolded', next);
    setFolded(next);
  };
  // the launcher beside the list, or under it in the one-column layout: where the empty list says to start one
  const wide = useMedia(WIDE_LAYOUT);
  const phone = usePhone();
  const [narrow, setNarrow] = useState(() => readPreference('listNarrow', false));
  const slim = narrow && wide;
  const toggleNarrow = () => {
    writePreference('listNarrow', !narrow);
    setNarrow(!narrow);
  };
  const list = useRef<HTMLElement>(null);
  const [width, setWidth] = useState(() => readPreference<number | null>('listWidth', null));
  const dragged = useRef({ width, narrow });
  useLayoutEffect(() => {
    const main = list.current?.closest<HTMLElement>('.cp-main');
    if (!main) return;
    if (width && !slim) main.style.setProperty('--list-chosen', `${width}px`);
    else main.style.removeProperty('--list-chosen');
  }, [width, slim]);
  const dragTo = (x: number) => {
    const left = list.current?.getBoundingClientRect().left ?? 0;
    const wanted = x - left;
    const folds = wanted < LIST_WIDTH.collapse;
    const next = folds ? dragged.current.width : Math.round(Math.min(Math.max(wanted, LIST_WIDTH.min), LIST_WIDTH.max));
    dragged.current = { width: next, narrow: folds };
    setNarrow(folds);
    if (!folds) setWidth(next);
  };
  const endDrag = () => {
    writePreference('listNarrow', dragged.current.narrow);
    writePreference('listWidth', dragged.current.width);
  };
  const resetWidth = () => {
    writePreference('listWidth', null);
    writePreference('listNarrow', false);
    dragged.current = { width: null, narrow: false };
    setWidth(null);
    setNarrow(false);
  };
  const { project: chosen } = useProjects();
  const [unfolded, setUnfolded] = useState<ReadonlySet<string>>(new Set());
  const unfold = (id: string) => setUnfolded((current) => { const next = new Set(current); if (!next.delete(id)) next.add(id); return next; });
  const pixel = useSessions((s) => s.mode === 'pixel');
  const project = pixel ? chosen : '';
  const [picked, setPicked] = useState<ListGrouping | null>(() => {
    const stored = readPreference<string | null>('listGrouping', null);
    return LIST_GROUPINGS.find((each) => each === stored) ?? null;
  });
  const groupBy = (next: ListGrouping) => { writePreference('listGrouping', next); setPicked(next); };
  const [restShown, setRestShown] = useState(() => readPreference<boolean>('listRestShown', false));
  const toggleRest = () => { writePreference('listRestShown', !restShown); setRestShown(!restShown); };
  const [agentsShown, setAgentsShown] = useState(() => readPreference<boolean>('listAgents', true));
  const toggleAgents = () => { writePreference('listAgents', !agentsShown); setAgentsShown(!agentsShown); };
  // the one opened from the waiting group stays there while it is the one in front
  const [kept, setKept] = useState<Kept | null>(null);
  const keptNow = kept?.id === selectedId ? kept : null;
  const later = usePendingLater((s) => s.later);
  const sections = useSessions((s) => s.preferences.listSections ?? NO_SECTIONS);
  const grouping: ListGrouping = picked ?? (sections.sections.length ? 'sections' : 'state');
  const setPreferences = useSessions((s) => s.setPreferences);
  const saveSections = (next: ListSections) => { if (next !== sections) setPreferences({ listSections: next }); };
  const [renaming, setRenaming] = useState<string | null>(null);
  const [carried, setCarried] = useState<Carried | null>(null);
  const [over, setOver] = useState<string | null>(null);
  const sorting = grouping === 'sections';
  const runs = useSessions((s) => s.teams.runs);
  const asking = useMemo(() => new Set(runs.filter((run) => !run.ended && run.members.some((member) => asksUser(run, member))).map((run) => run.id)), [runs]);
  const listed = useMemo(
    () => {
      const filed = sorting ? filedRuns(sections) : new Set<string>();
      return listGroups(outsideEndedRuns(Object.values(sessions), runs, filed).filter((session) => inProject(session, project)), seen, grouping, keptNow, later, sections, asking, filed);
    },
    [sessions, runs, seen, project, grouping, keptNow, later, sections, asking, sorting],
  );
  const resting = useMemo(() => stateGroups(Object.values(sessions).filter((session) => !session.trigger && inProject(session, project)), seen, 'lounge')[0] ?? [], [sessions, seen, project]);
  const shownGroups = useMemo(() => {
    const away = new Set(resting.map((session) => session.id));
    return listed.flatMap((group) => {
      if (group.state === 'resting') return [];
      const kept = group.sessions.filter((session) => !away.has(session.id));
      return kept.length || group.section !== undefined ? [{ ...group, sessions: kept }] : [];
    });
  }, [listed, resting]);
  const filled = carried ? shownGroups : shownGroups.filter((group) => group.section === undefined || group.sessions.length > 0 || group.section === renaming);
  const groups = carried?.kind === 'session' && !filled.some((group) => group.section === null) ? [UNSORTED, ...filled] : filled;
  const newSection = () => {
    const id = crypto.randomUUID().slice(0, 8);
    saveSections(addSection(sections, id, words.newSection));
    setRenaming(id);
  };
  const endCarry = () => { setCarried(null); setOver(null); };
  const carry = (kind: Carried['kind'], id: string, runId?: string) => (event: DragEvent<HTMLElement>) => {
    event.stopPropagation();
    event.dataTransfer.effectAllowed = 'move';
    event.dataTransfer.setData('text/plain', id);
    setCarried({ kind, id, ...(runId ? { runId } : {}) });
  };
  const membersOf = (runId: string) => Object.values(sessions).filter((session) => session.team?.runId === runId).map((session) => session.id);
  const accepts = (group: ListGroup) => carried !== null && group.section !== undefined && (carried.kind === 'session' || group.section !== null);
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
      if (carried.runId) saveSections(placeRun(sections, carried.runId, membersOf(carried.runId), group.section ?? null));
      else if (carried.kind === 'session') saveSections(placeSession(sections, carried.id, group.section ?? null));
      else saveSections(moveSection(sections, carried.id, group.section ?? null));
      endCarry();
    },
  });
  // the digits of Alt+1…9 follow the header's projects (by name), not the list's order, which moves with who waits
  const projects = useMemo(() => projectsOf(Object.values(sessions), seen, runs), [sessions, seen, runs]);
  const open = (id: string) => {
    const waiting = groups.find((group) => group.state === 'waiting')?.sessions ?? [];
    const index = waiting.findIndex((session) => session.id === id);
    setKept(index >= 0 ? { id, index } : null);
    show(id);
  };
  const titleOf = (group: (typeof groups)[number]) => (group.state ? words.groups[group.state] : group.section === null ? words.unsorted : (group.label ?? ''));
  const hintOf = (group: (typeof groups)[number]) => {
    const hint = group.state ? words.hints[group.state] : '';
    return folded.includes(group.key) && hint ? `${hint}, ${group.sessions.length}` : hint || group.sessions.length;
  };
  // the times go on by the second while someone works, by the minute otherwise
  const now = useNow(15_000);
  const words = t.session.list;
  const newKeys = useShortcutText('newSession');
  // folded down to the faces: the one under the pointer (or focused) says who it is beside the list
  const [peek, setPeek] = useState<{ id: string; x: number; y: number } | null>(null);
  const peekAt = (id: string) => (event: MouseEvent<HTMLElement> | FocusEvent<HTMLElement>) => {
    if (!slim) return;
    const box = event.currentTarget.getBoundingClientRect();
    setPeek({ id, x: box.right + 8, y: box.top + box.height / 2 });
  };
  const peeked = slim && peek ? sessions[peek.id] : undefined;

  return (
    <nav ref={list} className="cp-list" aria-label={words.title} data-narrow={slim}>
      {wide && <ResizeHandle className="cp-list__resize" label={words.resize} onMove={dragTo} onEnd={endDrag} onReset={resetWidth} />}
      {phone && <div className="cp-list__toolbar"><HeaderTools part="extra" /></div>}
      <div className="cp-list__head">
        <h2 className="cp-list__heading">{words.title}</h2>
        <GroupingMenu grouping={grouping} onPick={groupBy} agentsShown={agentsShown} onToggleAgents={toggleAgents} onNewSection={sorting ? newSection : undefined} />
        {phone && <HeaderTools part="main" />}
        {phone && <button type="button" className="cp-icon-button cp-list__plus" aria-label={t.focus.newSession} title={t.focus.newSession} onClick={() => openNewSession({})}><PlusIcon /></button>}
        {wide && <button type="button" className="cp-icon-button" aria-expanded={!slim} aria-label={slim ? words.unfold : words.fold} title={slim ? words.unfold : words.fold} onClick={toggleNarrow}>
          {slim ? <UnfoldListIcon /> : <FoldListIcon />}
        </button>}
      </div>
      <button
        type="button" className="cp-button cp-list__new" data-variant={openIds.length ? undefined : 'primary'} aria-label={slim ? words.new : undefined} title={slim ? `${words.new} (${newKeys})` : undefined}
        onClick={() => openNewSession({})}
      >
        <PlusIcon /> <span className="cp-list__new-label">{t.focus.newSession}</span> <kbd className="cp-kbd">{newKeys}</kbd>
      </button>
      <div className="cp-list__body">
        {groups.map((group) => (
          <section
            key={group.key} className="cp-list__group" data-group={group.state ?? (group.section !== undefined ? 'section' : 'project')}
            data-drop={over === group.key ? carried?.kind : undefined} {...(sorting ? dropTarget(group) : {})}
          >
            {group.section ? (
              <SectionTitle
                group={group} title={titleOf(group)} hint={hintOf(group)} folded={folded.includes(group.key)} onFold={() => fold(group.key)}
                renaming={renaming === group.section} onStartRename={() => setRenaming(group.section ?? null)}
                onRename={(name) => { saveSections(renameSection(sections, group.section ?? '', name)); setRenaming(null); }} onCancelRename={() => setRenaming(null)}
                onRemove={() => saveSections(removeSection(sections, group.section ?? ''))}
                onCarry={carry('section', group.section)} onCarryEnd={endCarry} carried={carried?.kind === 'section' && carried.id === group.section}
              />
            ) : (
              <h2 className="cp-list__title">
                <button type="button" aria-expanded={!folded.includes(group.key)} aria-controls={`list-${group.key}`} title={words.collapse(titleOf(group))} onClick={() => fold(group.key)}>
                  <ChevronDownIcon /> <span>{titleOf(group)}</span>
                  <span className="cp-list__hint">{hintOf(group)}</span>
                  {!group.state && folded.includes(group.key) && group.waiting > 0 && <span className="cp-list__waiting" title={words.waitingCount(group.waiting)}>{group.waiting}</span>}
                </button>
                {group.folder && <NewInProject folder={group.folder} label={titleOf(group)} digit={projectDigit(projects, group.folder)} onOpen={openNewSession} />}
              </h2>
            )}
            {group.section !== undefined && group.sessions.length === 0 && carried !== null && !folded.includes(group.key) && !slim && <p className="cp-list__drop">{words.dropHere}</p>}
            <ul className="cp-list__items" id={`list-${group.key}`} hidden={folded.includes(group.key)}>
              {group.sessions.map((session) => {
                const status = sessionStatus(session, seen);
                const kind = attentionKind(session, seen);
                const working = isWorking(session);
                const elapsed = now - (working ? session.busySince ?? session.stateSince : session.stateSince);
                if (session.team) {
                  const runId = session.team.runId;
                  return (
                    <li
                      key={session.id} className="cp-list__entry" draggable={sorting} data-carried={carried?.runId === runId || undefined}
                      onDragStart={sorting ? carry('session', session.id, runId) : undefined} onDragEnd={sorting ? endCarry : undefined}
                    >
                      <TeamEntry front={session} slim={slim} elapsed={elapsed} selectedId={selectedId} openIds={openIds} onOpen={open} />
                    </li>
                  );
                }
                return (
                  <li
                    key={session.id} className="cp-list__entry" draggable={sorting} data-carried={carried?.id === session.id || undefined}
                    onDragStart={sorting ? carry('session', session.id) : undefined} onDragEnd={sorting ? endCarry : undefined}
                  >
                    <button
                      type="button" className="cp-list__item" data-status={status ?? 'idle'} data-active={session.id === selectedId} aria-current={openIds.includes(session.id)}
                      title={slim ? undefined : words.open} aria-label={slim ? session.name : undefined}
                      onClick={() => open(session.id)}
                      onMouseEnter={peekAt(session.id)} onFocus={peekAt(session.id)} onMouseLeave={() => setPeek(null)} onBlur={() => setPeek(null)}
                    >
                      <SessionFace session={session} resting={session.resting === true || group.state === 'resting'} />
                      <span className="cp-list__text">
                        <span className="cp-list__line">
                          <span className="cp-list__name">{session.name}</span>
                          {session.tags?.length ? <FitTags tags={session.tags} className="cp-list__tags" chipClass="cp-list__tag" /> : null}
                          {session.worktree && <BranchMark branch={session.worktree.branch} />}
                          <PullRequestMark pullRequests={session.pullRequests} />
                          {(slim || !agentsShown) && session.subagents.length > 0 && <span className="cp-list__agents" title={words.subagents(session.subagents.length)}>+{session.subagents.length}</span>}
                          <span className="cp-list__time">{formatAge(elapsed)}</span>
                          <CacheDot session={session} />
                        </span>
                        <span className="cp-list__line" title={plainText(session.lastMessage) || undefined}>
                          <span className="cp-list__last">{plainText(session.lastMessage) || stateLabel(session, kind)}</span>
                        </span>
                      </span>
                    </button>
                    {!slim && <QuickAnswers session={session} onOpen={() => open(session.id)} />}
                    {!slim && agentsShown && session.subagents.length > 0 && (
                      <ul className="cp-list__subagents" onClick={() => open(session.id)}>
                        {(unfolded.has(session.id) ? session.subagents : session.subagents.slice(0, AGENTS_SHOWN)).map((agent) => (
                          <li key={agent.id} className="cp-list__subagent">
                            <img src={chibiHead(lookOfStranger(`${session.id}/${agent.id}`))} alt="" width={16} height={16} />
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
              })}
            </ul>
          </section>
        ))}
        {sorting && !slim && carried?.kind === 'section' && (
          <button
            type="button" className="cp-list__add-section" data-drop={over === 'section-end' ? 'section' : undefined} onClick={newSection}
            onDragOver={(event) => { if (carried?.kind !== 'section') return; event.preventDefault(); setOver('section-end'); }}
            onDragLeave={() => { if (over === 'section-end') setOver(null); }}
            onDrop={(event) => { if (carried?.kind !== 'section') return; event.preventDefault(); saveSections(moveSection(sections, carried.id, null)); endCarry(); }}
          ><PlusIcon /><span>{words.newSection}</span></button>
        )}
        {groups.length === 0 && !slim && <EmptyState icon={<SessionsIcon />} title={t.common.empty.sessions} text={wide ? words.empty : words.emptyBelow} />}
      </div>
      {peek && peeked && <Peek session={peeked} seen={seen} now={now} x={peek.x} y={peek.y} />}
      {resting.length > 0 && (
        <section className="cp-list__resting" data-open={restShown}>
          <button type="button" className="cp-list__rest" aria-expanded={restShown} aria-controls="list-resting" title={restShown ? t.focus.restingHide : t.focus.restingShow} onClick={toggleRest}>
            <span className="cp-list__rest-faces" aria-hidden="true">{resting.slice(0, 3).map((session) => <SessionFace key={session.id} session={session} resting />)}</span>
            {!slim && <span>{t.focus.resting(resting.length)}</span>}
            {!slim && (restShown ? <ChevronDownIcon /> : <ChevronRightIcon />)}
          </button>
          {restShown && (
            <ul className="cp-list__items cp-list__resting-items" id="list-resting">
              {resting.map((session) => (
                <li key={session.id} className="cp-list__entry">
                  <button
                    type="button" className="cp-list__item" data-status="idle" data-active={session.id === selectedId} aria-current={openIds.includes(session.id)}
                    title={slim ? undefined : words.open} aria-label={slim ? session.name : undefined} onClick={() => open(session.id)}
                  >
                    <SessionFace session={session} resting />
                    <span className="cp-list__text">
                      <span className="cp-list__line">
                        <span className="cp-list__name">{session.name}</span>
                        {session.tags?.length ? <FitTags tags={session.tags} className="cp-list__tags" chipClass="cp-list__tag" /> : null}
                        <span className="cp-list__time">{formatAge(now - session.stateSince)}</span>
                      </span>
                      <span className="cp-list__line"><span className="cp-list__last">{plainText(session.lastMessage) || stateLabel(session, attentionKind(session, seen))}</span></span>
                    </span>
                  </button>
                </li>
              ))}
            </ul>
          )}
        </section>
      )}
    </nav>
  );
}

/** A project's +, shown when its title is under the pointer (or focused): a new session in its folder, with its shortcut. */
function NewInProject({ folder, label, digit, onOpen }: { folder: string; label: string; digit: number | null; onOpen: (draft: { folder: string }) => void }) {
  const words = t.session.list;
  const keys = digit ? `${OPTION}+${digit}` : '';
  return (
    <button type="button" className="cp-list__add" aria-label={words.newIn(label)} title={keys ? `${words.newIn(label)} (${keys})` : words.newIn(label)} onClick={() => onOpen({ folder })}>
      {keys && <kbd className="cp-kbd">{keys}</kbd>}<PlusIcon />
    </button>
  );
}

/** Who a face of the folded list is: name, tag, state and last words, beside it (as the room says what a click does). */
function Peek({ session, seen, now, x, y }: { session: SessionInfo; seen: SeenSequences; now: number; x: number; y: number }) {
  const working = isWorking(session);
  const elapsed = now - (working ? session.busySince ?? session.stateSince : session.stateSince);
  return (
    <div className="cp-list__peek" role="tooltip" style={{ '--x': `${x}px`, '--y': `${y}px` } as CSSProperties}>
      <span className="cp-list__line">
        <span className="cp-list__name">{session.name}</span>
        <TagChips tags={session.tags} className="cp-list__tag" />
        {session.worktree && <BranchMark branch={session.worktree.branch} />}
        <PullRequestMark pullRequests={session.pullRequests} />
        {session.subagents.length > 0 && <span className="cp-list__agents">+{session.subagents.length}</span>}
      </span>
      <span className="cp-list__peek-state" data-status={sessionStatus(session, seen) ?? 'idle'}>
        {stateLabel(session, attentionKind(session, seen))} · {formatAge(elapsed)}
      </span>
      {session.lastMessage && <span className="cp-list__peek-last">{plainText(session.lastMessage)}</span>}
    </div>
  );
}

/** How the list is grouped, behind a filter button: by state or by project, and whether it shows the sub-agents. */
function GroupingMenu({ grouping, onPick, agentsShown, onToggleAgents, onNewSection }: { grouping: ListGrouping; onPick: (grouping: ListGrouping) => void; agentsShown: boolean; onToggleAgents: () => void; onNewSection?: () => void }) {
  const [open, setOpen] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  const menu = useRef<HTMLDivElement>(null);
  const close = useCallback(() => setOpen(false), []);
  useDismiss(open, box, close);
  useMenuBelow(open, box, menu);
  const words = t.session.list;
  return (
    <div className="cp-list__grouping" ref={box}>
      <button
        type="button" className="cp-icon-button" data-pressed={grouping !== 'state' || undefined} aria-expanded={open} aria-haspopup="menu"
        aria-label={words.groupBy} title={`${words.groupBy} : ${words.groupings[grouping]}`} onClick={() => setOpen(!open)}
      ><FilterIcon /></button>
      {open && (
        <div ref={menu} className="cp-detail__menu" popover="manual" role="menu" aria-label={words.groupBy}>
          {LIST_GROUPINGS.map((each) => (
            <button key={each} type="button" role="menuitemradio" aria-checked={grouping === each} onClick={() => { onPick(each); close(); }}>
              <span className="cp-list__check">{grouping === each && <CheckIcon />}</span>{words.groupingItems[each]}
            </button>
          ))}
          <hr className="cp-list__menu-line" />
          <button type="button" role="menuitemcheckbox" aria-checked={agentsShown} onClick={() => { onToggleAgents(); close(); }}>
            <span className="cp-list__check">{agentsShown && <CheckIcon />}</span>{words.showAgents}
          </button>
          {onNewSection && <hr className="cp-list__menu-line" />}
          {onNewSection && <button type="button" role="menuitem" onClick={() => { close(); onNewSection(); }}><span className="cp-list__check"><PlusIcon /></span>{words.newSection}</button>}
        </div>
      )}
    </div>
  );
}

function SectionTitle({ group, title, hint, folded, onFold, renaming, onStartRename, onRename, onCancelRename, onRemove, onCarry, onCarryEnd, carried }: {
  group: ListGroup; title: string; hint: string | number; folded: boolean; onFold: () => void; renaming: boolean; onStartRename: () => void;
  onRename: (name: string) => void; onCancelRename: () => void; onRemove: () => void; onCarry: (event: DragEvent<HTMLElement>) => void; onCarryEnd: () => void; carried: boolean;
}) {
  const words = t.session.list;
  const box = useRef<HTMLHeadingElement>(null);
  const button = useRef<HTMLButtonElement>(null);
  const menu = useRef<HTMLDivElement>(null);
  const [open, setOpen] = useState(false);
  const close = useCallback(() => setOpen(false), []);
  useDismiss(open, box, close);
  useMenuBelow(open, button, menu);
  if (renaming) {
    return (
      <h2 className="cp-list__title" ref={box}>
        <input
          className="cp-list__rename" defaultValue={title} maxLength={40} aria-label={words.sectionName} autoFocus onFocus={(event) => event.currentTarget.select()}
          onKeyDown={(event) => { if (event.key === 'Enter') onRename(event.currentTarget.value); if (event.key === 'Escape') { event.stopPropagation(); onCancelRename(); } }}
          onBlur={(event) => onRename(event.currentTarget.value)}
        />
      </h2>
    );
  }
  return (
    <h2 className="cp-list__title" ref={box} draggable onDragStart={onCarry} onDragEnd={onCarryEnd} data-carried={carried || undefined}>
      <button
        type="button" aria-expanded={!folded} aria-controls={`list-${group.key}`} title={words.sectionTitle(title)} onClick={onFold}
        onDoubleClick={(event) => { event.preventDefault(); onStartRename(); }}
      >
        <ChevronDownIcon /> <span>{title}</span>
        <span className="cp-list__hint">{hint}</span>
        {folded && group.waiting > 0 && <span className="cp-list__waiting" title={words.waitingCount(group.waiting)}>{group.waiting}</span>}
      </button>
      <button ref={button} type="button" className="cp-list__add" aria-label={words.sectionMenu(title)} title={words.sectionMenu(title)} aria-expanded={open} aria-haspopup="menu" onClick={() => setOpen(!open)}>
        <MoreIcon />
      </button>
      {open && (
        <div ref={menu} className="cp-detail__menu" popover="manual" role="menu" aria-label={words.sectionMenu(title)}>
          <button type="button" role="menuitem" onClick={() => { close(); onStartRename(); }}>{words.renameSection}</button>
          <button type="button" role="menuitem" data-variant="danger" onClick={() => { close(); onRemove(); }}>{words.removeSection}</button>
        </div>
      )}
    </h2>
  );
}


function TeamEntry({ front, slim, elapsed, selectedId, openIds, onOpen }: {
  front: SessionInfo; slim: boolean; elapsed: number; selectedId: string | null; openIds: readonly string[]; onOpen: (id: string) => void;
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
    : plainText(front.lastMessage) || stateLabel(front, attentionKind(front, seen));
  const name = run?.teamName || front.team?.name || team?.name || '';
  const status = ready.length ? 'question' : sessionStatus(front, seen);
  const goes = !slim && !!run && !run.halted && ready.length > 0;
  return (
    <>
    <button
      type="button" className="cp-list__item" data-status={status ?? 'idle'}
      data-active={own.some((session) => session.id === selectedId)} aria-current={own.some((session) => openIds.includes(session.id))}
      title={slim ? undefined : t.session.list.open} aria-label={slim ? name : undefined}
      onClick={() => { if (run) useSessions.getState().teamTab(run.id, target.id, null, target.id); else onOpen(target.id); }}
    >
      <TeamFace sessions={all.length ? all : [front]} status={status} />
      <span className="cp-list__text">
        <span className="cp-list__line">
          <span className="cp-list__name">{name}</span>
          {tags.length ? <FitTags tags={tags} className="cp-list__tags" chipClass="cp-list__tag" /> : null}
          <PullRequestMark pullRequests={pullRequests} />
          <span className="cp-list__time">{formatAge(elapsed)}</span>
        </span>
        <span className="cp-list__line" title={last}>
          <span className="cp-list__last">{last}</span>
        </span>
      </span>
    </button>
    {goes && (
      <Tooltip text={t.focus.goOnTitle(ready.map((member) => nameOf(member.memberId)).join(', '))}>
        <button
          type="button" className="cp-icon-button cp-list__go" aria-label={t.focus.goOnTitle(ready.map((member) => nameOf(member.memberId)).join(', '))}
          onClick={() => { for (const member of ready) useSessions.getState().approveTeamMember(run.id, member.memberId); }}
        ><PlayIcon /></button>
      </Tooltip>
    )}
    </>
  );
}

const QUICK_ANSWERS = 3;

function QuickAnswers({ session, onOpen }: { session: SessionInfo; onOpen: () => void }) {
  const answerQuestions = useSessions((s) => s.answerQuestions);
  const prompt = session.permissions[0];
  const question = prompt?.questions?.length === 1 ? prompt.questions[0] : undefined;
  if (!prompt || !question || question.multiSelect || !question.options.length) return null;
  const words = t.focus;
  return (
    <div className="cp-list__answers">
      {question.options.slice(0, QUICK_ANSWERS).map((option) => (
        <button key={option.label} type="button" className="cp-button" data-size="small" title={words.quickAnswer(option.label)} onClick={() => answerQuestions(session.id, prompt.requestId, { [question.question]: option.label })}>{option.label}</button>
      ))}
      <button type="button" className="cp-button" data-size="small" aria-label={words.reply} title={words.reply} onClick={onOpen}><MessageIcon /></button>
    </div>
  );
}
