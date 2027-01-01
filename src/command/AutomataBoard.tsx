import { type ReactNode, useEffect, useMemo, useRef, useState } from 'react';
import type { AutomationTemplate } from '../../shared/automation-templates.ts';
import type { SessionInfo } from '../../shared/protocol.ts';
import { hookUrl, inputOf, type Trigger, type TriggerRun } from '../../shared/triggers.ts';
import { locale, t } from '../i18n/index.ts';
import { capitalized, defaultFolder, folderName, formatClock, formatDuration } from '../lib/format.ts';
import { readPreference, writePreference } from '../lib/preferences.ts';
import { useNow } from '../lib/useNow.ts';
import { useSessions } from '../state/sessions.ts';
import { isWriting, NEW_AUTOMATION } from '../state/team-writer.ts';
import { byFolder, byStart, FEW, FILTERS, folderOf, lastRuns, lastTones, matchesFilter, needsCheck, ORDERS, saysQuery, scriptRunOf, sortTriggers, takeChosenTrigger, toneOf, WATCH_ORDER, watchOf, type BoardFilter, type BoardOrder, type WatchKind } from '../state/trigger-board.ts';
import { nextStart, runsOf as allRunsOf, runStatus, type RunStatus } from '../state/triggers.ts';
import { dayLabel, DeletedTriggers, RunsPage, scheduleLabel, TriggerFace } from './AutomataDialog.tsx';
import { AutomataPanel } from './AutomataPanel.tsx';
import { busyOf, openSession, type PanelTab, RunList, ToneIcon, upcoming } from './AutomataParts.tsx';
import { AutomataTemplates } from './AutomataTemplates.tsx';
import { ContextMenu, useContextMenu } from './ContextMenu.tsx';
import { DescribeField } from './DescribeField.tsx';
import { Fibre } from './Fibre.tsx';
import { FiledSections, GroupBand, NewSectionButton, useFiling, useSectionMenu } from './FiledSections.tsx';
import {AutomatonIcon, ClockIcon, CloseIcon, CopyIcon, FolderIcon, ItsMeIcon, MessageIcon, MoreIcon, NewFolderIcon, PauseIcon, PencilIcon, PlayIcon, PlusIcon, 
  RefreshIcon, RemoveIcon, SearchIcon, WebhookIcon,
} from './Icons.tsx';
import { MenuItems, type MenuItem } from './MenuItems.tsx';
import { Examples, Place } from './Place.tsx';
import { EmptyState } from './PrefsRow.tsx';
import { SearchField } from './SearchField.tsx';
import { Segmented } from './Segmented.tsx';
import { Switch } from './Switch.tsx';
import { useCan, useCanSet } from './useCan.ts';
import { useDismiss } from './useDismiss.ts';
import { useMenuBelow } from './useMenuBelow.ts';
import { askSure } from '../state/sure.ts';

type View = 'list' | 'history' | 'external';
/** What the panel is open on: an automation by its id, or a new one, from a template or not. */
type Opened = { id: string | null; tab: PanelTab; from?: AutomationTemplate } | null;

const DAY_MS = 86_400_000;
/** The most alerts shown before the others are asked for. */
const WATCHED = 4;
const MAX_REQUEST = 2000;

function dayName(at: number, now: number): string {
  const startOf = (time: number) => new Date(time).setHours(0, 0, 0, 0);
  const days = Math.round((startOf(at) - startOf(now)) / DAY_MS);
  if (days >= -1) return capitalized(new Intl.RelativeTimeFormat(locale(), { numeric: 'auto' }).format(days, 'day'));
  return capitalized(new Date(at).toLocaleDateString(locale(), { weekday: 'long', day: 'numeric', month: 'long' }));
}

