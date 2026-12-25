import { useCallback, useEffect, useId, useLayoutEffect, useRef, useState, type DragEvent, type ReactNode, type RefObject } from 'react';
import type { SessionInfo } from '../../shared/protocol.ts';
import { sessionOfSimulator } from '../../shared/simulator.ts';
import { type AppLog, type FoundApp, type InstalledApp, launchProgress, launchSteps, reloadsCode, type SimulatorApp, type SimulatorAppAction } from '../../shared/simulator-app.ts';
import { Tooltip } from '../design/Tooltip.tsx';
import { t } from '../i18n/index.ts';
import { clockTime } from '../lib/format.ts';
import { useNow } from '../lib/useNow.ts';
import { type Dropped, filesOf, isAppType, type LogFilter, mayHoldApp, roundLeft, shownLogs, troubleOf } from '../state/simulator-app.ts';
import { useFiles } from '../state/files.ts';
import { useSessions } from '../state/sessions.ts';
import { FibreLine } from './Fibre.tsx';
import { AlertIcon, BackIcon, CheckIcon, ChevronDownIcon, CleanIcon, CloseIcon, DownloadIcon, LogsIcon, PauseIcon, PlayIcon, PlusIcon, RefreshIcon, RemoveIcon, SearchIcon, SendUpIcon, SquareStopIcon, StartingIcon, TidyIcon } from './Icons.tsx';
import { EmptyState } from './PrefsRow.tsx';
import { Segmented } from './Segmented.tsx';
import { ListSkeleton } from './Skeleton.tsx';
import { Switch } from './Switch.tsx';
import { useCan } from './useCan.ts';
import { useDismiss } from './useDismiss.ts';
import { useMenuBelow } from './useMenuBelow.ts';

const NO_LOGS: readonly AppLog[] = [];
const FILTERS = ['all', 'warn', 'error'] as const;
/** How many files of a dropped app leave at once. */
const SENT_AT_ONCE = 6;
const BOTTOM_PX = 24;

export const useAppAct = (sessionId: string) => {
  const send = useSessions((s) => s.send);
  return useCallback((action: SimulatorAppAction) => send({ t: 'simulatorApp', sessionId, action }), [send, sessionId]);
};

export const chosenApp = (app: SimulatorApp | undefined): FoundApp | undefined => app?.apps.find((each) => each.id === app.chosen);

/** The app of the session's folder, looked for each time its simulator's tab opens; undefined where it may not be launched. */
export function useApp(session: SessionInfo): SimulatorApp | undefined {
  const drives = useCan('simulatorApp');
  const live = useSessions((s) => s.connection === 'live');
  const act = useAppAct(session.id);
  const looks = drives && live && !session.untrusted && !session.resting && session.state !== 'closed';
  useEffect(() => {
    if (!looks) return;
    act({ kind: 'look' });
    act({ kind: 'readLog' });
  }, [looks, act]);
  const app = useSessions((s) => s.simulatorApps[session.id]);
  return drives ? app : undefined;
}

const logButton = (sessionId: string) => `simulator-log-${sessionId}`;
const statusButton = (sessionId: string) => `simulator-status-${sessionId}`;
export const focusOn = (id: string) => requestAnimationFrame(() => document.getElementById(id)?.focus());

/** Keeps the keyboard in `box` when the button in focus gives way to another as `what` changes. */
export function useKeptFocus(box: RefObject<HTMLElement | null>, what: string) {
  const held = useRef(false);
  useEffect(() => {
    const element = box.current;
    if (!element) return;
    const enter = () => { held.current = true; };
    const leave = (event: FocusEvent) => { if (event.relatedTarget) held.current = false; };
    element.addEventListener('focusin', enter);
    element.addEventListener('focusout', leave);
    return () => { element.removeEventListener('focusin', enter); element.removeEventListener('focusout', leave); };
  }, [box]);
  useLayoutEffect(() => { if (held.current && document.activeElement === document.body) box.current?.querySelector('button')?.focus(); }, [box, what]);
}

export function Tool({ id, className = '', label, icon, on, danger, disabled, autoFocus, onClick }: { id?: string; className?: string; label: string; icon: ReactNode; on?: boolean; danger?: boolean; disabled?: boolean; autoFocus?: boolean; onClick: () => void }) {
  return <Tooltip text={label}><button type="button" id={id} autoFocus={autoFocus} data-tone={danger ? 'danger' : undefined} className={`cp-icon-button ${className}`.trim()} data-size="small" aria-label={label} aria-pressed={on} disabled={disabled} onClick={onClick}>{icon}</button></Tooltip>;
}

