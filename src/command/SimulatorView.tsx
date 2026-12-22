import { useEffect, useRef, useState, type CSSProperties, type KeyboardEvent, type PointerEvent, type ReactNode } from 'react';
import type { SessionInfo } from '../../shared/protocol.ts';
import type { SimulatorApp } from '../../shared/simulator-app.ts';
import { type ScreenElement, SIMULATOR_LANE, type SimulatorAction, type SimulatorDevice, type SimulatorInput, type SimulatorState } from '../../shared/simulator.ts';
import { darkEnoughForWhite, tagColor } from '../design/tag-colors.ts';
import { t } from '../i18n/index.ts';
import { playLive, playsLive } from '../lib/live-video.ts';
import { displayName } from '../state/queue.ts';
import { outKey } from '../state/out.ts';
import { useSessions } from '../state/sessions.ts';
import { deviceGroups, keyInput, proposedDevice, screenFraction } from '../state/simulator.ts';
import { BackIcon, CaptureIcon, CheckIcon, ChevronDownIcon, CopyIcon, CursorIcon, DeskIcon, DownloadIcon, ElementsIcon, FailedIcon, FilmIcon, GlobeIcon, HomeIcon, PhoneIcon, PipIcon, PlayIcon, PopOutIcon, PowerIcon, RefreshIcon, RotateDeviceIcon, SearchIcon, StartingIcon, TabletIcon, TuneIcon } from './Icons.tsx';
import { EmptyState } from './PrefsRow.tsx';
import { AppBar, AppDrop, AppLogView, AppTrouble, chosenApp, focusOn, InstalledApps, useApp, useAppAct } from './SimulatorApp.tsx';
import { ElementList, ElementMarks, elementsButton, filmButton, FilmCard, Filming, FilmPlayer, playButton, useElements } from './SimulatorEyes.tsx';
import { MoreButtons, NotificationForm, SettingsPanel } from './SimulatorSettings.tsx';
import { ListSkeleton } from './Skeleton.tsx';
import { useCan } from './useCan.ts';

const settingsButton = (sessionId: string) => `simulator-settings-${sessionId}`;
const XCODE = 'https://apps.apple.com/app/xcode/id497799835';
const MOVE_EVERY_MS = 16;

/**
 * The session's iOS simulator beside its thread: what is missing to run one, a device to pick, its start, then its
 * screen live, which the user touches as the agent does. The app of the folder is launched on it, its log under the
 * screen. `onCapture`: takes a picture of it to the next message; `onAsk`: writes in the message field, without sending.
 */
