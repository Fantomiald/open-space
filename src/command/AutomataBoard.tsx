import { useEffect, useMemo, useRef, useState } from 'react';
import type { SessionInfo } from '../../shared/protocol.ts';
import { hookUrl, inputOf, type Trigger, type TriggerRun } from '../../shared/triggers.ts';
import { locale, t } from '../i18n/index.ts';
import { capitalized, formatClock, formatDuration, homeRelative } from '../lib/format.ts';
import { useMedia, WIDE_LAYOUT } from '../lib/media.ts';
import { readPreference, writePreference } from '../lib/preferences.ts';
import { useNow } from '../lib/useNow.ts';
import { displayName, isWorking } from '../state/queue.ts';
import { useSessions } from '../state/sessions.ts';
import { boardStats, dayTones, FILTERS, lastFive, lastTones, matchesFilter, sortTriggers, toneOf, WATCH_ORDER, watchOf, type BoardFilter, type BoardSort, type RunTone, type WatchKind } from '../state/trigger-board.ts';
import { nextStart, runsOf as allRunsOf, runStatus, type RunStatus } from '../state/triggers.ts';
import { accountName } from './Accounts.tsx';
import { dayLabel, DeletedTriggers, familyOf, folderName, KindIcon, RunsPage, scheduleLabel, TriggerForm, TriggerIcon } from './AutomataDialog.tsx';
import {
  AgentIcon, AlertIcon, ArrowsIcon, AutomatonIcon, BackIcon, ClockIcon, CloseIcon, CopyIcon, FailedIcon, ItsMeIcon, MessageIcon, MoreIcon, PauseIcon, PencilIcon, PipelineIcon, PlayIcon, PlusIcon, QuestionIcon, ReadyIcon, RefreshIcon, RemoveIcon, SearchIcon, StartingIcon, StopIcon, TestIcon, WebhookIcon,
} from './Icons.tsx';
import { EmptyState } from './PrefsRow.tsx';
import { Segmented } from './Segmented.tsx';
import { Switch } from './Switch.tsx';
import { useCan, useCanSet } from './useCan.ts';
import { useDismiss } from './useDismiss.ts';
import { useMenuBelow } from './useMenuBelow.ts';
import { Fibre } from './Fibre.tsx';

type View = 'list' | 'history' | 'external';
type Tab = 'overview' | 'runs';
type Editing = { id: string | null; focus?: 'test' } | null;

const DAY_MS = 86_400_000;

function shortDate(at: number, now: number): string {
  const startOf = (time: number) => new Date(time).setHours(0, 0, 0, 0);
  const days = Math.round((startOf(now) - startOf(at)) / DAY_MS);
  if (days === 0) return formatClock(at);
  if (days === 1) return dayLabel(at, now);
  return `${new Date(at).toLocaleDateString(locale(), { day: '2-digit', month: '2-digit' })} ${formatClock(at)}`;
}

function dayName(at: number, now: number): string {
  const startOf = (time: number) => new Date(time).setHours(0, 0, 0, 0);
  const days = Math.round((startOf(at) - startOf(now)) / DAY_MS);
  if (days >= -1) return capitalized(new Intl.RelativeTimeFormat(locale(), { numeric: 'auto' }).format(days, 'day'));
  return capitalized(new Date(at).toLocaleDateString(locale(), { weekday: 'long', day: 'numeric', month: 'long' }));
}

function busyOf(runs: readonly TriggerRun[], sessions: Record<string, SessionInfo>, triggerId: string) {
  const working = allRunsOf(runs, triggerId).flatMap((run) => {
    const session = run.outcome === 'started' ? sessions[run.sessionId ?? ''] : undefined;
    return session && (isWorking(session) || session.state === 'perm') ? [session] : [];
  });
  return { working, busy: working.find((session) => session.state === 'perm') ?? working[0] ?? null };
}

function ToneIcon({ tone }: { tone: RunTone }) {
  if (tone === 'ok') return <ReadyIcon />;
  if (tone === 'capped') return <AlertIcon />;
  if (tone === 'bad') return <FailedIcon />;
  if (tone === 'ask') return <QuestionIcon />;
  if (tone === 'live') return <StartingIcon />;
  return <ClockIcon />;
}

function useMenu() {
  const [open, setOpen] = useState(false);
  const box = useRef<HTMLDivElement>(null), button = useRef<HTMLButtonElement>(null), menu = useRef<HTMLDivElement>(null);
  useDismiss(open, box, () => setOpen(false));
  useMenuBelow(open, button, menu);
  return { open, setOpen, box, button, menu };
}