/** The bar of the app: which one, what it is doing, and its buttons. */
export function AppBar({ session, app, logOpen, onLog, onApps, trouble }: {
  session: SessionInfo; app: SimulatorApp; logOpen: boolean; onLog: () => void; onApps?: () => void; trouble: { shown: boolean; toggle: () => void };
}) {
  const words = t.session.simulator.app;
  const act = useAppAct(session.id);
  const { phase } = app;
  const android = useSessions((s) => !!s.simulators[session.id]?.platform);
  const reloads = !app.outdated && reloadsCode(chosenApp(app), app.configuration);
  const tools = useRef<HTMLDivElement>(null);
  useKeptFocus(tools, phase);
  return (
    <header className="cp-panel-view__head cp-browser__bar cp-sim__app">
      <span className="cp-sr-only" role="status">{phase === 'launching' ? words.steps[app.step ?? 'device'] : phase === 'failed' ? words.failedTitle[app.failure ?? 'tool'] : phase === 'idle' ? `${words.phases.idle} · ${words.mayRun}` : words.phases[phase]}</span>
      {phase === 'launching' && <LaunchBar app={app} />}
      <AppMenu session={session} app={app} />
      <AppStatus id={statusButton(session.id)} app={app} android={android} trouble={trouble} />
      <div ref={tools} className="cp-sim__tools">
        {phase === 'launching' ? <Tooltip key="stop" text={words.hints.stop}><button type="button" className="cp-button" onClick={() => act({ kind: 'stop' })}><SquareStopIcon /><span>{words.stop}</span></button></Tooltip>
          : phase === 'running' ? (
            <>
              <Tooltip key="reload" text={reloads ? words.hints.reload : words.hints.again}><button type="button" className="cp-button" onClick={() => act({ kind: 'reload' })}><RefreshIcon /><span>{reloads ? words.reload : words.again}</span></button></Tooltip>
              <Tool label={words.stopApp} icon={<SquareStopIcon />} onClick={() => act({ kind: 'stop' })} />
            </>
          )
          : phase === 'crashed' || phase === 'failed' ? <Tooltip key="again" text={words.hints.again}><button type="button" className="cp-button" onClick={() => act({ kind: 'launch' })}><RefreshIcon /><span>{words.again}</span></button></Tooltip>
          : <Tooltip key="launch" text={words.hints.launch}><button type="button" className="cp-button" data-variant="primary" onClick={() => act({ kind: 'launch' })}><PlayIcon /><span>{words.launchShort}</span></button></Tooltip>}
        <span className="cp-sim__rule" aria-hidden="true" />
        {onApps && <Tool label={words.apps} icon={<TidyIcon />} onClick={onApps} />}
        <Tool id={logButton(session.id)} label={logOpen ? words.closeLog : words.openLog} icon={<LogsIcon />} on={logOpen} onClick={onLog} />
      </div>
    </header>
  );
}

function AppStatus({ id, app, android, trouble }: { id: string; app: SimulatorApp; android: boolean; trouble: { shown: boolean; toggle: () => void } }) {
  const words = t.session.simulator.app;
  if (app.phase === 'launching') return <Launching app={app} android={android} />;
  if (app.phase === 'failed' || app.phase === 'crashed') {
    const label = app.phase === 'crashed' ? words.phases.crashed : app.errors.length ? words.errors(app.errors.length) : words.failed;
    return (
      <Tooltip text={trouble.shown ? words.hideErrors : words.showErrors}><button id={id} type="button" className="cp-sim__status" data-trouble="" aria-expanded={trouble.shown} onClick={trouble.toggle}>
        <AlertIcon /><strong>{label}</strong>{app.phase === 'failed' && <span>{words.after(words.elapsed(Math.round(app.took / 1000)))}</span>}
      </button></Tooltip>
    );
  }
  const status = <span className="cp-sim__status" data-on={app.phase === 'running'}><span className="cp-sim__led" /><span>{words.phases[app.phase]}</span>{app.phase === 'idle' && <span className="cp-sim__may-run">· {words.mayRun}</span>}</span>;
  return app.phase === 'running' ? status : <Tooltip text={words.onlyFromHere}>{status}</Tooltip>;
}