export function SimulatorView({ session, onCapture, onAsk }: { session: SessionInfo; onCapture?: (picture: File) => void; onAsk?: (text: string) => void }) {
  const support = useSessions((s) => s.simulatorSupport);
  const simulator = useSessions((s) => s.simulators[session.id]);
  const elsewhere = useElsewhere(session.id);
  const [picking, setPicking] = useState(false);
  const [panel, setPanel] = useState<'screen' | 'apps' | 'settings'>('screen');
  const [sheet, setSheet] = useState<'log' | 'elements' | 'notify' | null>(null);
  const [playing, setPlaying] = useState(false);
  const [closed, setClosed] = useState(0);
  const words = t.session.simulator;
  const act = useAct(session.id);
  const drives = useCan('simulator');
  const app = useApp(session);
  const shownApp = chosenApp(app) ? app : undefined;
  const live = simulator?.phase === 'live';
  const troubled = !!shownApp && (shownApp.phase === 'failed' || shownApp.phase === 'crashed');
  const trouble = { shown: troubled && closed !== shownApp.since, toggle: () => setClosed((since) => (since === shownApp?.since ? 0 : shownApp?.since ?? 0)) };
  const covered = trouble.shown && sheet !== 'notify' && sheet !== 'elements';
  const showTrouble = () => {
    if (covered || !trouble.shown) trouble.toggle();
    if (sheet !== 'log') setSheet(null);
  };
  const toggleSheet = (next: 'log' | 'elements') => {
    if (covered) trouble.toggle();
    setSheet(sheet === next && !covered ? null : next);
  };
  const elements = useElements(session.id, sheet === 'elements' && !!live && panel === 'screen', simulator);
  const [marked, setMarked] = useState<number | null>(null);
  const video = simulator?.video?.id;
  useEffect(() => { if (!video) setPlaying(false); }, [video]);
  useEffect(() => { if (troubled) setSheet((open) => (open === 'log' ? open : null)); }, [troubled]);
  useEffect(() => { if (!live) { setPanel('screen'); setSheet((open) => (open === 'log' ? open : null)); } }, [live]);
  useEffect(() => { if (simulator?.phase !== 'failed') setPicking(false); }, [simulator?.udid, simulator?.phase]);
  const pick = (device: SimulatorDevice, kind: 'start' | 'copy') => {
    setPicking(false);
    if (kind === 'copy' || device.sessionId !== session.id) act({ kind, udid: device.udid });
  };
  return (
    <section className="cp-panel-view cp-browser cp-sim" aria-label={words.label}>
      {support !== 'ready' && drives ? <Missing sessionId={session.id} support={support} />
        : picking ? <DevicePicker session={session} onPick={pick} onBack={() => setPicking(false)} />
        : !simulator ? <NoSimulator session={session} app={shownApp} onStart={(device) => pick(device, 'start')} onChoose={() => setPicking(true)} />
        : (
          <>
            <SimulatorBar session={session} simulator={simulator} onChoose={() => setPicking(true)} onCapture={onCapture} settings={{ shown: panel === 'settings', toggle: () => setPanel(panel === 'settings' ? 'screen' : 'settings') }} elements={elsewhere ? undefined : { shown: sheet === 'elements' && panel === 'screen', toggle: () => { if (panel === 'screen') toggleSheet('elements'); else { setPanel('screen'); setSheet('elements'); } } }} />
            {panel === 'apps' && live ? <InstalledApps session={session} onBack={() => setPanel('screen')} />
            : panel === 'settings' && live ? <SettingsPanel session={session} simulator={simulator} onBack={() => { setPanel('screen'); focusOn(settingsButton(session.id)); }} onNotify={() => { setPanel('screen'); setSheet('notify'); }} /> : (
              <>
                {shownApp && <AppBar session={session} app={shownApp} logOpen={sheet === 'log' && !covered} onLog={() => toggleSheet('log')} onApps={live ? () => setPanel('apps') : undefined} trouble={{ shown: covered, toggle: showTrouble }} />}
                <Screen session={session} simulator={simulator} drops={drives && live && !elsewhere}>
                  {elsewhere ? <Elsewhere sessionId={session.id} where={elsewhere} /> : <SimulatorStage session={session} covered={playing} onChoose={() => setPicking(true)} elements={sheet === 'elements' ? elements : null} marked={marked} />}
                  {drives && simulator.film && !playing && <Filming session={session} film={simulator.film} />}
                  {playing && simulator.video && <FilmPlayer session={session} video={simulator.video} onClose={() => { setPlaying(false); focusOn(playButton(session.id)); }} />}
                </Screen>
                {drives && simulator.video && <FilmCard session={session} video={simulator.video} onPlay={() => setPlaying(true)} onAttach={onCapture} />}
                {sheet === 'notify' && live && <NotificationForm session={session} onClose={() => { setSheet(null); focusOn(settingsButton(session.id)); }} />}
                {sheet === 'elements' && live && <ElementList session={session} app={chosenApp(app)?.name ?? ''} elements={elements} marked={marked} onMark={setMarked} onClose={() => { setSheet(null); focusOn(elementsButton(session.id)); }} onAsk={onAsk} />}
                {shownApp && covered && <AppTrouble key={shownApp.since} session={session} app={shownApp} onClose={trouble.toggle} onAsk={onAsk} />}
                {shownApp && sheet === 'log' && !covered && <AppLogView session={session} app={shownApp} onClose={() => setSheet(null)} onAsk={onAsk} />}
              </>
            )}
          </>
        )}
    </section>
  );
}

/** The simulator's place in the panel, which takes an app dropped on it while it is live. */
function Screen({ session, simulator, drops, children }: { session: SessionInfo; simulator: SimulatorState; drops: boolean; children: ReactNode }) {
  return drops ? <AppDrop session={session} device={simulator.name}>{children}</AppDrop> : <div className="cp-sim__drop">{children}</div>;
}

