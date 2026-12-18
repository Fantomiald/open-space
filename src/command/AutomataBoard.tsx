import { useEffect, useMemo, useRef, useState, type CSSProperties, type ReactNode } from 'react';
import { hookUrl, inputOf, type Trigger, type TriggerRun } from '../../shared/triggers.ts';
import { locale, t } from '../i18n/index.ts';
import { capitalized, formatClock, formatDuration, homeRelative } from '../lib/format.ts';
import { useMedia } from '../lib/media.ts';
import { useNow } from '../lib/useNow.ts';
import { isWorking } from '../state/queue.ts';
import { useSessions } from '../state/sessions.ts';
import { boardStats, dayMarks, dayTicks, FILTERS, lastFive, lastTones, matchesFilter, sortTriggers, toneOf, weekBars, type BoardFilter, type BoardSort, type RunTone } from '../state/trigger-board.ts';
import { nextStart, runsOf as allRunsOf, runStatus, type RunStatus } from '../state/triggers.ts';
import { accountName } from './Accounts.tsx';
import { dayLabel, folderName, RunsPage, scheduleLabel, TriggerIcon, TriggerPage } from './AutomataDialog.tsx';
import {
  ActivityIcon, AlertIcon, ArrowsIcon, AutomatonIcon, BackIcon, ClockIcon, CloseIcon, CopyIcon, CursorIcon, FailedIcon, ItsMeIcon, LogsIcon, MessageIcon, MoreIcon, PauseIcon, PencilIcon, PlayIcon, PlusIcon, PowerIcon,
  ReadyIcon, RemoveIcon, StartingIcon, StopIcon, TimerIcon, WeekIcon, SearchIcon,
} from './Icons.tsx';
import { EmptyState } from './PrefsRow.tsx';
import { ModelBadge } from './TeamFlow.tsx';
import { Switch } from './Switch.tsx';
import { useCan, useCanSet } from './useCan.ts';
import { useDismiss } from './useDismiss.ts';
import { useMenuBelow } from './useMenuBelow.ts';

type Panel = { kind: 'detail' | 'edit'; id: string } | { kind: 'new' } | { kind: 'runs' } | { kind: 'external' } | null;

const NARROW = '(max-width: 40rem)';
const MODEL_FAMILIES = ['opus', 'sonnet', 'haiku', 'fable'];

const familyOf = (model: string) => MODEL_FAMILIES.find((family) => model.toLowerCase().includes(family)) ?? model;

const firstLine = (text: string) => (text.trim().split('\n')[0] ?? '').replaceAll('`', '');

function shortDate(at: number, now: number): string {
  const startOf = (time: number) => new Date(time).setHours(0, 0, 0, 0);
  const days = Math.round((startOf(now) - startOf(at)) / 86_400_000);
  if (days <= 1) return dayLabel(at, now);
  return `${new Date(at).toLocaleDateString(locale(), { day: '2-digit', month: '2-digit' })} ${formatClock(at)}`;
}