/** The step under way and the time left, from a past launch like it; else the time spent and what is compiled so far. */
function Launching({ app, android }: { app: SimulatorApp; android: boolean }) {
  const words = t.session.simulator.app;
  const { elapsed, left, late } = launchProgress(app, useNow(1000));
  const step = app.step ?? 'device', steps = launchSteps(chosenApp(app), app.configuration, android);
  const time = (ms: number) => words.elapsed(Math.round(ms / 1000));
  const about = left === null ? null : words.about(roundLeft(left));
  const built = app.built ? words.built(app.built, android) : '';
  const details = [
    words.stepOf(words.steps[step], steps.indexOf(step) + 1, steps.length),
    app.usual ? words.usually(time(elapsed), time(app.usual.ms), late) : words.noEstimate(time(elapsed)),
    built, app.file && words.compiling(app.file),
  ].filter(Boolean).join(' · ');
  return (
    <Tooltip text={details}>
      <span className="cp-sim__status">
        <StartingIcon />
        <strong>{words.shortSteps[step]}</strong>
        <span className="cp-sim__time">{about === null ? words.since(time(elapsed)) : <><span className="cp-sim__left">{words.left(about)}</span><span className="cp-sim__left-short">{about}</span></>}</span>
        {left === null && step === 'compile' && built && <span className="cp-sim__built">{built}</span>}
      </span>
    </Tooltip>
  );
}

/** Along the bottom of the bar: how far the launch is, the fibre running in what is done; across the whole bar while no past launch tells. */
function LaunchBar({ app }: { app: SimulatorApp }) {
  const { share } = launchProgress(app, useNow(1000));
  if (share === null) return <FibreLine />;
  return <span className="cp-sim__progress" role="progressbar" aria-label={t.session.simulator.app.progress} aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(share * 100)}><span style={{ transform: `scaleX(${share})` }}><FibreLine /></span></span>;
}

/** Which app of the folder is launched, how, and whether it is again once the session changed it. */
function AppMenu({ session, app }: { session: SessionInfo; app: SimulatorApp }) {
  const words = t.session.simulator.app;
  const act = useAppAct(session.id);
  const [open, setOpen] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  const button = useRef<HTMLButtonElement>(null);
  const menu = useRef<HTMLDivElement>(null);
  const titles = useId();
  const close = useCallback(() => {
    if (menu.current?.contains(document.activeElement)) button.current?.focus();
    setOpen(false);
  }, []);
  useDismiss(open, box, close);
  useMenuBelow(open, button, menu, 'start');
  const chosen = chosenApp(app);
  const versions = [
    { key: 'Debug' as const, note: chosen?.kind === 'xcode' || chosen?.kind === 'gradle' ? words.debugXcode : words.debug },
    { key: 'Release' as const, note: words.release },
  ];
  return (
    <div ref={box} className="cp-sim__chooser">
      <Tooltip text={words.options}><button ref={button} type="button" className="cp-sim__picked" aria-haspopup="dialog" aria-expanded={open} disabled={app.phase === 'launching'} onClick={() => setOpen((shown) => !shown)}>
        <strong>{chosen?.name}</strong><ChevronDownIcon />
      </button></Tooltip>
      {open && (
        <div ref={menu} className="cp-detail__menu cp-sim__menu" popover="manual" role="dialog" aria-label={words.options}>
          <h3 id={`${titles}-app`}>{words.toLaunch}</h3>
          <div role="radiogroup" aria-labelledby={`${titles}-app`}>
            {app.apps.map((each) => (
              <button key={each.id} type="button" role="radio" aria-checked={each.id === app.chosen} onClick={() => act({ kind: 'choose', app: each.id })}>
                {each.id === app.chosen ? <CheckIcon /> : <span className="cp-sim__unchecked" />}<span title={each.id}>{each.name}</span><small>{words.kinds[each.kind]}</small>
              </button>
            ))}
          </div>
          <h3 id={`${titles}-version`}>{words.version}</h3>
          <div role="radiogroup" aria-labelledby={`${titles}-version`}>
            {versions.map(({ key, note }) => (
              <button key={key} type="button" role="radio" aria-checked={key === app.configuration} onClick={() => act({ kind: 'choose', configuration: key })}>
                {key === app.configuration ? <CheckIcon /> : <span className="cp-sim__unchecked" />}<span>{key}</span><small>{note}</small>
              </button>
            ))}
          </div>
          <div className="cp-sim__option">
            <p>{words.relaunch}<small>{words.relaunchHint}</small></p>
            <Switch checked={app.relaunch} label={words.relaunch} onChange={(relaunch) => act({ kind: 'choose', relaunch })} />
          </div>
          {app.metro === 'theirs' && <p className="cp-sim__hint">{words.theirMetro}</p>}
        </div>
      )}
    </div>
  );
}