const openSession = (id: string) => { const { openAutomata, show } = useSessions.getState(); openAutomata(false); show(id); };

export function AutomataPage() {
  const state = useSessions((s) => s.triggers);
  const sessions = useSessions((s) => s.sessions);
  const picked = useSessions((s) => s.automatonId);
  const fresh = useSessions((s) => s.automataFresh);
  const paused = useSessions((s) => s.preferences.automataPaused);
  const external = useSessions((s) => s.preferences.automataFolder !== '' || s.automata.running.length + s.automata.recent.length > 0);
  const { saveTrigger } = useSessions.getState();
  const manages = useCan('saveTrigger'), readsRuns = useCan('automatonLog');
  const narrow = !useMedia(WIDE_LAYOUT);
  const now = useNow(30_000);
  const words = t.automata.board;
  const [view, setView] = useState<View>(() => (picked && readsRuns ? 'external' : 'list'));
  const [filter, setFilter] = useState<BoardFilter>('all');
  const [sort, setSort] = useState<BoardSort>('next');
  const [editing, setEditing] = useState<Editing>(() => (fresh && manages && !(picked && readsRuns) ? { id: null } : null));
  const [chosen, setChosen] = useState<string | null>(null);
  const [tab, setTab] = useState<Tab>('overview');

  const tones = useMemo(() => lastTones(state.runs, sessions), [state.runs, sessions]);
  const stats = useMemo(() => boardStats(state.triggers, state.runs, sessions, now), [state.triggers, state.runs, sessions, now]);
  const sorted = useMemo(() => sortTriggers(state.triggers, sort, now), [state.triggers, sort, now]);
  const rows = sorted.filter((trigger) => matchesFilter(filter, trigger, tones.get(trigger.id)));
  const counts = Object.fromEntries(FILTERS.map((each) => [each, state.triggers.filter((trigger) => matchesFilter(each, trigger, tones.get(trigger.id))).length])) as Record<BoardFilter, number>;
  const live = state.triggers.filter((trigger) => busyOf(state.runs, sessions, trigger.id).busy).length;

  const pickedId = chosen && state.triggers.some((each) => each.id === chosen) ? chosen : narrow ? null : sorted[0]?.id ?? null;
  const trigger = pickedId ? state.triggers.find((each) => each.id === pickedId) ?? null : null;
  const edited = editing?.id ? state.triggers.find((each) => each.id === editing.id) ?? null : null;
  const changedAt = edited ? state.history[edited.id]?.[0]?.at ?? 0 : 0;

  const known = useRef(new Set(state.triggers.map((each) => each.id)));
  useEffect(() => {
    const added = state.triggers.find((each) => !known.current.has(each.id));
    known.current = new Set(state.triggers.map((each) => each.id));
    if (!added) return;
    setChosen(added.id);
    setEditing(null);
    setTab('overview');
  }, [state.triggers]);
  useEffect(() => { if (editing?.id && !edited) setEditing(null); }, [editing, edited]);

  const pick = (id: string, next: Tab = 'overview') => { setChosen(id); setEditing(null); setTab(next); if (view === 'external') setView('list'); };
  const toggle = (each: Trigger) => saveTrigger(each.id, { ...inputOf(each), enabled: !each.enabled });
  const create = () => { setEditing({ id: null }); if (view === 'external') setView('list'); };
  const views: { key: View; label: string }[] = [
    { key: 'list', label: words.views.list },
    { key: 'history', label: words.views.history },
    ...(external && readsRuns ? [{ key: 'external' as const, label: t.automata.tabs.runs }] : []),
  ];

  const side = view === 'external' || editing ? null
    : trigger && (!narrow || chosen) ? <Inspector key={trigger.id} trigger={trigger} tab={tab} onTab={setTab} narrow={narrow} onBack={() => setChosen(null)} onEdit={(focus) => setEditing({ id: trigger.id, focus })} />
    : null;

  return (
    <section className="cp-autos" aria-label={t.automata.title} data-side={side ? true : undefined} data-view={view} data-editing={editing ? true : undefined}>
      <div className="cp-autos__main">
        <header className="cp-autos__top">
          <h2>{t.automata.title}</h2>
          {paused ? <PausedPill /> : state.triggers.length > 0 ? (
            <span className="cp-autos__summary">
              <b>{words.summary.active(state.triggers.filter((each) => each.enabled).length)}</b>
              {live > 0 && <><i aria-hidden="true" /><span className="cp-autos__live"><span className="cp-autos__live-dot" aria-hidden="true" />{words.summary.live(live)}</span></>}
              {stats.next && <><i aria-hidden="true" />{words.summary.next} <b>{formatClock(stats.next.at)}</b></>}
            </span>
          ) : <span className="cp-autos__summary">{words.intro}</span>}
          <span className="cp-autos__grow" />
          {(state.triggers.length > 0 || views.length > 2) && <Segmented className="cp-autos__segmented" label={t.automata.title} value={editing ? 'list' : view} items={views} onChange={(key) => { setEditing(null); setView(key); }} />}
          {manages && <button type="button" className="cp-button cp-autos__new" data-variant="create" aria-pressed={!!editing && !editing.id} onClick={create}><PlusIcon /><span>{words.add}</span></button>}
          <PageMenu />
        </header>
        {editing ? <TriggerForm key={`${editing.id ?? 'new'}:${changedAt}`} trigger={edited} focus={editing.focus} onCancel={() => setEditing(null)} />
          : view === 'external' ? <div className="cp-autos__external"><RunsPage /></div> : <>
            {view === 'list' && <Watch now={now} onPick={pick} />}
            {view === 'history' ? <History onPick={(id) => pick(id, 'runs')} /> : (
              <div className="cp-autos__list">
                {state.triggers.length > 0 && (
                  <div className="cp-autos__filters">
                    <Segmented className="cp-autos__segmented" label={words.filtersLabel} value={filter} onChange={setFilter} items={FILTERS.filter((each) => counts[each] || each === 'all' || each === filter).map((each) => ({
                      key: each, label: <>{words.filters[each]}<small data-warn={(each === 'check' && counts[each] > 0) || undefined}>{counts[each]}</small></>,
                    }))} />
                    <span className="cp-autos__grow" />
                    <button type="button" className="cp-button" data-variant="quiet" title={words.sortHint} onClick={() => setSort(sort === 'next' ? 'name' : 'next')}><ArrowsIcon />{words.sort[sort]}</button>
                  </div>
                )}
                <div className="cp-autos__rows" role="list" aria-label={t.automata.title}>
                  {rows.length === 0 && (state.triggers.length
                    ? <EmptyState icon={<SearchIcon />} title={t.common.empty.automataFiltered.title} text={t.common.empty.automataFiltered.text} />
                    : <EmptyState icon={<AutomatonIcon />} title={t.common.empty.automata.title} text={t.common.empty.automata.text}>
                        {manages && <button type="button" className="cp-button" data-variant="primary" onClick={create}><PlusIcon />{t.automata.room.add}</button>}
                      </EmptyState>)}
                  {rows.map((each) => <TriggerRow key={each.id} trigger={each} now={now} current={pickedId === each.id} onPick={() => pick(each.id)} onToggle={manages ? () => toggle(each) : undefined} />)}
                  <DeletedTriggers />
                </div>
              </div>
            )}
          </>}
      </div>
      {side && <aside className="cp-autos__side">{side}</aside>}
    </section>
  );
}