export function AutomataPage() {
  const state = useSessions((s) => s.triggers);
  const sessions = useSessions((s) => s.sessions);
  const teams = useSessions((s) => s.teams.teams);
  const run = useSessions((s) => s.automatonId);
  const fresh = useSessions((s) => s.automataFresh);
  const paused = useSessions((s) => s.preferences.automataPaused);
  const writing = useSessions((s) => isWriting(s.teamWriters[NEW_AUTOMATION]));
  const external = useSessions((s) => s.preferences.automataFolder !== '' || s.automata.running.length + s.automata.recent.length > 0);
  const manages = useCan('saveTrigger'), readsRuns = useCan('automatonLog'), creates = useCan('create');
  const now = useNow(30_000);
  const words = t.automata.board;
  const [view, setView] = useState<View>(() => (run && readsRuns ? 'external' : 'list'));
  const [filter, setFilter] = useState<BoardFilter>('all');
  const [order, setOrder] = useState<BoardOrder>('folder');
  const [query, setQuery] = useState('');
  const [failed, setFailed] = useState(false);
  const [opened, setOpened] = useState<Opened>(() => {
    if (fresh && manages && !(run && readsRuns)) return { id: null, tab: 'settings' };
    const chosen = takeChosenTrigger();
    return chosen ? { id: chosen, tab: 'overview' } : null;
  });

  const all = state.triggers;
  const many = all.length > FEW;
  const shown = view;
  const tones = useMemo(() => lastTones(state.runs, sessions), [state.runs, sessions]);
  const sorted = useMemo(() => sortTriggers(all, order, now), [all, order, now]);
  const asked = query.trim() !== '' || filter !== 'all';
  const rows = useMemo(() => sorted.filter((trigger) => matchesFilter(filter, trigger, tones.get(trigger.id)) && saysQuery(trigger, teams, query)), [sorted, filter, tones, teams, query]);
  const filing = useFiling('automations', rows);
  const sectioned = filing.groups.some((each) => each.section), folds = many && !sectioned;
  const orders: readonly BoardOrder[] = folds ? ORDERS : ORDERS.filter((each) => each !== 'folder'), by = orders.includes(order) ? order : 'next';
  const sectionMenu = useSectionMenu(filing, t.automata.title);
  const counts = Object.fromEntries(FILTERS.map((each) => [each, all.filter((trigger) => matchesFilter(each, trigger, tones.get(trigger.id))).length])) as Record<BoardFilter, number>;
  const trigger = opened?.id ? all.find((each) => each.id === opened.id) ?? null : null;

  // the one just made is shown: by this page, by the agent asked for it, or brought back
  const known = useRef(new Set(all.map((each) => each.id)));
  const restoring = useRef(false);
  useEffect(() => {
    const added = all.find((each) => !known.current.has(each.id));
    known.current = new Set(all.map((each) => each.id));
    if (!added || !(writing || restoring.current || opened?.id === null)) return;
    restoring.current = false;
    setOpened({ id: added.id, tab: 'overview' });
  }, [all, writing, opened]);
  useEffect(() => { if (opened?.id && !trigger) setOpened(null); }, [opened, trigger]);

  const open = (id: string, tab: PanelTab = 'overview') => setOpened({ id, tab });
  const create = (from?: AutomationTemplate) => setOpened({ id: null, tab: 'settings', from });
  const close = () => setOpened(null);
  const views: { key: View; label: string }[] = [
    { key: 'list', label: words.views.list },
    { key: 'history', label: words.views.history },
    ...(external && readsRuns ? [{ key: 'external' as const, label: t.automata.tabs.runs }] : []),
  ];
  const row = (each: Trigger, thin: boolean, where: boolean) => (
    <TriggerRow key={each.id} trigger={each} now={now} thin={thin} where={where} current={trigger?.id === each.id} filing={filing.menuOf(each.id)} onPick={() => open(each.id)} onEdit={manages ? () => open(each.id, 'settings') : undefined} />
  );
  const list = (
    <FiledSections
      filing={filing} name={t.automata.title} role="list" face={(each) => <span className="cp-autos__tile"><TriggerFace trigger={each} /></span>} end={(held) => <GroupEnd held={held} now={now} />}
      loose={(held, carried) => <Loose held={held} order={many ? by : 'name'} now={now} row={carried} />}
    >{(each) => row(each, many, many && by !== 'folder')}</FiledSections>
  );

  return (
    <Place
      title={t.automata.title} note={words.note} onClosePanel={close}
      action={<>
        {manages && <button type="button" className="cp-button" data-variant="create" aria-pressed={opened?.id === null || undefined} onClick={() => create()}><PlusIcon /><span>{words.add}</span></button>}
        <PageMenu onNewSection={filing.edits && rows.length > 0 && shown === 'list' ? () => filing.addNew() : undefined} order={all.length > 1 && shown === 'list' ? { on: by, all: orders, choose: setOrder } : undefined} />
      </>}
      panel={opened && (opened.id === null ? manages : trigger) ? (
        <AutomataPanel key={opened.id ?? opened.from?.id ?? 'new'} trigger={trigger} tab={opened.tab} from={opened.from} onTab={(tab) => setOpened({ ...opened, tab })} onClose={close} />
      ) : undefined}
    >
      {manages && creates && <Ask />}
      {paused && <Paused />}
      {(all.length > 0 || views.length > 2) && (
        <div className="cp-pipes__bar">
          <Segmented label={t.automata.title} value={shown} items={views} onChange={setView} />
          {shown === 'list' && all.length > 0 && (
            <>
              <SearchField label={words.search} value={query} onChange={setQuery} />
              <FilterList label={words.filtersLabel} value={filter} onChange={setFilter} items={FILTERS.filter((each) => counts[each] || each === 'all' || each === filter).map((each) => ({ key: each, name: words.filters[each], count: counts[each] }))} />
              {!asked && <NewSectionButton filing={filing} />}
            </>
          )}
          {shown === 'history' && <FilterList label={words.views.history} value={failed ? 'failed' : 'all'} onChange={(key) => setFailed(key === 'failed')} items={[
            { key: 'all', name: words.history.all, count: state.runs.length },
            { key: 'failed', name: words.history.failed, count: state.runs.filter((run) => wentWrong(run, sessions)).length },
          ]} />}
        </div>
      )}
      {shown === 'external' && <div className="cp-autos__external"><RunsPage /></div>}
      {shown === 'history' && <History failed={failed} onPick={(id) => open(id)} />}
      {shown === 'list' && all.length > 0 && (
        <>
          {!asked && <Watch now={now} onPick={open} onAll={() => setFilter('check')} />}
          <div className="cp-autos__head" data-all={!asked || undefined}><h3>{asked ? words.found(rows.length) : words.all}{!asked && <small>{all.length}</small>}</h3></div>
          {rows.length === 0 ? <div className="cp-block"><EmptyState icon={<SearchIcon />} title={t.common.empty.automataFiltered.title} text={t.common.empty.automataFiltered.text} /></div> : (
            <div className="cp-autos__rows" data-thin={many || asked || undefined} {...(asked ? {} : sectionMenu.area)}>
              {!asked && sectionMenu.node}
              {asked ? <div role="list" aria-label={t.automata.title} className="cp-filing cp-filed__items">{rows.map((each) => row(each, true, true))}</div> : list}
            </div>
          )}
        </>
      )}
      {shown === 'list' && !all.length && !manages && <EmptyState halo="calm" icon={<AutomatonIcon />} title={t.common.empty.automata.title} text={t.common.empty.automata.text} />}
      {shown === 'list' && !asked && manages && <AutomataTemplates onPick={create} />}
      {shown === 'list' && !asked && <DeletedTriggers onRestore={() => { restoring.current = true; }} />}
    </Place>
  );
}