/** Why the app does not run: the compiler's errors, or what the step printed, and the session asked to fix it. */
export function AppTrouble({ session, app, onClose, onAsk, onFiles }: { session: SessionInfo; app: SimulatorApp; onClose: () => void; /** shows the session's files, where the page has them */ onFiles?: () => void; onAsk?: (text: string) => void }) {
  const words = t.session.simulator.app;
  const logs = useSessions((s) => s.simulatorLogs[session.id]) ?? NO_LOGS;
  const [whole, setWhole] = useState(false);
  const crashed = app.phase === 'crashed';
  const title = crashed ? words.crashedTitle : words.failedTitle[app.failure ?? 'tool'];
  const text = crashed ? words.crashedText : app.failure === 'modules' ? words.modulesText : '';
  const output = app.failure === 'modules' ? '' : app.output.trim();
  const listed = app.errors.length > 0;
  const browses = useCan('listFolder');
  const toast = useSessions((s) => s.toast);
  const openFile = (file: string, line: number) => {
    if (useFiles.getState().openAt(session.id, file, Math.max(1, line))) onFiles?.();
    else toast('error', words.unsavedFirst);
  };
  const name = chosenApp(app)?.name ?? '';
  const ask = () => onAsk?.(crashed ? words.askCrashed(name, troubleOf(app, logs)) : words.askFailed(name, title, app.failure === 'modules' ? '' : troubleOf(app, logs)));
  return (
    <section className="cp-sim__sheet" aria-label={title}>
      <header><h3>{title}</h3><Tool label={words.hideErrors} icon={<CloseIcon />} onClick={() => { onClose(); focusOn(statusButton(session.id)); }} /></header>
      <div className="cp-sim__troubles">
        {text && <p>{text}</p>}
        {listed && !whole && (
          <ul>
            {app.errors.map((error) => (
              <li key={`${error.file}:${error.line}:${error.message}`}>
                {error.file && (error.file.startsWith('/') || !browses || !onFiles ? <code>{error.file}{error.line > 0 && `:${error.line}`}</code> : <button type="button" title={words.openFile} onClick={() => openFile(error.file, error.line)}><code>{error.file}{error.line > 0 && `:${error.line}`}</code></button>)}
                <p>{error.message}</p>
                {error.code && <pre>{error.code}</pre>}
              </li>
            ))}
          </ul>
        )}
        {output && (whole || !listed) && <pre>{output}</pre>}
      </div>
      <footer>
        {onAsk && <button type="button" className="cp-button" data-variant="primary" onClick={ask}><SendUpIcon />{words.fix}</button>}
        {listed && output && <button type="button" className="cp-button" aria-expanded={whole} onClick={() => setWhole((shown) => !shown)}>{whole ? words.hideOutput : words.output}</button>}
      </footer>
    </section>
  );
}