function Watch({ now, onPick }: { now: number; onPick: (id: string) => void }) {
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
    const kind = watchOf(busy ? (busy.state === 'perm' ? 'perm' : 'work') : null, tones.get(trigger.id));
    return kind && !(kind === 'check' && dismissed.includes(dismissKey(trigger.id))) ? [{ trigger, kind, busy }] : [];
  }).sort((a, b) => WATCH_ORDER.indexOf(a.kind) - WATCH_ORDER.indexOf(b.kind)).slice(0, 3);
  if (!items.length) return null;
  return (
    <div className="cp-autos__watch" role="list" aria-label={t.automata.board.watch.title} data-count={items.length}>
      {items.map((item) => <WatchItem key={item.trigger.id} {...item} now={now} onPick={() => onPick(item.trigger.id)} onDismiss={() => dismiss(item.trigger.id)} />)}
    </div>
  );
}

function WatchItem({ trigger, kind, busy, now, onPick, onDismiss }: { trigger: Trigger; kind: WatchKind; busy: SessionInfo | null; now: number; onPick: () => void; onDismiss: () => void }) {
  const state = useSessions((s) => s.triggers);
  const sessions = useSessions((s) => s.sessions);
  const { runTrigger, send } = useSessions.getState();
  const starts = useCan('runTrigger');
  const words = t.automata.board.watch, outcome = t.automata.triggers.outcome;
  const last = allRunsOf(state.runs, trigger.id).find((run) => run.source !== 'test');
  const lastSession = last?.sessionId ? sessions[last.sessionId] : undefined;
  const status = last ? runStatus(last, lastSession) : null;
  const tone = kind === 'check' && status ? toneOf(status) : kind === 'ask' ? 'ask' : 'live';
  const text = kind === 'check' && last && status ? `${capitalized(outcome[status])} · ${dayLabel(last.at, now)}`
    : busy ? `${kind === 'ask' ? words.ask : words.work} · ${words.since(formatDuration(now - (kind === 'ask' ? busy.stateSince : busy.busySince ?? busy.stateSince)))}`
    : '';
  return (
    <div className="cp-autos__watch-item" role="listitem" data-tone={tone}>
      <span className="cp-autos__tile"><TriggerIcon trigger={trigger} /></span>
      <button type="button" className="cp-autos__watch-name" onClick={onPick}>{trigger.name}</button>
      <span className="cp-autos__watch-text">{text}</span>
      <span className="cp-autos__watch-actions">
        {kind === 'ask' && busy && <button type="button" className="cp-button" data-size="small" data-variant="primary" onClick={() => openSession(busy.id)}>{words.reply}</button>}
        {kind === 'check' && starts && <button type="button" className="cp-button" data-size="small" onClick={() => runTrigger(trigger.id)}><RefreshIcon />{words.retry}</button>}
        {kind === 'check' && lastSession && <button type="button" className="cp-button" data-size="small" data-variant="quiet" onClick={() => openSession(lastSession.id)}>{words.seeRun}</button>}
        {kind === 'work' && busy && <button type="button" className="cp-button" data-size="small" onClick={() => openSession(busy.id)}><MessageIcon />{t.automata.board.detail.open}</button>}
        {kind === 'work' && busy && starts && <button type="button" className="cp-button" data-size="small" data-variant="quiet" disabled={busy.state === 'starting'} onClick={() => send({ t: 'interrupt', sessionId: busy.id })}>{t.automata.triggers.stop}</button>}
      </span>
      {kind === 'check' && <button type="button" className="cp-icon-button cp-autos__watch-close" data-size="small" aria-label={words.dismiss(trigger.name)} title={words.dismissTitle} onClick={onDismiss}><CloseIcon /></button>}
    </div>
  );
}