/** The field where an automation is described: an agent sets it up in a session of its own, and it opens once it is there. */
function Ask() {
  const [request, setRequest] = useState('');
  const writer = useSessions((s) => s.teamWriters[NEW_AUTOMATION]);
  const roots = useSessions((s) => s.roots);
  const defaults = useSessions((s) => s.preferences);
  const words = t.automata.board.describe;
  const send = () => {
    const text = request.trim();
    if (!text) return;
    const cwd = defaultFolder(roots, defaults.defaultFolder);
    // a model is Claude's: another agent starts with its own
    const model = (defaults.defaultProvider ?? 'claude') === 'claude' && defaults.model ? { model: defaults.model } : {};
    if (useSessions.getState().describeTeam(NEW_AUTOMATION, text, { cwd, text: words.prompt(text, cwd), permissionMode: defaults.permissionMode, ...model })) setRequest('');
  };
  return (
    <div className="cp-wish">
      <DescribeField value={request} writer={writer} words={words} maxLength={MAX_REQUEST} onChange={setRequest} onSend={send} />
      <Examples all={words.examples} onPick={setRequest} />
    </div>
  );
}

/** What a folded group says of those it holds: how many are paused, and when the first one starts. */
function GroupEnd({ held, now }: { held: readonly Trigger[]; now: number }) {
  const paused = useSessions((s) => s.preferences.automataPaused);
  const words = t.automata.board.group;
  const off = held.filter((each) => !each.enabled).length;
  const starts = paused ? [] : held.flatMap((each) => (each.enabled ? [nextStart(each, now) ?? 0] : [])).filter(Boolean);
  const first = starts.length ? Math.min(...starts) : null;
  if (!off && !first) return null;
  return <span className="cp-autos__group-end">{off > 0 && off < held.length && words.paused(off)}{off > 0 && off < held.length && first && ', '}{first && <>{words.next} <b>{formatClock(first)}</b></>}</span>;
}