/** What the app writes, followed as it comes: held where it is while the user reads higher up, or once frozen. */
export function AppLogView({ session, app, onClose, onAsk }: { session: SessionInfo; app: SimulatorApp; onClose: () => void; onAsk?: (text: string) => void }) {
  const words = t.session.simulator.app;
  const act = useAppAct(session.id);
  const logs = useSessions((s) => s.simulatorLogs[session.id]) ?? NO_LOGS;
  const [filter, setFilter] = useState<LogFilter>('all');
  const [query, setQuery] = useState<string | null>(null);
  const [frozen, setFrozen] = useState<readonly AppLog[] | null>(null);
  const list = useRef<HTMLUListElement>(null);
  const atEnd = useRef(true);
  const all = frozen ?? logs;
  const shown = shownLogs(all, filter, query ?? '');
  const last = shown.at(-1)?.n;
  useLayoutEffect(() => { if (list.current && atEnd.current) list.current.scrollTop = list.current.scrollHeight; }, [last, filter, query]);
  const counts = { all: 0, warn: app.warned, error: app.failed };
  return (
    <section className="cp-sim__log" aria-label={words.log}>
      <header>
        <h3>{words.log}</h3>
        <Segmented label={words.log} className="cp-sim__levels" value={filter} onChange={setFilter} items={FILTERS.map((key) => ({ key, label: <>{words.logFilters[key]}{counts[key] > 0 && <small>{counts[key]}</small>}</> }))} />
        <div className="cp-sim__tools">
          <Tool label={words.searchLog} icon={<SearchIcon />} on={query !== null} onClick={() => setQuery((typed) => (typed === null ? '' : null))} />
          <Tool label={frozen ? words.follow : words.freeze} icon={frozen ? <PlayIcon /> : <PauseIcon />} on={!!frozen} onClick={() => { atEnd.current = true; setFrozen((held) => (held ? null : logs)); }} />
          <Tool label={words.clearLog} icon={<CleanIcon />} onClick={() => { setFrozen(null); act({ kind: 'clearLog' }); }} />
          <Tool label={words.closeLog} icon={<CloseIcon />} onClick={() => { onClose(); focusOn(logButton(session.id)); }} />
        </div>
      </header>
      {query !== null && (
        <label className="cp-sim__find">
          <SearchIcon />
          <input
            type="search" autoFocus value={query} aria-label={words.searchLog} placeholder={words.searchLog} onChange={(event) => setQuery(event.target.value)}
            onKeyDown={(event) => { if (event.key === 'Escape') { event.stopPropagation(); setQuery(null); } }}
          />
        </label>
      )}
      {shown.length ? (
        <ul ref={list} tabIndex={0} aria-label={words.log} onScroll={(event) => { const { scrollHeight, scrollTop, clientHeight } = event.currentTarget; atEnd.current = scrollHeight - scrollTop - clientHeight < BOTTOM_PX; }}>
          {shown.map((entry) => (
            <li key={entry.n} data-level={entry.level}>
              <time>{clockTime(new Date(entry.at))}:{String(new Date(entry.at).getSeconds()).padStart(2, '0')}</time><span>{words.logLevels[entry.level]}</span><p>{entry.text}</p>
            </li>
          ))}
        </ul>
      ) : <div className="cp-sim__nolog">{all.length ? <EmptyState icon={<SearchIcon />} title={words.noLogMatch} text={words.noLogMatchText} /> : <EmptyState icon={<LogsIcon />} title={words.emptyLog} text={words.emptyLogText} />}</div>}
      {app.failed > 0 && onAsk && (
        <footer>
          <span>{words.sinceLaunch(app.failed)}</span>
          <button type="button" className="cp-button" onClick={() => onAsk(words.askLog(chosenApp(app)?.name ?? '', troubleOf({ phase: 'running', errors: [], output: '' }, logs)))}><SendUpIcon />{words.askSession}</button>
        </footer>
      )}
    </section>
  );
}

/** The apps on the device: opened, closed, removed, and one built elsewhere installed. */
export function InstalledApps({ session, onBack }: { session: SessionInfo; onBack: () => void }) {
  const words = t.session.simulator.app;
  const act = useAppAct(session.id);
  const live = useSessions((s) => s.connection === 'live');
  const apps = useSessions((s) => s.installedApps[session.id]);
  const phase = useSessions((s) => s.simulatorApps[sessionOfSimulator(session.id)]?.phase);
  useEffect(() => { if (live && phase !== 'launching') act({ kind: 'installed' }); }, [live, phase, act]);
  const android = useSessions((s) => !!s.simulators[session.id]?.platform);
  const hint = android ? words.installHintAndroid : words.installHint;
  const own = apps?.filter((app) => app.own) ?? [], ios = apps?.filter((app) => !app.own) ?? [];
  return (
    <>
      <header className="cp-panel-view__head cp-browser__bar cp-sim__app">
        <Tool autoFocus label={words.backToScreen} icon={<BackIcon />} onClick={onBack} />
        <h3>{words.apps}</h3>
        {!android && <div className="cp-sim__tools"><button type="button" className="cp-button" onClick={() => act({ kind: 'pick' })}><PlusIcon />{words.install}</button></div>}
      </header>
      {!apps ? <div className="cp-sim__devices"><ListSkeleton label={words.apps} /></div> : (
        <div className="cp-sim__devices cp-sim__installed">
          <section aria-label={words.yours}>
            <h3>{words.yours}</h3>
            {own.length ? <ul>{own.map((app) => <Installed key={app.bundleId} app={app} act={act} />)}</ul> : <EmptyState icon={<TidyIcon />} title={words.noneYours} text={hint} />}
          </section>
          <section aria-label={words.ios}><h3>{words.ios}</h3><ul>{ios.map((app) => <Installed key={app.bundleId} app={app} act={act} />)}</ul></section>
        </div>
      )}
      <p className="cp-sim__hint">{hint}</p>
    </>
  );
}