function useAct(sessionId: string) {
  const send = useSessions((s) => s.send);
  return (action: SimulatorAction) => { send({ t: 'simulator', sessionId, action }); };
}

function Note({ children }: { children: ReactNode }) {
  return <div className="cp-sim__note">{children}</div>;
}

/** Where the screen shows out of the panel: in the floating window, in a window of its own, or null. */
function useElsewhere(sessionId: string): 'floating' | 'out' | null {
  return useSessions((s) => (s.outKeys.includes(outKey(simulatorWindow(sessionId))) ? 'out' : s.pip?.sessionId === sessionId && s.pip.lane === SIMULATOR_LANE ? 'floating' : null));
}

const simulatorWindow = (sessionId: string) => ({ kind: 'browser' as const, sessionId, lane: SIMULATOR_LANE });

/** Its screen is out of the panel: not shown twice. */
function Elsewhere({ sessionId, where }: { sessionId: string; where: 'floating' | 'out' }) {
  const words = t.session.simulator;
  const { closePip, popOut } = useSessions.getState();
  return (
    <Note>
      <EmptyState icon={where === 'out' ? <PopOutIcon /> : <PipIcon />} title={words.elsewhereTitle[where]} text={words.elsewhereText[where]}>
        <div className="cp-sim__buttons">
          {where === 'out'
            ? <button type="button" className="cp-button" onClick={() => popOut(simulatorWindow(sessionId))}>{words.showWindow}</button>
            : <button type="button" className="cp-button" onClick={closePip}>{words.putBack}</button>}
        </div>
      </EmptyState>
    </Note>
  );
}

function Missing({ sessionId, support }: { sessionId: string; support: 'noXcode' | 'notMac' | 'intel' }) {
  const words = t.session.simulator;
  const showPanel = useSessions((s) => s.showPanel);
  const act = useAct(sessionId);
  if (support === 'noXcode') {
    return (
      <Note>
        <EmptyState icon={<DownloadIcon />} title={words.noXcodeTitle} text={words.noXcodeText}>
          <div className="cp-sim__buttons">
            <a className="cp-button" data-variant="primary" href={XCODE} target="_blank" rel="noreferrer">{words.appStore}</a>
            <button type="button" className="cp-button" onClick={() => act({ kind: 'check' })}><RefreshIcon />{words.check}</button>
          </div>
        </EmptyState>
      </Note>
    );
  }
  return (
    <Note>
      <EmptyState icon={<DeskIcon />} title={support === 'intel' ? words.intelTitle : words.notMacTitle} text={support === 'intel' ? words.intelText : words.notMacText}>
        <div className="cp-sim__buttons"><button type="button" className="cp-button" onClick={() => showPanel('browser')}><GlobeIcon />{words.openBrowser}</button></div>
      </EmptyState>
    </Note>
  );
}

/** The devices, asked again each time they are about to be shown. */
function useDevices(sessionId: string): SimulatorDevice[] | null {
  const send = useSessions((s) => s.send);
  const live = useSessions((s) => s.connection === 'live');
  useEffect(() => { if (live) send({ t: 'simulator', sessionId, action: { kind: 'devices' } }); }, [send, live, sessionId]);
  return useSessions((s) => s.simulatorDevices);
}

function NoSimulator({ session, app, onStart, onChoose }: { session: SessionInfo; app?: SimulatorApp; onStart: (device: SimulatorDevice) => void; onChoose: () => void }) {
  const devices = useDevices(session.id);
  const words = t.session.simulator;
  const proposed = proposedDevice(devices ?? []);
  const act = useAppAct(session.id);
  const name = chosenApp(app)?.name;
  if (name && proposed) {
    return (
      <Note>
        <EmptyState icon={<PhoneIcon />} title={words.app.ready(name)} text={words.app.readyText(proposed.name)}>
          <div className="cp-sim__buttons">
            <button type="button" className="cp-button" data-variant="primary" onClick={() => act({ kind: 'launch' })}><PlayIcon />{words.app.launch}</button>
            <button type="button" className="cp-button" onClick={onChoose}>{words.choose}</button>
          </div>
        </EmptyState>
      </Note>
    );
  }
  return (
    <Note>
      <EmptyState icon={<PhoneIcon />} title={words.noneTitle} text={session.untrusted ? words.app.untrusted : words.noneText}>
        <div className="cp-sim__buttons">
          {proposed && <button type="button" className="cp-button" data-variant="primary" onClick={() => onStart(proposed)}>{words.start(proposed.name)}</button>}
          <button type="button" className="cp-button" onClick={onChoose}>{words.choose}</button>
        </div>
      </EmptyState>
    </Note>
  );
}