/** The automations in no section of the user: by folder or by next start when there are many, else one after the other. */
function Loose({ held, order, now, row }: { held: Trigger[]; order: BoardOrder; now: number; row: (trigger: Trigger) => ReactNode }) {
  const teams = useSessions((s) => s.teams.teams);
  const [open, setOpen] = useState(() => readPreference<string[]>('automataUnfolded', []));
  const turn = (id: string) => {
    const next = open.includes(id) ? open.filter((each) => each !== id) : [...open, id];
    writePreference('automataUnfolded', next);
    setOpen(next);
  };
  const plain = <div className="cp-filed__items" role="list" aria-label={t.automata.title}>{held.map(row)}</div>;
  if (order === 'name') return plain;
  const starts = t.automata.board.starts;
  const groups = order === 'folder'
    ? byFolder(held, teams).map(([folder, list]) => ({ id: folder, name: folderName(folder) || '-', icon: <FolderIcon />, list }))
    : byStart(held, now).map(([group, list]) => ({ id: `:${group}`, name: starts[group], icon: group === 'onCall' ? <WebhookIcon /> : group === 'paused' ? <PauseIcon /> : <ClockIcon />, list }));
  if (groups.length < 2) return plain;
  return groups.map(({ id, name, icon, list }) => {
    const unfolded = open.includes(id);
    return (
      <section key={id} className="cp-filed">
        <h3 className="cp-filed__title">
          <GroupBand icon={icon} name={name} count={list.length} closed={!unfolded} end={<GroupEnd held={list} now={now} />} onClick={() => turn(id)} />
        </h3>
        {unfolded && <div className="cp-filed__items" role="list" aria-label={name}>{list.map(row)}</div>}
      </section>
    );
  });
}