function TriggerRow({ trigger, now, current, onPick, onToggle }: { trigger: Trigger; now: number; current: boolean; onPick: () => void; onToggle?: () => void }) {
  const state = useSessions((s) => s.triggers);
  const sessions = useSessions((s) => s.sessions);
  const paused = useSessions((s) => s.preferences.automataPaused);
  const team = useSessions((s) => s.teams.teams.find((each) => each.id === trigger.team)?.name);
  const words = t.automata;
  const { busy } = busyOf(state.runs, sessions, trigger.id);
  return (
    <div className="cp-autos__row" role="listitem" aria-current={current || undefined} data-off={!trigger.enabled || undefined} data-live={busy ? (busy.state === 'perm' ? 'ask' : 'work') : undefined} onClick={onPick}>
      <span className="cp-autos__tile"><TriggerIcon trigger={trigger} />{busy && <Fibre />}</span>
      <span className="cp-autos__name">
        <button type="button" onClick={(event) => { event.stopPropagation(); onPick(); }}>{trigger.name}</button>
        <small>{trigger.team ? <><PipelineIcon />{team ?? words.triggers.errors.team}</> : <><AgentIcon />{familyOf(trigger.model)}{trigger.effort ? ` · ${trigger.effort}` : ''}</>}</small>
      </span>
      <span className="cp-autos__when" title={scheduleLabel(trigger)}><KindIcon trigger={trigger} /><span>{scheduleLabel(trigger)}</span></span>
      <Squares statuses={lastFive(state.runs, trigger.id, sessions)} />
      <span className="cp-autos__next">
        {busy ? <><b className="cp-autos__live"><span className="cp-autos__live-dot" aria-hidden="true" />{busy.state === 'perm' ? capitalized(words.triggers.outcome.asking) : words.board.live}</b><small>{busy.state === 'perm' ? formatDuration(now - busy.stateSince) : words.board.since(formatDuration(now - (busy.busySince ?? busy.stateSince)))}</small></>
          : <NextLabel trigger={trigger} now={now} paused={paused} />}
      </span>
      <span className="cp-autos__switch" onClick={(event) => event.stopPropagation()}>
        {onToggle && <Switch checked={trigger.enabled} label={trigger.enabled ? words.triggers.pause : words.triggers.resume} onChange={onToggle} />}
      </span>
    </div>
  );
}

function PausedPill() {
  const words = t.automata.board;
  const sets = useCanSet('automataPaused');
  return (
    <>
      <span className="cp-autos__paused" role="status" title={words.allPaused}><PauseIcon />{words.allPausedShort}</span>
      {sets && <button type="button" className="cp-button" onClick={() => useSessions.getState().setPreferences({ automataPaused: false })}><PlayIcon />{words.resumeAll}</button>}
    </>
  );
}