function DevicePicker({ session, onPick, onBack }: { session: SessionInfo; onPick: (device: SimulatorDevice, kind: 'start' | 'copy') => void; onBack: () => void }) {
  const devices = useDevices(session.id);
  const sessions = useSessions((s) => s.sessions);
  const [query, setQuery] = useState('');
  const words = t.session.simulator;
  const act = useAct(session.id);
  const groups = deviceGroups(devices ?? [], query);
  const noteOf = (device: SimulatorDevice) => {
    if (device.sessionId === session.id) return words.here;
    if (device.sessionId) return words.takenBy(sessions[device.sessionId] ? displayName(sessions[device.sessionId]) : '…');
    return device.booted ? words.outside : device.last ? words.last : '';
  };
  return (
    <>
      <header className="cp-panel-view__head cp-browser__bar cp-sim__search">
        <button type="button" className="cp-icon-button" data-size="small" aria-label={words.back} title={words.back} onClick={onBack}><BackIcon /></button>
        <SearchIcon />
        <input type="search" autoFocus value={query} aria-label={words.search} placeholder={words.search} onChange={(event) => setQuery(event.target.value)} />
      </header>
      {!devices ? <div className="cp-sim__devices"><ListSkeleton label={words.looking} /></div>
        : !devices.length ? (
          <Note>
            <EmptyState icon={<PhoneIcon />} title={words.noDevices} text={words.noDevicesText}>
              <div className="cp-sim__buttons"><button type="button" className="cp-button" onClick={() => act({ kind: 'devices' })}><RefreshIcon />{words.check}</button></div>
            </EmptyState>
          </Note>
        )
        : !groups.length ? <Note><EmptyState icon={<SearchIcon />} title={words.noMatch} text={words.noMatchText(query)} /></Note>
        : (
          <div className="cp-sim__devices">
            {groups.map((group) => (
              <section key={group.version ?? 'on'} aria-label={group.version ?? words.on}>
                <h3>{group.version ?? words.on}</h3>
                <ul>
                  {group.devices.map((device) => {
                    const taken = !!device.sessionId && device.sessionId !== session.id;
                    return (
                      <li key={device.udid}>
                        <button type="button" className="cp-sim__device" disabled={taken} onClick={() => onPick(device, 'start')}>
                          {device.family === 'ipad' ? <TabletIcon /> : <PhoneIcon />}
                          <span className="cp-sim__name" title={device.name}>{device.name}{!group.version && <small>{device.version}</small>}</span>
                          <span className="cp-sim__state" data-on={device.booted || !!device.sessionId} title={noteOf(device)}><span>{noteOf(device)}</span></span>
                        </button>
                        {taken && <button type="button" className="cp-button" data-size="small" onClick={() => onPick(device, 'copy')}><CopyIcon />{words.copy}</button>}
                      </li>
                    );
                  })}
                </ul>
              </section>
            ))}
          </div>
        )}
    </>
  );
}