function Watch({ now, onPick, onAll }: { now: number; onPick: (id: string) => void; onAll: () => void }) {
  const state = useSessions((s) => s.triggers);
  const sessions = useSessions((s) => s.sessions);
  const tones = useMemo(() => lastTones(state.runs, sessions), [state.runs, sessions]);
  const [dismissed, setDismissed] = useState<string[]>(() => readPreference<string[]>('automata-dismissed', []));
  const lastRun = (id: string) => allRunsOf(state.runs, id).find((run) => run.source !== 'test');
  const dismissKey = (id: string) => `${id}:${lastRun(id)?.at ?? ''}`;
  const dismiss = (id: string) => {
    const next = [...dismissed.filter((key) => state.triggers.some((trigger) => key === dismissKey(trigger.id))), dismissKey(id)];
    setDismissed(next);
    writePreference('automata-dismissed', next);
  };
  const items = state.triggers.flatMap((trigger) => {
    const { busy } = busyOf(state.runs, sessions, trigger.id);
    let at: 'perm' | 'work' | null = scriptRunOf(state.runs, trigger.id) ? 'work' : null;
    if (busy) at = busy.state === 'perm' ? 'perm' : 'work';
    const kind = watchOf(at, tones.get(trigger.id));
    return kind && !(kind === 'check' && dismissed.includes(dismissKey(trigger.id))) ? [{ trigger, kind, busy }] : [];
  }).sort((a, b) => WATCH_ORDER.indexOf(a.kind) - WATCH_ORDER.indexOf(b.kind));
  if (!items.length) return null;
  const words = t.automata.board;
  return (
    <section className="cp-autos__watch" aria-label={words.watch.title}>
      <div className="cp-autos__head">
        <h3>{words.watch.title}<small>{items.length}</small></h3>
        {items.length > WATCHED && items.some((item) => item.kind === 'check') && <button type="button" className="cp-button" data-variant="quiet" onClick={onAll}>{words.seeAll(items.length)}</button>}
      </div>
      <div className="cp-block" role="list" aria-label={words.watch.title}>
        {items.slice(0, WATCHED).map((item) => <WatchItem key={item.trigger.id} {...item} now={now} onPick={() => onPick(item.trigger.id)} onDismiss={() => dismiss(item.trigger.id)} />)}
      </div>
    </section>
  );
}

function WatchItem({ trigger, kind, busy, now, onPick, onDismiss }: { trigger: Trigger; kind: WatchKind; busy: SessionInfo | null; now: number; onPick: () => void; onDismiss: () => void }) {
  const state = useSessions((s) => s.triggers);
  const sessions = useSessions((s) => s.sessions);
  const teams = useSessions((s) => s.teams.teams);
  const { runTrigger, cancelTriggerRun, send } = useSessions.getState();
  const starts = useCan('runTrigger'), cancels = useCan('cancelTriggerRun');
  const script = kind === 'work' && !busy ? scriptRunOf(state.runs, trigger.id) : undefined;
  const words = t.automata.board.watch, outcome = t.automata.triggers.outcome;
  const last = allRunsOf(state.runs, trigger.id).find((run) => run.source !== 'test');
  const lastSession = last?.sessionId ? sessions[last.sessionId] : undefined;
  const status = last ? runStatus(last, lastSession) : null;
  const tone = kind === 'check' && status ? toneOf(status) : kind === 'ask' ? 'ask' : 'live';
  let text = '';
  if (kind === 'check' && last && status) text = `${outcome[status]} ${dayLabel(last.at, now)}`;
  else if (busy) text = `${kind === 'ask' ? words.ask : words.work} ${words.since(formatDuration(now - (kind === 'ask' ? busy.stateSince : busy.busySince ?? busy.stateSince)))}`;
  else if (script) text = `${t.automata.board.detail.scriptWorking} ${words.since(formatDuration(now - script.at))}`;
  const folder = folderName(folderOf(trigger, teams));
  return (
    <div className="cp-autos__watch-item" role="listitem" data-tone={tone} onClick={onPick}>
      <ToneIcon tone={tone} />
      <button type="button" className="cp-autos__watch-name" onClick={(event) => { event.stopPropagation(); onPick(); }}>{trigger.name}</button>
      <span className="cp-autos__watch-text">{[folder, text.replace(/^./, (first) => (folder ? first.toLowerCase() : first))].filter(Boolean).join(', ')}</span>
      <span className="cp-autos__watch-actions" onClick={(event) => event.stopPropagation()}>
        {kind === 'check' && <button type="button" className="cp-icon-button cp-autos__watch-close" data-size="small" aria-label={words.dismiss(trigger.name)} title={words.dismissTitle} onClick={onDismiss}><CloseIcon /></button>}
        {kind === 'check' && lastSession && <button type="button" className="cp-button" data-size="small" data-variant="quiet" onClick={() => openSession(lastSession.id)}>{words.seeRun}</button>}
        {kind === 'check' && starts && <button type="button" className="cp-button" data-size="small" onClick={() => runTrigger(trigger.id)}><RefreshIcon />{words.retry}</button>}
        {kind === 'work' && busy && starts && <button type="button" className="cp-button" data-size="small" data-variant="quiet" disabled={busy.state === 'starting'} onClick={() => send({ t: 'interrupt', sessionId: busy.id })}>{t.automata.triggers.stop}</button>}
        {script && cancels && <button type="button" className="cp-button" data-size="small" data-variant="quiet" onClick={() => cancelTriggerRun(script.id)}>{t.automata.triggers.stop}</button>}
        {kind === 'work' && busy && <button type="button" className="cp-button" data-size="small" onClick={() => openSession(busy.id)}><MessageIcon />{t.automata.board.detail.open}</button>}
        {kind === 'ask' && busy && <button type="button" className="cp-button" data-size="small" data-variant="primary" onClick={() => openSession(busy.id)}>{words.reply}</button>}
      </span>
    </div>
  );
}