function ToneIcon({ tone }: { tone: RunTone }) {
  if (tone === 'ok') return <ReadyIcon />;
  if (tone === 'capped') return <AlertIcon />;
  if (tone === 'bad') return <FailedIcon />;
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

export function AutomataPage() {
  const state = useSessions((s) => s.triggers);
  const sessions = useSessions((s) => s.sessions);
  const picked = useSessions((s) => s.automatonId);
  const fresh = useSessions((s) => s.automataFresh);
  const paused = useSessions((s) => s.preferences.automataPaused);
  const external = useSessions((s) => s.preferences.automataFolder !== '' || s.automata.running.length + s.automata.recent.length > 0);
  const { saveTrigger } = useSessions.getState();
  const manages = useCan('saveTrigger'), readsRuns = useCan('automatonLog');
  const narrow = useMedia(NARROW);
  const now = useNow(30_000);
  const words = t.automata, board = words.board;
  const [filter, setFilter] = useState<BoardFilter>('all');
  const [sort, setSort] = useState<BoardSort>('next');
  const [panel, setPanel] = useState<Panel>(() => (picked && readsRuns ? { kind: 'external' } : fresh && manages ? { kind: 'new' } : null));

  const tones = useMemo(() => lastTones(state.runs, sessions), [state.runs, sessions]);
  const bars = useMemo(() => weekBars(state.runs, now), [state.runs, now]);
  const stats = useMemo(() => boardStats(state.triggers, state.runs, sessions, now), [state.triggers, state.runs, sessions, now]);
  const sorted = useMemo(() => sortTriggers(state.triggers, sort, now), [state.triggers, sort, now]);
  const rows = sorted.filter((trigger) => matchesFilter(filter, trigger, tones.get(trigger.id)));
  const counts = Object.fromEntries(FILTERS.map((each) => [each, state.triggers.filter((trigger) => matchesFilter(each, trigger, tones.get(trigger.id))).length])) as Record<BoardFilter, number>;

  const shown: Panel = panel ?? (!narrow && sorted[0] ? { kind: 'detail', id: sorted[0].id } : null);
  const shownId = shown && 'id' in shown ? shown.id : null;
  const trigger = shownId ? state.triggers.find((each) => each.id === shownId) ?? null : null;

  const known = useRef(new Set(state.triggers.map((each) => each.id)));
  useEffect(() => {
    const added = state.triggers.find((each) => !known.current.has(each.id));
    known.current = new Set(state.triggers.map((each) => each.id));
    if (added) setPanel({ kind: 'detail', id: added.id });
    else if (shownId && !state.triggers.some((each) => each.id === shownId)) setPanel(null);
  }, [state.triggers, shownId]);

  const pick = (id: string) => setPanel({ kind: 'detail', id });
  const back = () => setPanel(narrow ? null : trigger ? { kind: 'detail', id: trigger.id } : null);
  const toggle = (each: Trigger) => saveTrigger(each.id, { ...inputOf(each), enabled: !each.enabled });

  const side = (() => {
    if (!shown) return null;
    if (shown.kind === 'new') return <TriggerPage key="new" trigger={null} close={() => setPanel(null)} />;
    if (shown.kind === 'external') return <RunsPage close={() => setPanel(null)} />;
    if (shown.kind === 'runs') return <AllRuns external={external && readsRuns} onPick={pick} onExternal={() => setPanel({ kind: 'external' })} close={() => setPanel(null)} />;
    if (!trigger) return null;
    if (shown.kind === 'edit') return <TriggerPage key={`${trigger.id}:${trigger.enabled}`} trigger={trigger} close={() => setPanel({ kind: 'detail', id: trigger.id })} />;
    return <TriggerDetail key={trigger.id} trigger={trigger} narrow={narrow} onBack={() => setPanel(null)} onEdit={() => setPanel({ kind: 'edit', id: trigger.id })} />;
  })();

  return (
    <section className="cp-automata-page cp-autos" aria-label={words.title} data-side={side ? true : undefined} data-open={panel ? true : undefined} data-paused={paused || undefined}>
      <div className="cp-autos__main">
        <header className="cp-autos__head">
          <h2>{words.title}</h2>
          {paused ? <PausedPill /> : <><p>{board.intro}</p><span className="cp-autos__grow" /></>}
          {!narrow && <button type="button" className="cp-button" aria-pressed={shown?.kind === 'runs'} onClick={() => setPanel({ kind: 'runs' })}><LogsIcon /><span>{board.allRuns}</span></button>}
          {manages && <button type="button" className="cp-button" onClick={() => setPanel({ kind: 'new' })}><PlusIcon /><span>{board.add}</span></button>}
          <PageMenu external={external && readsRuns} onExternal={() => setPanel({ kind: 'external' })} onRuns={narrow ? () => setPanel({ kind: 'runs' }) : undefined} />
        </header>
        <div className="cp-autos__overview">
        <div className="cp-autos__stats">
          <Stat icon={<ActivityIcon />} label={board.stats.runs} value={String(stats.runs)} note={board.stats.capped(stats.capped)} bars={bars} />
          <Stat icon={<ReadyIcon />} tone="ok" label={board.stats.success} value={stats.success === null ? '-' : `${stats.success} %`} note={stats.success === null ? board.stats.noEnded : stats.trend === null ? '' : board.stats.trend(stats.trend)} />
          <Stat icon={<AlertIcon />} tone={stats.check ? 'capped' : undefined} label={board.stats.check} value={String(stats.check)} note={stats.check ? board.stats.checkSome : board.stats.checkNone} onClick={stats.check ? () => setFilter('check') : undefined} />
          <Stat icon={<TimerIcon />} label={board.stats.next} value={stats.next && !paused ? formatClock(stats.next.at) : '-'} note={stats.next && !paused ? board.stats.nextCount(stats.next.count) : board.stats.noNext} />
        </div>
        <DayTrack now={now} onPick={pick} />
        </div>
        <div className="cp-autos__list">
        <div className="cp-autos__filters">
          <div className="cp-autos__tabs" role="tablist" aria-label={board.filtersLabel}>
            {FILTERS.map((each) => (counts[each] || each === 'all' || each === filter) && (
              <button key={each} type="button" role="tab" aria-selected={filter === each} data-filter={each} onClick={() => setFilter(each)}>
                {each === 'cron' && <WeekIcon />}{each === 'webhook' && <CursorIcon />}{board.filters[each]}<small data-warn={(each === 'check' && counts[each] > 0) || undefined}>{counts[each]}</small>
              </button>
            ))}
          </div>
          <span className="cp-autos__grow" />
          <button type="button" className="cp-button" data-variant="quiet" title={board.sortHint} onClick={() => setSort(sort === 'next' ? 'name' : 'next')}><ArrowsIcon />{board.sort[sort]}</button>
        </div>
        <div className="cp-autos__table" role="table" aria-label={words.title}>
          <div className="cp-autos__row" role="row" data-head>
            <span role="columnheader" /><span role="columnheader">{board.columns.name}</span><span role="columnheader">{board.columns.when}</span><span role="columnheader">{board.columns.model}</span>
            <span role="columnheader">{board.columns.last}</span><span role="columnheader">{board.columns.next}</span><span role="columnheader" />
          </div>
          {rows.length === 0 && (state.triggers.length ? <EmptyState icon={<SearchIcon />} title={t.common.empty.automataFiltered.title} text={t.common.empty.automataFiltered.text} /> : <EmptyState icon={<AutomatonIcon />} title={t.common.empty.automata.title} text={t.common.empty.automata.text} />)}
          {rows.map((each) => (
            <div key={each.id} className="cp-autos__row" role="row" aria-current={shownId === each.id || undefined} data-off={!each.enabled || undefined} onClick={() => pick(each.id)}>
              <span className="cp-autos__icon" role="cell"><TriggerIcon trigger={each} /></span>
              <span className="cp-autos__name" role="cell">
                <button type="button" onClick={(event) => { event.stopPropagation(); pick(each.id); }}>{each.name}</button>
                <small>{each.team ? <TeamName id={each.team} /> : firstLine(each.prompt) || folderName(each.cwd)}</small>
                <span className="cp-autos__when-short">{scheduleLabel(each)}</span>
              </span>
              <span className="cp-autos__when" role="cell">{scheduleLabel(each)}</span>
              <span role="cell"><ModelBadge model={familyOf(each.model)} /></span>
              <span role="cell"><Squares statuses={lastFive(state.runs, each.id, sessions)} /></span>
              <span className="cp-autos__next" role="cell"><NextLabel trigger={each} now={now} paused={paused} /></span>
              <span role="cell" onClick={(event) => event.stopPropagation()}>
                {manages && <Switch checked={each.enabled} label={each.enabled ? words.triggers.pause : words.triggers.resume} onChange={() => toggle(each)} />}
              </span>
            </div>
          ))}
        </div>
        </div>
      </div>
      {side && <aside className="cp-automata-page__side cp-autos__side">{narrow && shown?.kind !== 'detail' && <button type="button" className="cp-autos__back" onClick={back}><BackIcon />{board.detail.back}</button>}{side}</aside>}
    </section>
  );
}

function TeamName({ id }: { id: string }) {
  const name = useSessions((s) => s.teams.teams.find((team) => team.id === id)?.name);
  return <>{name ?? t.automata.triggers.errors.team}</>;
}

function Stat({ icon, label, value, note, tone, bars, onClick }: { icon: ReactNode; label: string; value: string; note: string; tone?: RunTone; bars?: number[]; onClick?: () => void }) {
  const most = bars ? Math.max(1, ...bars) : 1;
  const body = (
    <>
      <span className="cp-autos__stat-label" data-tone={tone}>{icon}{label}</span>
      <span className="cp-autos__stat-value">
        {value}<small>{note}</small>
        {bars && (
          <span className="cp-autos__bars" aria-hidden="true">
            {bars.map((count, index) => (
              // biome-ignore lint/suspicious/noArrayIndexKey: seven fixed days
              <i key={index} data-today={index === bars.length - 1 || undefined} style={{ '--size': count / most } as CSSProperties} />
            ))}
          </span>
        )}
      </span>
    </>
  );
  return onClick ? <button type="button" className="cp-autos__stat" onClick={onClick}>{body}</button> : <div className="cp-autos__stat">{body}</div>;
}

function PausedPill() {
  const words = t.automata.board;
  const sets = useCanSet('automataPaused');
  return (
    <>
      <span className="cp-autos__paused" role="status" title={words.allPaused}><PauseIcon />{words.allPausedShort}</span>
      {sets && <button type="button" className="cp-button" onClick={() => useSessions.getState().setPreferences({ automataPaused: false })}><PowerIcon />{words.resumeAll}</button>}
    </>
  );
}

function PageMenu({ external, onExternal, onRuns }: { external: boolean; onExternal: () => void; onRuns?: () => void }) {
  const { open, setOpen, box, button, menu } = useMenu();
  const paused = useSessions((s) => s.preferences.automataPaused);
  const setsPause = useCanSet('automataPaused'), manages = useCan('saveTrigger');
  const { openSettings, setPreferences } = useSessions.getState();
  const words = t.automata.board;
  const run = (action: () => void) => () => { setOpen(false); action(); };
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
          {onRuns && <button type="button" role="menuitem" onClick={run(onRuns)}><LogsIcon />{words.allRuns}</button>}
          {external && <button type="button" role="menuitem" onClick={run(onExternal)}><AutomatonIcon />{t.automata.tabs.runs}</button>}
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
  if (paused) return <>-</>;
  if (!trigger.enabled) return <span className="cp-autos__chip">{words.filters.paused}</span>;
  if (trigger.kind === 'webhook') return <span className="cp-autos__chip">{words.onCall}</span>;
  const next = nextStart(trigger, now);
  if (!next) return null;
  return <><b>{formatClock(next)}</b> {next - now < 86_400_000 ? words.in(formatDuration(next - now)) : dayLabel(next, now).replace(` ${formatClock(next)}`, '')}</>;
}

function DayTrack({ now, onPick }: { now: number; onPick: (id: string) => void }) {
  const state = useSessions((s) => s.triggers);
  const sessions = useSessions((s) => s.sessions);
  const words = t.automata.board.day;
  const marks = useMemo(() => dayMarks(state.triggers, state.runs, sessions, now), [state.triggers, state.runs, sessions, now]);
  const ticks = useMemo(() => dayTicks(now), [now]);
  const names = new Map(state.triggers.map((each) => [each.id, each.name]));
  const live = marks.some((mark) => mark.tone === 'live');
  const legend = (['ok', 'capped', 'bad', ...(live ? ['live'] as const : []), 'planned'] as const);
  return (
    <div className="cp-autos__day">
      <div className="cp-autos__day-head">
        <span>{words.title}</span><span className="cp-autos__grow" />
        <span className="cp-autos__legend">{legend.map((tone) => <span key={tone}><i data-tone={tone} />{words.legend[tone]}</span>)}</span>
      </div>
      <div className="cp-autos__track">
        <span className="cp-autos__past" />
        <span className="cp-autos__now" title={words.now} />
        {marks.map((mark) => {
          const label = `${names.get(mark.triggerId) ?? ''} · ${mark.status ? t.automata.triggers.outcome[mark.status] : words.legend.planned} · ${dayLabel(mark.at, now)}`;
          return (
            <button
              key={`${mark.triggerId}:${mark.at}:${mark.tone}`} type="button" className="cp-autos__mark" data-tone={mark.tone} aria-label={label} title={label}
              style={{ '--at': mark.left, '--index': mark.index } as CSSProperties} onClick={() => onPick(mark.triggerId)}
            />
          );
        })}
      </div>
      <div className="cp-autos__hours">
        {ticks.filter((tick) => Math.abs(tick.left - 0.5) > 0.05).map((tick) => (
          <span key={tick.at} data-day={tick.hour === 0 || undefined} style={{ '--at': tick.left } as CSSProperties}>{tick.hour === 0 ? t.automata.board.days[new Date(tick.at).getDay()] : words.hour(tick.hour)}</span>
        ))}
        <span data-now style={{ '--at': 0.5 } as CSSProperties}>{formatClock(now)}</span>
      </div>
    </div>
  );
}

function runLine(run: TriggerRun, status: RunStatus) {
  const words = t.automata.triggers;
  return <>{capitalized(words.outcome[status])} <span className="cp-autos__run-source">{words.source[run.source]}</span></>;
}

function TriggerDetail({ trigger, narrow, onBack, onEdit }: { trigger: Trigger; narrow: boolean; onBack: () => void; onEdit: () => void }) {
  const sessions = useSessions((s) => s.sessions);
  const state = useSessions((s) => s.triggers);
  const accounts = useSessions((s) => s.accounts);
  const preferences = useSessions((s) => s.preferences);
  const { saveTrigger, runTrigger, cancelTriggerRun, deleteTrigger, show, openAutomata, send } = useSessions.getState();
  const manages = useCan('saveTrigger'), starts = useCan('runTrigger'), cancels = useCan('cancelTriggerRun');
  const now = useNow(30_000);
  const [all, setAll] = useState(false);
  const [confirmRemove, setConfirmRemove] = useState(false);
  const [copied, setCopied] = useState(false);
  const { open, setOpen, box, button, menu } = useMenu();
  const words = t.automata.triggers, board = t.automata.board, detail = board.detail, fields = words.fields;
  const five = lastFive(state.runs, trigger.id, sessions);
  const next = trigger.enabled && !preferences.automataPaused ? nextStart(trigger, now) : null;
  const runs = allRunsOf(state.runs, trigger.id, all ? Number.MAX_SAFE_INTEGER : 5);
  const total = state.runs.filter((run) => run.triggerId === trigger.id).length;
  const working = allRunsOf(state.runs, trigger.id).flatMap((run) => {
    const session = run.outcome === 'started' ? sessions[run.sessionId ?? ''] : undefined;
    return session && (isWorking(session) || session.state === 'perm') ? [session] : [];
  });
  const busy = working.find((session) => session.state === 'perm') ?? working[0] ?? null;
  const team = useSessions((s) => s.teams.teams.find((each) => each.id === trigger.team));
  const accountId = trigger.account || preferences.automataAccount || preferences.defaultAccount;
  const account = accounts.find((each) => each.id === (accountId || 'main'));
  const caps = [trigger.maxMinutes ? `${trigger.maxMinutes} min` : '', trigger.maxCost ? `${trigger.maxCost} $` : ''].filter(Boolean).join(' · ');
  const bots = state.messengers.filter((bot) => trigger.messengers.includes(bot.id)).map((bot) => bot.name);
  const when = !trigger.enabled ? words.pausedShort : trigger.kind === 'webhook' ? words.byHook : scheduleLabel(trigger);
  const copyHook = () => {
    const base = preferences.hooksAddress ? `${preferences.hooksAddress}/hooks` : state.hookBase;
    void navigator.clipboard.writeText(hookUrl(base, trigger)).then(() => setCopied(true), () => {});
  };
  const pickMenu = (action: () => void) => () => { setOpen(false); action(); };

  return (
    <div className="cp-autos__detail">
      <header className="cp-autos__detail-top">
      <div className="cp-autos__detail-head">
        {narrow && <button type="button" className="cp-icon-button" aria-label={detail.back} title={detail.back} onClick={onBack}><BackIcon /></button>}
        <span className="cp-autos__icon" data-size="large"><TriggerIcon trigger={trigger} /></span>
        <div className="cp-autos__detail-title"><h3>{trigger.name}</h3><p>{when}</p></div>
        {manages && <Switch checked={trigger.enabled} label={trigger.enabled ? words.pause : words.resume} onChange={() => saveTrigger(trigger.id, { ...inputOf(trigger), enabled: !trigger.enabled })} />}
      </div>
      <div className="cp-autos__actions">
        {starts && <button type="button" className="cp-button" data-variant="primary" title={words.runNowHint} disabled={!!busy} onClick={() => runTrigger(trigger.id)}><PlayIcon />{words.runNow}</button>}
        {manages && <button type="button" className="cp-button" onClick={onEdit}><PencilIcon />{detail.edit}</button>}
        <div className="cp-autos__menu" ref={box}>
          <button ref={button} type="button" className="cp-icon-button" data-variant="outlined" aria-label={t.automata.board.more} title={t.automata.board.more} aria-expanded={open} aria-haspopup="menu" onClick={() => { setOpen(!open); setConfirmRemove(false); }}><MoreIcon /></button>
          {open && (
            <div ref={menu} className="cp-detail__menu" popover="manual" role="menu" aria-label={t.automata.board.more}>
              {busy && <button type="button" role="menuitem" disabled={busy.state === 'starting'} onClick={pickMenu(() => send({ t: 'interrupt', sessionId: busy.id }))}><StopIcon />{words.stop}</button>}
              {busy && <button type="button" role="menuitem" onClick={pickMenu(() => { openAutomata(false); show(busy.id); })}><MessageIcon />{words.openSession}</button>}
              {trigger.kind === 'webhook' && <button type="button" role="menuitem" onClick={copyHook}><CopyIcon />{copied ? detail.hookCopied : detail.copyHook}</button>}
              {manages && (busy || trigger.kind === 'webhook') && <hr className="cp-detail__separator" />}
              {manages && (confirmRemove
                ? <button type="button" role="menuitem" data-tone="danger" onClick={pickMenu(() => deleteTrigger(trigger.id))}><RemoveIcon />{words.confirmRemove}</button>
                : <button type="button" role="menuitem" data-tone="danger" onClick={() => setConfirmRemove(true)}><RemoveIcon />{words.remove}</button>)}
            </div>
          )}
        </div>
      </div>
      </header>
      {busy && (
        <p className="cp-autos__busy" data-state={busy.state === 'perm' ? 'perm' : 'busy'}>
          <span className="cp-automata__dot" aria-hidden="true" />
          {busy.state === 'perm' ? words.asking(busy.name) : working.length > 1 ? words.workingMany(working.length) : words.working(busy.name)}
        </p>
      )}
      <div className="cp-autos__detail-body">
        <div className="cp-autos__tiles">
          <div className="cp-autos__tile">
            <span>{board.stats.next}</span>
            <b>{next ? <>{formatClock(next)} <small>{dayLabel(next, now).replace(` ${formatClock(next)}`, '')}</small></> : <small>{when}</small>}</b>
          </div>
          <div className="cp-autos__tile">
            <span>{board.columns.last}</span>
            <b><Squares statuses={five} />{five.some(Boolean) && <small>{detail.okCount(five.filter((status) => status && toneOf(status) === 'ok').length, five.filter(Boolean).length)}</small>}</b>
          </div>
        </div>
        <h4 className="cp-autos__section">{detail.what}</h4>
        {trigger.team && <p className="cp-autos__pipeline">{detail.pipeline}: <b>{team?.name ?? words.errors.team}</b></p>}
        <pre className="cp-autos__prompt">{trigger.prompt}</pre>
        <h4 className="cp-autos__section">{detail.settings}</h4>
        <dl className="cp-autos__facts">
          <div><dt>{fields.model}</dt><dd><ModelBadge model={familyOf(trigger.model)} /></dd></div>
          {trigger.effort && <div><dt>{detail.effort}</dt><dd>{trigger.effort}</dd></div>}
          {accounts.length > 1 && <div><dt>{t.common.accounts.session}</dt><dd>{account ? accountName(account) : fields.accountDefault}</dd></div>}
          {!trigger.team && <div><dt>{detail.folder}</dt><dd className="cp-autos__mono">{homeRelative(trigger.cwd)}</dd></div>}
          {trigger.role && <div><dt>{detail.role}</dt><dd>{trigger.role}</dd></div>}
          <div><dt>{detail.cap}</dt><dd>{caps || detail.noCap}</dd></div>
          <div><dt>{detail.notify}</dt><dd>{bots.length ? `${bots.join(', ')}, ${detail.notifyIssue}${trigger.notifyDone ? ` ${detail.notifyDone}` : ''}` : detail.notifyNone}</dd></div>
          {!trigger.team && <div><dt>{detail.tools}</dt><dd title={trigger.allowedTools.join('\n') || undefined}>{detail.toolsCount(trigger.allowedTools.length)}</dd></div>}
        </dl>
        <h4 className="cp-autos__section">
          {detail.runs}
          {total > 5 && <button type="button" className="cp-link" onClick={() => setAll(!all)}>{all ? detail.seeLess : detail.seeAll}</button>}
        </h4>
        {runs.length ? (
          <ul className="cp-autos__runs">
            {runs.map((run) => {
              const status = runStatus(run, sessions[run.sessionId ?? '']);
              const tone = toneOf(status);
              const session = run.sessionId ? sessions[run.sessionId] : undefined;
              return (
                <li key={run.id} data-tone={tone}>
                  <ToneIcon tone={tone} />
                  <span className="cp-autos__run-text" title={run.error}>{runLine(run, status)}{status === 'seat' && run.places ? ` (${run.places}/${run.places})` : ''}</span>
                  <span className="cp-autos__run-when">{shortDate(run.at, now)}</span>
                  {cancels && run.outcome === 'queued' && <button type="button" className="cp-button" data-size="small" onClick={() => cancelTriggerRun(run.id)}>{words.cancelQueued}</button>}
                  {session && <button type="button" className="cp-icon-button" aria-label={`${session.name} · ${words.openSession}`} title={`${session.name} · ${words.openSession}`} onClick={() => { openAutomata(false); show(session.id); }}><MessageIcon /></button>}
                </li>
              );
            })}
          </ul>
        ) : <p className="cp-autos__muted">{words.noRuns}</p>}
        <p className="cp-autos__muted">{words.busyRule(trigger.kind === 'webhook')}</p>
      </div>
    </div>
  );
}

function AllRuns({ external, onPick, onExternal, close }: { external: boolean; onPick: (id: string) => void; onExternal: () => void; close: () => void }) {
  const state = useSessions((s) => s.triggers);
  const sessions = useSessions((s) => s.sessions);
  const now = useNow(30_000);
  const words = t.automata.board;
  const names = new Map(state.triggers.map((each) => [each.id, each.name]));
  return (
    <div className="cp-autos__detail">
      <header className="cp-autos__detail-head">
        <span className="cp-autos__icon" data-size="large"><LogsIcon /></span>
        <div className="cp-autos__detail-title"><h3>{words.allRuns}</h3><p>{words.allRunsIntro}</p></div>
        <button type="button" className="cp-icon-button" aria-label={words.close} title={words.close} onClick={close}><CloseIcon /></button>
      </header>
      <div className="cp-autos__detail-body">
        {external && <button type="button" className="cp-button" onClick={onExternal}><AutomatonIcon />{t.automata.tabs.runs}</button>}
        {state.runs.length ? (
          <ul className="cp-autos__runs" data-all>
            {state.runs.map((run) => {
              const status = runStatus(run, sessions[run.sessionId ?? '']);
              const tone = toneOf(status);
              return (
                <li key={run.id} data-tone={tone}>
                  <ToneIcon tone={tone} />
                  <button type="button" className="cp-autos__run-text" title={run.error} onClick={() => onPick(run.triggerId)}><b>{names.get(run.triggerId) ?? run.triggerId}</b>{runLine(run, status)}</button>
                  <span className="cp-autos__run-when">{shortDate(run.at, now)}</span>
                </li>
              );
            })}
          </ul>
        ) : <p className="cp-autos__muted">{t.automata.triggers.noRuns}</p>}
      </div>
    </div>
  );
}