function SimulatorBar({ session, simulator, onChoose, onCapture, settings, elements }: { session: SessionInfo; simulator: SimulatorState; onChoose: () => void; onCapture?: (picture: File) => void; settings: { shown: boolean; toggle: () => void }; elements?: { shown: boolean; toggle: () => void } }) {
  const words = t.session.simulator;
  const act = useAct(session.id);
  const drives = useCan('simulator');
  const openPip = useSessions((s) => s.openPip);
  const toast = useSessions((s) => s.toast);
  const elsewhere = useElsewhere(session.id);
  const [capturing, setCapturing] = useState(false);
  const live = simulator.phase === 'live';
  const capture = async () => {
    setCapturing(true);
    try {
      const answer = await fetch(`/simulator/${session.id}/shot`, { credentials: 'same-origin' });
      if (!answer.ok) throw new Error(String(answer.status));
      onCapture?.(new File([await answer.blob()], `${words.captureName}.png`, { type: 'image/png' }));
    } catch {
      toast('error', words.captureFailed);
    } finally {
      setCapturing(false);
    }
  };
  const name = <>{simulator.family === 'ipad' ? <TabletIcon /> : <PhoneIcon />}<strong>{simulator.name}</strong><span>{simulator.version}</span></>;
  const off = simulator.owned ? words.off : words.release;
  return (
    <header className="cp-panel-view__head cp-browser__bar">
      {drives && simulator.phase !== 'starting' ? <button type="button" className="cp-sim__picked" title={words.chooseOther} onClick={onChoose}>{name}<ChevronDownIcon /></button> : <span className="cp-sim__picked">{name}</span>}
      <div className="cp-sim__tools">
        {drives && live && (
          <>
            <button type="button" className="cp-icon-button" data-size="small" aria-label={words.home} title={words.home} onClick={() => act({ kind: 'home' })}><HomeIcon /></button>
            <button type="button" className="cp-icon-button" data-size="small" aria-label={words.rotate} title={words.rotate} onClick={() => act({ kind: 'rotate' })}><RotateDeviceIcon /></button>
            {onCapture && <button type="button" className="cp-icon-button" data-size="small" aria-label={words.capture} title={words.capture} disabled={capturing} onClick={() => { void capture(); }}><CaptureIcon /></button>}
            <button type="button" className="cp-icon-button" data-size="small" id={filmButton(session.id)} data-live={!!simulator.film} disabled={!!simulator.film && simulator.film.phase !== 'on'} aria-label={simulator.film ? words.film.stop : words.film.start} title={simulator.film ? words.film.stop : words.film.start} onClick={() => act({ kind: simulator.film ? 'cut' : 'film' })}><FilmIcon /></button>
            {elements && <button type="button" className="cp-icon-button" data-size="small" id={elementsButton(session.id)} aria-pressed={elements.shown} aria-label={words.elements.title} title={words.elements.title} onClick={elements.toggle}><ElementsIcon /></button>}
            <button type="button" className="cp-icon-button" data-size="small" id={settingsButton(session.id)} aria-pressed={settings.shown} aria-label={words.settings.open} title={words.settings.open} onClick={settings.toggle}><TuneIcon /></button>
          </>
        )}
        {live && !elsewhere && <button type="button" className="cp-icon-button cp-sim__pip" data-size="small" aria-label={words.pip} title={words.pip} onClick={() => openPip({ sessionId: session.id, lane: SIMULATOR_LANE })}><PipIcon /></button>}
        {drives && live && <MoreButtons session={session} off={off} onPip={elsewhere || !live ? undefined : () => openPip({ sessionId: session.id, lane: SIMULATOR_LANE })} />}
        {drives && simulator.phase === 'failed' && <button type="button" className="cp-icon-button" data-size="small" aria-label={off} title={off} onClick={() => act({ kind: 'stop' })}><PowerIcon /></button>}
      </div>
    </header>
  );
}

function Starting({ simulator, onCancel }: { simulator: SimulatorState; onCancel: () => void }) {
  const words = t.session.simulator;
  const drives = useCan('simulator');
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, []);
  const elapsed = words.seconds(Math.max(0, Math.round((now - simulator.since) / 1000)));
  const booting = simulator.step === 'boot';
  if (simulator.step === 'erase') return <Note><EmptyState icon={<StartingIcon />} title={words.settings.erasing(simulator.name)} text={words.settings.erasingText} /></Note>;
  return (
    <Note>
      <EmptyState icon={<PhoneIcon />} title={words.startsTitle(simulator.name)} text={words.startsText}>
        <ol className="cp-sim__steps">
          <li data-now={booting || undefined}>{booting ? <StartingIcon /> : <CheckIcon />}<span>{words.steps.boot}</span>{booting && <time>{elapsed}</time>}</li>
          <li data-now={!booting || undefined}>{booting ? <span className="cp-sim__dot" /> : <StartingIcon />}<span>{words.steps.picture}</span>{!booting && <time>{elapsed}</time>}</li>
        </ol>
        {drives && <div className="cp-sim__buttons"><button type="button" className="cp-button" onClick={onCancel}>{words.cancel}</button></div>}
      </EmptyState>
    </Note>
  );
}