/** An automation of the list. `thin`: one line, among many; `where`: with the folder it works in. */
function TriggerRow({ trigger, now, thin, where, current, filing, onPick, onEdit }: { trigger: Trigger; now: number; thin: boolean; where: boolean; current: boolean; filing: readonly MenuItem[]; onPick: () => void; onEdit?: () => void }) {
  const { menu, close, triggers, openAt } = useContextMenu<string>();
  const { runTrigger, deleteTrigger, saveTrigger } = useSessions.getState();
  const runs = useCan('runTrigger'), hookBase = useSessions((s) => (s.preferences.hooksAddress ? `${s.preferences.hooksAddress}/hooks` : s.triggers.hookBase));
  const state = useSessions((s) => s.triggers);
  const sessions = useSessions((s) => s.sessions);
  const teams = useSessions((s) => s.teams.teams);
  const paused = useSessions((s) => s.preferences.automataPaused);
  const words = t.automata;
  const { busy } = busyOf(state.runs, sessions, trigger.id);
  const script = busy ? undefined : scriptRunOf(state.runs, trigger.id);
  let live: 'ask' | 'work' | undefined = script ? 'work' : undefined;
  if (busy) live = busy.state === 'perm' ? 'ask' : 'work';
  const since = busy ? (live === 'ask' ? busy.stateSince : busy.busySince ?? busy.stateSince) : script?.at;
  const team = trigger.team ? teams.find((each) => each.id === trigger.team)?.name ?? words.triggers.errors.team : '';
  const does = trigger.script?.only ? trigger.script.command || words.board.detail.script : trigger.prompt;
  const folder = folderOf(trigger, teams);
  const toggle = () => saveTrigger(trigger.id, { ...inputOf(trigger), enabled: !trigger.enabled });
  return (
    <>
      <div className="cp-autos__row" role="listitem" aria-current={current || undefined} data-thin={thin || undefined} data-off={!trigger.enabled || undefined} data-live={live} onClick={onPick} {...triggers('row')}>
        <span className="cp-autos__tile"><TriggerFace trigger={trigger} />{live && <Fibre />}</span>
        <span className="cp-autos__name">
          <button type="button" onClick={(event) => { event.stopPropagation(); onPick(); }}>{trigger.name}</button>
          {thin ? where && <small>{folderName(folder)}</small> : <small title={scheduleLabel(trigger)}>{[team, does.trim().split('\n')[0]].filter(Boolean).join(', ')}</small>}
        </span>
        <button type="button" className="cp-icon-button cp-autos__more" data-size="small" aria-label={`${words.board.more}: ${trigger.name}`} aria-haspopup="menu" onClick={(event) => openAt('row', event)}><MoreIcon /></button>
        <Bars statuses={lastRuns(state.runs, trigger.id, sessions)} />
        <span className="cp-autos__next" title={scheduleLabel(trigger)}>
          {since === undefined ? <NextLabel trigger={trigger} now={now} paused={paused} />
            : <><b className="cp-autos__live"><span className="cp-autos__live-dot" aria-hidden="true" />{live === 'ask' ? capitalized(words.triggers.outcome.asking) : words.board.live}</b><small>{live === 'ask' ? formatDuration(now - since) : words.board.since(formatDuration(now - since))}</small></>}
        </span>
        <span className="cp-autos__switch" onClick={(event) => event.stopPropagation()}>
          {onEdit && <Switch checked={trigger.enabled} label={trigger.enabled ? words.triggers.pause : words.triggers.resume} onChange={toggle} />}
        </span>
      </div>
      {menu && (
        <ContextMenu key={menu.id} menu={menu} label={trigger.name} onClose={close}>
          <MenuItems close={close} items={[
            ...(runs ? [{ label: words.triggers.runNow, icon: <PlayIcon />, run: () => runTrigger(trigger.id), disabled: !!busy || !!script }] : []),
            ...(onEdit ? [{ label: words.board.detail.edit, icon: <PencilIcon />, run: onEdit }, { label: trigger.enabled ? words.triggers.pause : words.triggers.resume, icon: trigger.enabled ? <PauseIcon /> : <PlayIcon />, run: toggle }] : []),
            ...(trigger.kind === 'webhook' ? [{ label: words.board.detail.copyHook, icon: <CopyIcon />, run: () => void navigator.clipboard.writeText(hookUrl(hookBase, trigger)) }] : []),
            ...filing,
            ...(onEdit ? [{ label: words.triggers.remove, icon: <RemoveIcon />, run: () => askSure({ title: t.common.sure.delete(trigger.name), said: t.common.sure.automation, yes: t.common.sure.deleteYes, act: () => deleteTrigger(trigger.id) }), danger: true }] : []),
          ]} />
        </ContextMenu>
      )}
    </>
  );
}