function Installed({ app, act }: { app: InstalledApp; act: (action: SimulatorAppAction) => void }) {
  const words = t.session.simulator.app;
  const [asking, setAsking] = useState(false);
  const row = useRef<HTMLLIElement>(null);
  useKeptFocus(row, String(asking));
  const { bundleId, name } = app;
  return (
    <li ref={row}>
      <span className="cp-sim__entry"><strong>{name}{app.running && <small>{words.opened}</small>}</strong><code title={bundleId}>{bundleId}{app.version && ` · ${app.version}`}</code></span>
      {asking ? (
        <>
          <button type="button" className="cp-button" data-size="small" autoFocus onClick={() => setAsking(false)}>{words.keep}</button>
          <button type="button" className="cp-button" data-size="small" data-variant="danger" aria-label={words.uninstall(name)} onClick={() => { setAsking(false); act({ kind: 'uninstall', bundleId }); }}>{words.confirmUninstall}</button>
        </>
      ) : (
        <>
          {app.running
            ? <button type="button" className="cp-button" data-size="small" aria-label={words.closeNamed(name)} onClick={() => act({ kind: 'close', bundleId })}>{words.close}</button>
            : <button type="button" className="cp-button" data-size="small" aria-label={words.openNamed(name)} onClick={() => act({ kind: 'open', bundleId })}>{words.open}</button>}
          {app.own && <Tool label={words.uninstall(name)} icon={<RemoveIcon />} danger onClick={() => setAsking(true)} />}
        </>
      )}
    </li>
  );
}

/** The device's screen, where an app (.app, .apk) dropped is installed; a picture dropped there still goes to the message. */
export function AppDrop({ session, device, on, children }: { session: SessionInfo; device: string; on: boolean; children: ReactNode }) {
  const words = t.session.simulator.app;
  const act = useAppAct(session.id);
  const toast = useSessions((s) => s.toast);
  const android = useSessions((s) => !!s.simulators[session.id]?.platform);
  const [over, setOver] = useState(false);
  const [sending, setSending] = useState('');
  const depth = useRef(0);
  const leave = () => { depth.current = 0; setOver(false); };
  const held = (event: DragEvent) => {
    if (!on || !mayHoldApp(event.dataTransfer.items)) return false;
    event.preventDefault();
    event.stopPropagation();
    return true;
  };
  const install = async (entry: Dropped | null) => {
    if (!entry || entry.isDirectory === android || !entry.name.endsWith(android ? '.apk' : '.app')) { toast('error', android ? words.notApk : words.notApp); return; }
    setSending(entry.name);
    try {
      act({ kind: 'install', upload: await sendApp(entry) });
    } catch {
      toast('error', words.dropFailed);
    } finally {
      setSending('');
    }
  };
  return (
    <div
      className="cp-sim__drop"
      onDragEnter={(event) => { if (held(event)) { depth.current++; setOver(true); } }}
      onDragOver={(event) => { if (held(event)) event.dataTransfer.dropEffect = 'copy'; }}
      onDragLeave={(event) => { if (held(event) && --depth.current <= 0) leave(); }}
      onDrop={(event) => {
        if (!held(event)) return;
        leave();
        const item = [...event.dataTransfer.items].find((each) => each.kind === 'file' && isAppType(each.type));
        void install(item?.webkitGetAsEntry() ?? null);
      }}
    >
      {children}
      {(over || sending) && (
        <div className="cp-sim__dropzone" role="status">
          <span className="cp-empty__icon">{sending ? <StartingIcon /> : <DownloadIcon />}</span>
          <strong>{sending ? words.installing(sending) : words.dropTitle(device)}</strong>
          {!sending && <p>{android ? words.dropTextAndroid : words.dropText}</p>}
        </div>
      )}
    </div>
  );
}

/** Sends every file of a dropped app to the server (POST /simulator-app); the id they are kept under. */
async function sendApp(entry: Dropped): Promise<string> {
  const upload = crypto.randomUUID();
  const files = await filesOf(entry);
  const next = async (): Promise<void> => {
    const file = files.pop();
    if (!file) return;
    const answer = await fetch(`/simulator-app?${new URLSearchParams({ upload, name: file.path })}`, { method: 'POST', body: file.file, credentials: 'same-origin' });
    if (!answer.ok) throw new Error(String(answer.status));
    return next();
  };
  await Promise.all(Array.from({ length: SENT_AT_ONCE }, next));
  return upload;
}