function Failed({ simulator, onRetry, onChoose }: { simulator: SimulatorState; onRetry: () => void; onChoose?: () => void }) {
  const words = t.session.simulator;
  const drives = useCan('simulator');
  const { reason, detail } = simulator.failure ?? { reason: 'picture' as const, detail: '' };
  return (
    <Note>
      <EmptyState icon={<FailedIcon />} title={words.failedTitle[reason](simulator.name)} text={words.failedText[reason]}>
        {detail && <pre className="cp-sim__detail">{detail}</pre>}
        {drives && (
          <div className="cp-sim__buttons">
            <button type="button" className="cp-button" data-variant="primary" onClick={onRetry}><RefreshIcon />{words.retry}</button>
            {onChoose && <button type="button" className="cp-button" onClick={onChoose}>{words.chooseOther}</button>}
          </div>
        )}
      </EmptyState>
    </Note>
  );
}

/** The simulator as it is now: its start, its failure, its screen, or that there is none (a window of its own outlives it). */
export function SimulatorStage({ session, onChoose, covered, elements, marked }: { session: SessionInfo; onChoose?: () => void; covered?: boolean; elements?: readonly ScreenElement[] | null; marked?: number | null }) {
  const simulator = useSessions((s) => s.simulators[session.id]);
  const act = useAct(session.id);
  const words = t.session.simulator;
  if (!simulator) return <Note><EmptyState icon={<PhoneIcon />} title={words.noneTitle} text={words.noneHere} /></Note>;
  if (simulator.phase === 'starting') return <Starting simulator={simulator} onCancel={() => act({ kind: 'stop' })} />;
  if (simulator.phase === 'failed') return <Failed simulator={simulator} onRetry={() => act({ kind: 'start', udid: simulator.udid })} onChoose={onChoose} />;
  return <SimulatorScreen session={session} covered={covered} elements={elements ?? null} marked={marked ?? null} />;
}

/**
 * The screen, live only while someone can see it, since the host draws each of its frames for whoever watches. A video,
 * ten times lighter than the pictures (MJPEG) shown where the browser decodes none.
 */
function LivePicture({ sessionId, version, alt }: { sessionId: string; version: string; alt: string }) {
  const [pictures, setPictures] = useState(!playsLive);
  const screen = useRef<HTMLCanvasElement & HTMLImageElement>(null);
  useEffect(() => {
    const element = screen.current;
    if (!element) return;
    const address = `/simulator/${sessionId}/${pictures ? 'view' : 'live'}?v=${version}`;
    // a browser keeps an endless picture coming after its element is gone, unless told
    const show = () => {
      if (!pictures) return playLive(element, address, () => setPictures(true));
      element.src = address;
      return () => element.removeAttribute('src');
    };
    let hide = document.hidden ? null : show();
    const follow = () => {
      hide?.();
      hide = document.hidden ? null : show();
    };
    document.addEventListener('visibilitychange', follow);
    return () => {
      document.removeEventListener('visibilitychange', follow);
      hide?.();
    };
  }, [sessionId, version, pictures]);
  return pictures ? <img ref={screen} className="cp-sim__picture" alt={alt} draggable={false} /> : <canvas ref={screen} className="cp-sim__picture" role="img" aria-label={alt} />;
}