/** Every automation is paused: nothing starts until they are resumed. */
function Paused() {
  const words = t.automata.board;
  const sets = useCanSet('automataPaused');
  return (
    <div className="cp-autos__paused" role="status">
      <PauseIcon /><span><b>{words.allPausedShort}</b> {words.allPaused}</span>
      {sets && <button type="button" className="cp-button" onClick={() => useSessions.getState().setPreferences({ automataPaused: false })}><PlayIcon />{words.resumeAll}</button>}
    </div>
  );
}

function PageMenu({ onNewSection, order }: { onNewSection?: () => void; order?: { on: BoardOrder; all: readonly BoardOrder[]; choose: (order: BoardOrder) => void } }) {
  const [open, setOpen] = useState(false);
  const box = useRef<HTMLDivElement>(null), button = useRef<HTMLButtonElement>(null), menu = useRef<HTMLDivElement>(null);
  useDismiss(open, box, () => setOpen(false));
  useMenuBelow(open, button, menu);
  const paused = useSessions((s) => s.preferences.automataPaused);
  const setsPause = useCanSet('automataPaused'), manages = useCan('saveTrigger');
  const { openSettings, setPreferences } = useSessions.getState();
  const words = t.automata.board;
  const run = (action: () => void) => () => { setOpen(false); action(); };
  if (!setsPause && !manages && !onNewSection && !order) return null;
  return (
    <div className="cp-autos__menu" ref={box}>
      <button ref={button} type="button" className="cp-icon-button" aria-label={words.more} title={words.more} aria-expanded={open} aria-haspopup="menu" onClick={() => setOpen(!open)}><MoreIcon /></button>
      {open && (
        <div ref={menu} className="cp-detail__menu" popover="manual" role="menu" aria-label={words.more}>
          {setsPause && (
            <button type="button" role="menuitemcheckbox" aria-checked={paused} onClick={run(() => setPreferences({ automataPaused: !paused }))}>
              <PauseIcon />{words.pauseAll}<span className="cp-switch cp-detail__menu-switch" aria-hidden="true"><span className="cp-switch__thumb" /></span>
            </button>
          )}
          {order && <MenuItems close={() => setOpen(false)} items={[{ label: words.by.label, icon: <ClockIcon />, inside: order.all.map((each) => ({ id: each, label: words.by[each], checked: each === order.on, run: () => order.choose(each) })) }]} />}
          {onNewSection && <button type="button" role="menuitem" onClick={run(onNewSection)}><NewFolderIcon />{t.session.list.newSection}</button>}
          {manages && <button type="button" role="menuitem" onClick={run(() => openSettings(true, 'accounts', 'automataAccount'))}><ItsMeIcon />{words.account}</button>}
          {manages && <button type="button" role="menuitem" onClick={run(() => openSettings(true, 'connections'))}><MessageIcon />{words.connections}</button>}
        </div>
      )}
    </div>
  );
}