function PageMenu() {
  const { open, setOpen, box, button, menu } = useMenu();
  const paused = useSessions((s) => s.preferences.automataPaused);
  const setsPause = useCanSet('automataPaused'), manages = useCan('saveTrigger');
  const { openSettings, setPreferences } = useSessions.getState();
  const words = t.automata.board;
  const run = (action: () => void) => () => { setOpen(false); action(); };
  if (!setsPause && !manages) return null;
  return (
    <div className="cp-autos__menu" ref={box}>
      <button ref={button} type="button" className="cp-icon-button" data-variant="outlined" aria-label={words.more} title={words.more} aria-expanded={open} aria-haspopup="menu" onClick={() => setOpen(!open)}><MoreIcon /></button>
      {open && (
        <div ref={menu} className="cp-detail__menu" popover="manual" role="menu" aria-label={words.more}>
          {setsPause && (
            <button type="button" role="menuitemcheckbox" aria-checked={paused} onClick={run(() => setPreferences({ automataPaused: !paused }))}>
              <PauseIcon />{words.pauseAll}<span className="cp-switch cp-detail__menu-switch" aria-hidden="true"><span className="cp-switch__thumb" /></span>
            </button>
          )}
          {manages && <button type="button" role="menuitem" onClick={run(() => openSettings(true, 'accounts', 'automataAccount'))}><ItsMeIcon />{words.account}</button>}
          {manages && <button type="button" role="menuitem" onClick={run(() => openSettings(true, 'connections'))}><MessageIcon />{words.connections}</button>}
        </div>
      )}
    </div>
  );
}

function Squares({ statuses }: { statuses: (RunStatus | null)[] }) {
  const outcome = t.automata.triggers.outcome;
  return (
    <span className="cp-autos__squares">
      {statuses.map((status, index) => (
        // biome-ignore lint/suspicious/noArrayIndexKey: five fixed places
        <i key={index} data-tone={status ? toneOf(status) : undefined} title={status ? capitalized(outcome[status]) : undefined} />
      ))}
    </span>
  );
}

function NextLabel({ trigger, now, paused }: { trigger: Trigger; now: number; paused: boolean }) {
  const words = t.automata.board;
  if (!trigger.enabled) return <span className="cp-autos__chip"><PauseIcon />{words.filters.paused}</span>;
  if (trigger.kind === 'webhook') return <span className="cp-autos__chip" data-kind="webhook"><WebhookIcon />{words.onCall}</span>;
  if (paused) return <small>-</small>;
  const next = nextStart(trigger, now);
  if (!next) return null;
  return <><b>{formatClock(next)}</b><small>{next - now < DAY_MS ? words.in(formatDuration(next - now)) : dayLabel(next, now).replace(` ${formatClock(next)}`, '')}</small></>;
}

/** Whether a run's row ends with a button: one that cancels it while queued, or one that opens its session. */
function runActs(run: TriggerRun, sessions: Record<string, SessionInfo>, cancels: boolean): boolean {
  return (cancels && run.outcome === 'queued') || (!!run.sessionId && !!sessions[run.sessionId]);
}

/** A list of runs; `data-bare` when no row has a button, so the rows drop the column kept for one. */
function RunList({ runs, now, names, onPick }: { runs: readonly TriggerRun[]; now: number; names?: ReadonlyMap<string, string>; onPick?: (triggerId: string) => void }) {
  const sessions = useSessions((s) => s.sessions);
  const cancels = useCan('cancelTriggerRun');
  const bare = !runs.some((run) => runActs(run, sessions, cancels));
  return (
    <ul className="cp-autos__runs" data-named={names ? true : undefined} data-bare={bare || undefined}>
      {runs.map((run) => <RunRow key={run.id} run={run} now={now} {...(names ? { name: names.get(run.triggerId) ?? run.triggerId, onName: () => onPick?.(run.triggerId) } : {})} />)}
    </ul>
  );
}