/** The device's screen, live: a press touches it, a drag swipes, the wheel scrolls, and the keys typed while it has the focus go to it. */
function SimulatorScreen({ session, covered, elements, marked }: { session: SessionInfo; covered?: boolean; elements: readonly ScreenElement[] | null; marked: number | null }) {
  const simulator = useSessions((s) => s.simulators[session.id]);
  const send = useSessions((s) => s.send);
  const drives = useCan('simulatorInput');
  const cursorShown = useSessions((s) => s.preferences.agentCursor);
  const stage = useRef<HTMLDivElement>(null);
  const touching = useRef<'touch' | 'pinch' | null>(null);
  const [fingers, setFingers] = useState<{ x: number; y: number } | null>(null);
  const lastMove = useRef(0);
  const words = t.session.simulator;
  if (simulator?.phase !== 'live' || !simulator.size) return null;
  const { size, orientation, pointer } = simulator;
  const act = cursorShown ? simulator.act : null;
  const turned = orientation === 'landscape_left';
  const ratio = turned ? size.height / size.width : size.width / size.height;
  const input = (event: SimulatorInput) => { if (drives) send({ t: 'simulatorInput', sessionId: session.id, input: event }); };
  const touch = (event: PointerEvent, type: 'begin' | 'move' | 'end') => {
    if (!stage.current || !touching.current) return;
    const at = screenFraction(stage.current.getBoundingClientRect(), event);
    if (touching.current === 'pinch') setFingers(type === 'end' ? null : at);
    input({ kind: touching.current, type, ...at });
  };
  const release = (event: PointerEvent) => {
    if (!touching.current) return;
    touch(event, 'end');
    touching.current = null;
  };
  const key = (event: KeyboardEvent) => {
    const typed = !drives || event.nativeEvent.isComposing ? null : keyInput(event);
    if (!typed) return;
    event.preventDefault();
    event.stopPropagation();
    input(typed);
  };
  return (
    <div
      className="cp-browser__screen cp-sim__screen" role="application" inert={covered} tabIndex={0} aria-label={drives ? words.view : words.watched} onKeyDown={key}
      onPaste={(event) => { const text = event.clipboardData.getData('text'); if (text) { event.preventDefault(); input({ kind: 'text', text }); } }}
    >
      <div
        className="cp-sim__body" data-family={simulator.family} data-turned={turned} data-driven={!!act}
        style={{ '--ratio': ratio, '--driver': darkEnoughForWhite(tagColor(displayName(session))) } as CSSProperties}
      >
        <div
          ref={stage} className="cp-sim__stage"
          onPointerDown={(event) => {
            if (!event.isPrimary || event.button !== 0) return;
            event.preventDefault();
            event.currentTarget.closest<HTMLElement>('.cp-sim__screen')?.focus();
            event.currentTarget.setPointerCapture(event.pointerId);
            touching.current = event.altKey ? 'pinch' : 'touch';
            touch(event, 'begin');
          }}
          onPointerMove={(event) => {
            if (!touching.current || !event.isPrimary || event.timeStamp - lastMove.current < MOVE_EVERY_MS) return;
            lastMove.current = event.timeStamp;
            touch(event, 'move');
          }}
          onPointerUp={release} onPointerCancel={release}
          onWheel={(event) => {
            const box = event.currentTarget.getBoundingClientRect();
            input({ kind: 'wheel', ...screenFraction(box, event), dx: event.deltaX / box.width, dy: event.deltaY / box.height });
          }}
          onContextMenu={(event) => event.preventDefault()}
        >
          <LivePicture sessionId={session.id} version={`${simulator.udid}-${simulator.since}`} alt={simulator.name} />
        </div>
        {elements && <ElementMarks elements={elements} marked={marked} />}
        {fingers && [fingers, { x: 1 - fingers.x, y: 1 - fingers.y }].map((at, finger) => <span key={finger ? 'other' : 'own'} className="cp-sim__finger" style={{ '--pointer-x': `${at.x * 100}%`, '--pointer-y': `${at.y * 100}%` } as CSSProperties} aria-hidden="true" />)}
        {act && (
          <div className="cp-sim__driver" aria-hidden="true">
            <div className="cp-browser__cursor" style={{ '--pointer-x': `${(pointer?.x ?? 0.5) * 100}%`, '--pointer-y': `${(pointer?.y ?? 0.5) * 100}%` } as CSSProperties}>
              {!!pointer?.touches && <span key={pointer.touches} className="cp-browser__ripple" />}
              <CursorIcon />
              <span className="cp-browser__action">{words.acts[act]}</span>
            </div>
          </div>
        )}
      </div>
    </div>
  );
}