function Bars({ statuses }: { statuses: (RunStatus | null)[] }) {
  const outcome = t.automata.triggers.outcome;
  return (
    <span className="cp-autos__bars" data-none={statuses.every((status) => status === null) || undefined}>
      {statuses.map((status, index) => (
        // biome-ignore lint/suspicious/noArrayIndexKey: seven fixed places
        <i key={index} data-tone={status ? toneOf(status) : undefined} title={status ? capitalized(outcome[status]) : undefined} />
      ))}
    </span>
  );
}

function NextLabel({ trigger, now, paused }: { trigger: Trigger; now: number; paused: boolean }) {
  const words = t.automata.board;
  if (!trigger.enabled) return <small>{words.filters.paused.toLowerCase()}</small>;
  if (trigger.kind === 'webhook') return <small>{words.onCall}</small>;
  if (paused) return <small>-</small>;
  const next = nextStart(trigger, now);
  return next ? <><b>{formatClock(next)}</b><small>{upcoming(next, now)}</small></> : <small>{words.starts.never.toLowerCase()}</small>;
}

/** Filters, each with how many it holds. */
function FilterList<Key extends string>({ label, value, items, onChange }: { label: string; value: Key; items: readonly { key: Key; name: string; count: number }[]; onChange: (key: Key) => void }) {
  return (
    <select value={value} aria-label={label} onChange={(event) => onChange(event.target.value as Key)}>
      {items.map((item) => <option key={item.key} value={item.key}>{`${item.name} (${item.count})`}</option>)}
    </select>
  );
}

const wentWrong = (run: TriggerRun, sessions: Record<string, SessionInfo>) => needsCheck(toneOf(runStatus(run, sessions[run.sessionId ?? ''])));

function History({ failed, onPick }: { failed: boolean; onPick: (id: string) => void }) {
  const state = useSessions((s) => s.triggers);
  const sessions = useSessions((s) => s.sessions);
  const now = useNow(30_000);
  const names = new Map(state.triggers.map((each) => [each.id, each.name]));
  const runs = failed ? state.runs.filter((run) => wentWrong(run, sessions)) : state.runs;
  const days = new Map<string, TriggerRun[]>();
  for (const run of runs) { const key = dayName(run.at, now); days.set(key, [...(days.get(key) ?? []), run]); }
  return (
    <>
      {runs.length ? [...days].map(([day, list]) => (
        <section key={day} aria-label={day}>
          <div className="cp-autos__head"><h3>{day}<small>{list.length}</small></h3></div>
          <RunList runs={list} now={now} names={names} onPick={onPick} />
        </section>
      )) : <div className="cp-block"><EmptyState icon={<ClockIcon />} title={t.common.empty.triggerRuns.title} text={t.common.empty.triggerRuns.text} /></div>}
    </>
  );
}