function RunRow({ run, now, name, onName }: { run: TriggerRun; now: number; name?: string; onName?: () => void }) {
  const when = name === undefined ? shortDate(run.at, now) : formatClock(run.at);
  const sessions = useSessions((s) => s.sessions);
  const { cancelTriggerRun } = useSessions.getState();
  const cancels = useCan('cancelTriggerRun');
  const words = t.automata.triggers;
  const session = run.sessionId ? sessions[run.sessionId] : undefined;
  const status = runStatus(run, session);
  const tone = toneOf(status);
  return (
    <li className="cp-autos__run" data-tone={tone}>
      <ToneIcon tone={tone} />
      {name !== undefined && <button type="button" className="cp-autos__run-name" onClick={onName}>{name}</button>}
      <span className="cp-autos__run-text" title={run.error}>
        {capitalized(words.outcome[status])}{status === 'seat' && run.places ? ` (${run.places}/${run.places})` : ''} <span>· {words.source[run.source]}{run.error ? ` · ${run.error}` : ''}</span>
      </span>
      <span className="cp-autos__run-when">{when}</span>
      {cancels && run.outcome === 'queued'
        ? <button type="button" className="cp-button" data-size="small" onClick={() => cancelTriggerRun(run.id)}>{words.cancelQueued}</button>
        : session ? <button type="button" className="cp-icon-button" aria-label={`${displayName(session)} · ${words.openSession}`} title={`${displayName(session)} · ${words.openSession}`} onClick={() => openSession(session.id)}><MessageIcon /></button>
        : <span />}
    </li>
  );
}

function History({ onPick }: { onPick: (id: string) => void }) {
  const state = useSessions((s) => s.triggers);
  const sessions = useSessions((s) => s.sessions);
  const now = useNow(30_000);
  const words = t.automata.board;
  const [failed, setFailed] = useState(false);
  const names = new Map(state.triggers.map((each) => [each.id, each.name]));
  const wrong = (run: TriggerRun) => { const tone = toneOf(runStatus(run, sessions[run.sessionId ?? ''])); return tone === 'bad' || tone === 'capped'; };
  const runs = failed ? state.runs.filter(wrong) : state.runs;
  const days = new Map<string, TriggerRun[]>();
  for (const run of runs) { const key = dayName(run.at, now); days.set(key, [...(days.get(key) ?? []), run]); }
  return (
    <div className="cp-autos__list">
      <div className="cp-autos__filters">
        <Segmented className="cp-autos__segmented" label={words.views.history} value={failed ? 'failed' : 'all'} onChange={(key) => setFailed(key === 'failed')} items={[
          { key: 'all', label: <>{words.history.all}<small>{state.runs.length}</small></> },
          { key: 'failed', label: <>{words.history.failed}<small data-warn={state.runs.some(wrong) || undefined}>{state.runs.filter(wrong).length}</small></> },
        ]} />
      </div>
      <div className="cp-autos__rows">
        {runs.length ? [...days].map(([day, list]) => (
          <section key={day} className="cp-autos__day-runs" aria-label={day}>
            <h4>{day}<small>{list.length}</small></h4>
            <RunList runs={list} now={now} names={names} onPick={onPick} />
          </section>
        )) : <EmptyState icon={<ClockIcon />} title={t.common.empty.triggerRuns.title} text={t.common.empty.triggerRuns.text} />}
      </div>
    </div>
  );
}

function Days({ trigger, now }: { trigger: Trigger; now: number }) {
  const state = useSessions((s) => s.triggers);
  const sessions = useSessions((s) => s.sessions);
  const detail = t.automata.board.detail, legend = t.automata.board.day.legend;
  const tones = useMemo(() => dayTones(state.runs, trigger.id, sessions, now), [state.runs, trigger.id, sessions, now]);
  const first = now - (tones.length - 1) * DAY_MS;
  return (
    <section className="cp-autos__block" aria-label={detail.days}>
      <h4>{detail.days}</h4>
      <div className="cp-autos__days">
        {tones.map((tone, index) => {
          const at = first + index * DAY_MS;
          const label = `${new Date(at).toLocaleDateString(locale(), { weekday: 'short', day: 'numeric', month: 'short' })}${tone ? ` · ${legend[tone === 'idle' ? 'planned' : tone]}` : ''}`;
          // biome-ignore lint/suspicious/noArrayIndexKey: fourteen fixed days
          return <i key={index} data-tone={tone ?? undefined} title={label} />;
        })}
      </div>
      <div className="cp-autos__days-ends"><span>{new Date(first).toLocaleDateString(locale(), { day: 'numeric', month: 'short' })}</span><span>{detail.today}</span></div>
    </section>
  );
}

function Inspector({ trigger, tab, onTab, narrow, onBack, onEdit }: { trigger: Trigger; tab: Tab; onTab: (tab: Tab) => void; narrow: boolean; onBack: () => void; onEdit: (focus?: 'test') => void }) {
  const sessions = useSessions((s) => s.sessions);
  const state = useSessions((s) => s.triggers);
  const accounts = useSessions((s) => s.accounts);
  const preferences = useSessions((s) => s.preferences);
  const team = useSessions((s) => s.teams.teams.find((each) => each.id === trigger.team));
  const { saveTrigger, runTrigger, deleteTrigger, send } = useSessions.getState();
  const manages = useCan('saveTrigger'), starts = useCan('runTrigger');
  const now = useNow(30_000);
  const [confirmRemove, setConfirmRemove] = useState(false);
  const [copied, setCopied] = useState(false);
  const { open, setOpen, box, button, menu } = useMenu();
  const words = t.automata.triggers, board = t.automata.board, detail = board.detail, fields = words.fields;
  const next = trigger.enabled && !preferences.automataPaused ? nextStart(trigger, now) : null;
  const runs = allRunsOf(state.runs, trigger.id, Number.MAX_SAFE_INTEGER);
  const { working, busy } = busyOf(state.runs, sessions, trigger.id);
  const accountId = trigger.account || preferences.automataAccount || preferences.defaultAccount;
  const account = accounts.find((each) => each.id === (accountId || 'main'));
  const caps = [trigger.maxMinutes ? `${trigger.maxMinutes} min` : '', trigger.maxCost ? `${trigger.maxCost} $` : ''].filter(Boolean).join(' · ');
  const bots = state.messengers.filter((bot) => trigger.messengers.includes(bot.id)).map((bot) => bot.name);
  const hook = trigger.kind === 'webhook';
  const copyHook = () => {
    const base = preferences.hooksAddress ? `${preferences.hooksAddress}/hooks` : state.hookBase;
    void navigator.clipboard.writeText(hookUrl(base, trigger)).then(() => setCopied(true), () => {});
  };
  const pickMenu = (action: () => void) => () => { setOpen(false); action(); };

  const strip = busy ? (
    <div className="cp-autos__state" data-state={busy.state === 'perm' ? 'perm' : 'busy'}>
      <span className="cp-autos__state-dot" aria-hidden="true" />
      <span>{busy.state === 'perm' ? words.asking(busy.name) : working.length > 1 ? words.workingMany(working.length) : words.working(busy.name)}</span>
      <button type="button" className="cp-button" data-variant="quiet" onClick={() => openSession(busy.id)}><MessageIcon />{detail.open}</button>
      {starts && <button type="button" className="cp-icon-button" aria-label={words.stopHint(busy.name)} title={words.stopHint(busy.name)} disabled={busy.state === 'starting'} onClick={() => send({ t: 'interrupt', sessionId: busy.id })}><StopIcon /></button>}
    </div>
  ) : !trigger.enabled || preferences.automataPaused ? (
    <div className="cp-autos__state"><span className="cp-autos__state-dot" aria-hidden="true" /><span>{preferences.automataPaused ? board.allPausedShort : detail.pausedOne}</span></div>
  ) : hook ? (
    <div className="cp-autos__state" data-state="on">
      <span className="cp-autos__state-dot" aria-hidden="true" /><span>{detail.waitingHook}</span>
      <button type="button" className="cp-button" data-variant="quiet" onClick={copyHook}><CopyIcon />{copied ? detail.hookCopied : detail.copyHook}</button>
    </div>
  ) : (
    <div className="cp-autos__state" data-state="on">
      <span className="cp-autos__state-dot" aria-hidden="true" />
      <span>{next ? <>{board.stats.next} <b>{formatClock(next)}</b>, {next - now < DAY_MS ? board.in(formatDuration(next - now)) : dayLabel(next, now).replace(` ${formatClock(next)}`, '')}</> : fields.noNext}</span>
    </div>
  );

  return (
    <div className="cp-autos__inspector">
      <header className="cp-autos__head">
        <div className="cp-autos__title">
          {narrow && <button type="button" className="cp-icon-button" aria-label={detail.back} title={detail.back} onClick={onBack}><BackIcon /></button>}
          <span className="cp-autos__tile" data-size="large" data-live={busy ? (busy.state === 'perm' ? 'ask' : 'work') : undefined}><TriggerIcon trigger={trigger} />{busy && <Fibre />}</span>
          <div>
            <h3>{trigger.name}</h3>
            <p><KindIcon trigger={trigger} />{scheduleLabel(trigger)}<i aria-hidden="true" />{trigger.team ? team?.name ?? words.errors.team : familyOf(trigger.model)}</p>
          </div>
          {manages && <Switch checked={trigger.enabled} label={trigger.enabled ? words.pause : words.resume} onChange={() => saveTrigger(trigger.id, { ...inputOf(trigger), enabled: !trigger.enabled })} />}
        </div>
        <div className="cp-autos__actions">
          {starts && <button type="button" className="cp-button" data-variant={busy ? undefined : 'primary'} disabled={!!busy} onClick={() => runTrigger(trigger.id)}><PlayIcon />{words.runNow}</button>}
          {manages && hook && !trigger.team && <button type="button" className="cp-button" onClick={() => onEdit('test')}><TestIcon />{words.test}</button>}
          <span className="cp-autos__grow" />
          {manages && <button type="button" className="cp-icon-button" data-variant="outlined" aria-label={detail.edit} title={detail.edit} onClick={() => onEdit()}><PencilIcon /></button>}
          {manages && (
            <div className="cp-autos__menu" ref={box}>
              <button ref={button} type="button" className="cp-icon-button" data-variant="outlined" aria-label={board.more} title={board.more} aria-expanded={open} aria-haspopup="menu" onClick={() => { setOpen(!open); setConfirmRemove(false); }}><MoreIcon /></button>
              {open && (
                <div ref={menu} className="cp-detail__menu" popover="manual" role="menu" aria-label={board.more}>
                  {hook && <button type="button" role="menuitem" onClick={copyHook}><CopyIcon />{copied ? detail.hookCopied : detail.copyHook}</button>}
                  {hook && <hr className="cp-detail__separator" />}
                  {confirmRemove
                    ? <button type="button" role="menuitem" data-tone="danger" onClick={pickMenu(() => deleteTrigger(trigger.id))}><RemoveIcon />{words.confirmRemove}</button>
                    : <button type="button" role="menuitem" data-tone="danger" onClick={() => setConfirmRemove(true)}><RemoveIcon />{words.remove}</button>}
                </div>
              )}
            </div>
          )}
        </div>
        {strip}
      </header>
      <div className="cp-autos__body" data-tab={tab} key={tab}>
        {tab === 'runs' ? (
          <section className="cp-autos__block" aria-label={detail.runs}>
            <h4>{detail.runs}<button type="button" className="cp-link" onClick={() => onTab('overview')}>{detail.seeLess}</button></h4>
            {runs.length ? <RunList runs={runs} now={now} />
              : <EmptyState icon={<ClockIcon />} title={t.common.empty.triggerRuns.title} text={t.common.empty.triggerRuns.text} />}
            <p className="cp-autos__note">{words.busyRule(hook)}</p>
          </section>
        ) : (
          <>
            <Days trigger={trigger} now={now} />
            <section className="cp-autos__block" aria-label={detail.what}>
              <h4>{detail.what}</h4>
              {trigger.team && <p className="cp-autos__pipeline">{detail.pipeline}: <b>{team?.name ?? words.errors.team}</b></p>}
              <p className="cp-autos__prompt">{trigger.prompt}</p>
            </section>
            <section className="cp-autos__block" aria-label={detail.settings}>
              <h4>{detail.settings}{manages && <button type="button" className="cp-link" onClick={() => onEdit()}>{detail.edit}</button>}</h4>
              <dl className="cp-autos__facts">
                <div><dt>{detail.launches}</dt><dd>{trigger.team ? <><PipelineIcon />{team?.name ?? words.errors.team}</> : <><AgentIcon />{detail.session(familyOf(trigger.model))}{trigger.effort && <span className="cp-autos__mono"> · {trigger.effort}</span>}</>}</dd></div>
                {accounts.length > 1 && <div><dt>{t.common.accounts.session}</dt><dd>{account ? accountName(account) : fields.accountDefault}</dd></div>}
                {!trigger.team && <div><dt>{detail.folder}</dt><dd className="cp-autos__mono" title={trigger.cwd}>{homeRelative(trigger.cwd) || folderName(trigger.cwd)}</dd></div>}
                {trigger.role && <div><dt>{detail.role}</dt><dd>{trigger.role}</dd></div>}
                <div><dt>{detail.cap}</dt><dd>{caps || detail.noCap}</dd></div>
                <div><dt>{detail.notify}</dt><dd>{bots.length ? `${bots.join(', ')}, ${detail.notifyIssue}${trigger.notifyDone ? ` ${detail.notifyDone}` : ''}` : detail.notifyNone}</dd></div>
                {!trigger.team && <div><dt>{detail.tools}</dt><dd title={trigger.allowedTools.join('\n') || undefined}>{detail.toolsCount(trigger.allowedTools.length)}</dd></div>}
              </dl>
            </section>
            <section className="cp-autos__block" aria-label={detail.runs}>
              <h4>{detail.runs}{runs.length > 5 && <button type="button" className="cp-link" onClick={() => onTab('runs')}>{detail.seeAll}</button>}</h4>
              {runs.length ? <RunList runs={runs.slice(0, 5)} now={now} /> : <p className="cp-autos__note">{words.noRuns}</p>}
            </section>
          </>
        )}
      </div>
    </div>
  );
}
