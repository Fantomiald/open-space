import { useEffect, useId, useMemo, useRef, useState, type CSSProperties, type KeyboardEvent, type PointerEvent, type ReactNode } from 'react';
import { browserId } from '../../shared/browser.ts';
import type { SessionInfo } from '../../shared/protocol.ts';
import type { SimulatorApp } from '../../shared/simulator-app.ts';
import { MAX_SIMULATORS, type ScreenElement, SIMULATOR_LANE, placeOfSimulator, sessionOfSimulator, simulatorsOf, type SimulatorAction, type SimulatorDevice, type SimulatorInput, type SimulatorState } from '../../shared/simulator.ts';
import { darkEnoughForWhite, tagColor } from '../design/tag-colors.ts';
import { Tooltip } from '../design/Tooltip.tsx';
import { t } from '../i18n/index.ts';
import { deviceProof } from '../lib/device-key.ts';
import { playLive, playsLive } from '../lib/live-video.ts';
import { useMedia } from '../lib/media.ts';
import { pinches } from '../lib/platform.ts';
import { displayName } from '../state/queue.ts';
import { outKey, outTarget } from '../state/out.ts';
import { usePointing } from '../state/pointing.ts';
import { askedQuality, usePictureQuality } from '../state/picture-quality.ts';
import { useSessions } from '../state/sessions.ts';
import { deviceGroups, keyInput, missingFor, type PhonePlatform, proposedDevice, screenFraction, typedChange } from '../state/simulator.ts';
import { AndroidBackIcon, BackIcon, CaptureIcon, CheckIcon, ChevronDownIcon, CopyIcon, CursorIcon, DeskIcon, DownloadIcon, ElementsIcon, FailedIcon, GlobeIcon, HomeIcon, KeyboardIcon, OpenAppsIcon, PhoneIcon, PipIcon, PlayIcon, PointIcon, PopOutIcon, PowerIcon, RefreshIcon, SearchIcon, StartingIcon, TabletIcon, TuneIcon } from './Icons.tsx';
import { type MessageField, PointingOverlay, usePicked } from './BrowserView.tsx';
import { PreviewBar } from './PreviewBar.tsx';
import { EmptyState } from './PrefsRow.tsx';
import { AppBar, AppDrop, AppLogView, AppTrouble, chosenApp, focusOn, InstalledApps, Tool, useApp, useAppAct } from './SimulatorApp.tsx';
import { ElementList, ElementMarks, elementsButton, filmButton, FilmCard, Filming, FilmPlayer, playButton, useElements } from './SimulatorEyes.tsx';
import { nameTag, SeveralBar, SideBySide } from './SimulatorDevices.tsx';
import { QualityButton } from './SimulatorQuality.tsx';
import { Segmented } from './Segmented.tsx';
import { MoreButtons, NotificationForm, SettingsPanel } from './SimulatorSettings.tsx';
import { ListSkeleton } from './Skeleton.tsx';
import { useCan } from './useCan.ts';

const settingsButton = (sessionId: string) => `simulator-settings-${sessionId}`;
const XCODE = 'https://apps.apple.com/app/xcode/id497799835';
const ANDROID_STUDIO = 'https://developer.android.com/studio';
const MOVE_EVERY_MS = 16;
const keptApart = new Set<string>();

async function streamProof(): Promise<string> {
  const answer = await deviceProof();
  if ('missing' in answer) throw new Error(answer.missing);
  return answer.proof;
}

/**
 * The session's iOS simulator beside its thread: what is missing to run one, a device to pick, its start, then its
 * screen live, which the user touches as the agent does. The app of the folder is launched on it, its log under the
 * screen. `onCapture`: takes a picture of it to the next message; `onAsk`: writes in the message field, without sending;
 * `onFiles`: shows the session's files, for one the compiler names.
 */
export function SimulatorView({ session: owner, message, onCapture, onAsk, onFiles }: { session: SessionInfo; message?: MessageField; onFiles?: () => void; onCapture?: (picture: File) => void; onAsk?: (text: string) => void }) {
  const support = useSessions((s) => s.simulatorSupport);
  const androidSupport = useSessions((s) => s.androidSupport);
  const ids = useSessions((s) => simulatorsOf(Object.keys(s.simulators), owner.id).join(' ')).split(' ').filter(Boolean);
  const [chosen, setChosen] = useState(owner.id);
  const session = useDeviceSession(owner, ids.includes(chosen) ? chosen : owner.id);
  const simulator = useSessions((s) => s.simulators[session.id]);
  const several = ids.length > 1;
  const [apart, setApart] = useState(() => keptApart.has(owner.id));
  const gesturesApart = (alone: boolean) => {
    if (alone) keptApart.add(owner.id); else keptApart.delete(owner.id);
    setApart(alone);
  };
  const together = several && !apart;
  const elsewhere = useElsewhere(session.id);
  const [picking, setPicking] = useState(false);
  const [adding, setAdding] = useState(false);
  const [panel, setPanel] = useState<'screen' | 'apps' | 'settings'>('screen');
  const [sheet, setSheet] = useState<'log' | 'elements' | 'notify' | null>(null);
  const [playing, setPlaying] = useState(false);
  const [closed, setClosed] = useState(0);
  const words = t.session.simulator;
  usePicked(session, SIMULATOR_LANE, message, words.pointedNothing);
  const act = useAct(session.id);
  const drives = useCan('simulator');
  const app = useApp(owner);
  const shownApp = chosenApp(app) ? app : undefined;
  const missing = simulator ? null : missingFor(chosenApp(app)?.kind, support, androidSupport);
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
    const here = ids.find((id) => useSessions.getState().simulators[id]?.udid === device.udid);
    if (kind === 'start' && here) setChosen(here);
    else act({ kind, udid: device.udid });
  };
  const known = useRef(ids);
  const joining = useRef(false);
  useEffect(() => {
    const newer = ids.find((id) => !known.current.includes(id));
    known.current = ids;
    if (!newer || !joining.current) return;
    joining.current = false;
    setChosen(newer);
  });
  const add = (device: SimulatorDevice, kind: 'start' | 'copy') => {
    setAdding(false);
    joining.current = true;
    act({ kind, udid: device.udid, beside: true });
  };
  const onAdd = drives && ids.length && ids.length < MAX_SIMULATORS ? () => setAdding(true) : undefined;
  const screenOf = (id: string) => (
    <DeviceScreen
      key={id} owner={owner} id={id} drives={drives} together={together} onChoose={() => { setChosen(id); setPicking(true); }}
      {...(id === session.id ? { elements: sheet === 'elements' ? elements : null, marked, playing, onPlayed: () => { setPlaying(false); focusOn(playButton(id)); } } : {})}
    />
  );
  return (
    <section className="cp-panel-view cp-browser cp-sim" aria-label={words.label}>
      {missing && drives ? <Missing sessionId={session.id} missing={missing} />
        : adding ? <DevicePicker session={owner} beside onPick={add} onBack={() => setAdding(false)} />
        : picking ? <DevicePicker session={owner} onPick={pick} onBack={() => setPicking(false)} />
        : !simulator ? <NoSimulator session={owner} app={shownApp} onStart={(device) => pick(device, 'start')} onChoose={() => setPicking(true)} />
        : (
          <>
            {several && <SeveralBar count={ids.length} drives={drives} together={together} onTogether={(all) => gesturesApart(!all)} onAdd={onAdd} />}
            <SimulatorBar session={session} simulator={simulator} together={together} onAdd={onAdd} onChoose={() => setPicking(true)} onCapture={onCapture} points={!!message && !elsewhere} onPoint={() => setPanel('screen')} settings={{ shown: panel === 'settings', toggle: () => setPanel(panel === 'settings' ? 'screen' : 'settings') }} elements={elsewhere ? undefined : { shown: sheet === 'elements' && panel === 'screen', toggle: () => { if (panel === 'screen') toggleSheet('elements'); else { setPanel('screen'); setSheet('elements'); } } }} />
            {panel === 'apps' && live ? <InstalledApps key={session.id} session={session} onBack={() => setPanel('screen')} />
            : panel === 'settings' && live ? <SettingsPanel key={session.id} session={session} simulator={simulator} onBack={() => { setPanel('screen'); focusOn(settingsButton(session.id)); }} onNotify={() => { setPanel('screen'); setSheet('notify'); }} /> : (
              <>
                {shownApp && <AppBar session={owner} app={shownApp} logOpen={sheet === 'log' && !covered} onLog={() => toggleSheet('log')} onApps={live ? () => setPanel('apps') : undefined} trouble={{ shown: covered, toggle: showTrouble }} />}
                <SideBySide ids={ids} current={session.id} owner={owner.id} app={shownApp} drives={drives} onCurrent={setChosen} onRemoved={() => focusOn(ids.length > 2 ? nameTag(owner.id) : settingsButton(owner.id))}>{screenOf}</SideBySide>
                {drives && simulator.video && <FilmCard session={session} video={simulator.video} onPlay={() => setPlaying(true)} onAttach={onCapture} />}
                {sheet === 'notify' && live && <NotificationForm session={session} onClose={() => { setSheet(null); focusOn(settingsButton(session.id)); }} />}
                {sheet === 'elements' && live && <ElementList session={session} android={!!simulator?.platform} app={chosenApp(app)?.name ?? ''} elements={elements} marked={marked} onMark={setMarked} onClose={() => { setSheet(null); focusOn(elementsButton(session.id)); }} onAsk={onAsk} />}
                {shownApp && covered && <AppTrouble key={shownApp.since} session={owner} app={shownApp} onClose={trouble.toggle} onAsk={onAsk} onFiles={onFiles} />}
                {shownApp && sheet === 'log' && !covered && <AppLogView session={owner} app={shownApp} onClose={() => setSheet(null)} onAsk={onAsk} />}
              </>
            )}
          </>
        )}
    </section>
  );
}

/** The session as seen by what is about one of its devices: under that device's own name in the store and the messages. */
function useDeviceSession(session: SessionInfo, id: string): SessionInfo {
  return useMemo(() => (id === session.id ? session : { ...session, id }), [session, id]);
}

/**
 * A device's screen in the panel, with what is over it, which takes an app dropped on it while it is live. The same
 * whether the bars are about it or not: a touch makes it so, and must not be cut by it.
 */
function DeviceScreen({ owner, id, drives, together, onChoose, elements = null, marked = null, playing = false, onPlayed }: {
  owner: SessionInfo; id: string; drives: boolean; together: boolean; onChoose: () => void; elements?: readonly ScreenElement[] | null; marked?: number | null; playing?: boolean; onPlayed?: () => void;
}) {
  const session = useDeviceSession(owner, id);
  const simulator = useSessions((s) => s.simulators[id]);
  const elsewhere = useElsewhere(id);
  if (!simulator) return null;
  return (
    <AppDrop session={session} device={simulator.name} on={drives && simulator.phase === 'live' && !elsewhere}>
      {elsewhere ? <Elsewhere sessionId={id} where={elsewhere} /> : <SimulatorStage session={session} covered={playing} together={together} onChoose={onChoose} elements={elements} marked={marked} />}
      {drives && simulator.film && !playing && <Filming session={session} film={simulator.film} />}
      {playing && simulator.video && onPlayed && <FilmPlayer session={session} video={simulator.video} onClose={onPlayed} />}
    </AppDrop>
  );
}

/** `together`: the buttons every device has go to all those of the session. */
function useAct(sessionId: string, together = false) {
  const send = useSessions((s) => s.send);
  return (action: SimulatorAction) => { send({ t: 'simulator', sessionId, action, ...(together ? { all: true } : {}) }); };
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

function Missing({ sessionId, missing }: { sessionId: string; missing: NonNullable<ReturnType<typeof missingFor>> }) {
  const words = t.session.simulator;
  const showPanel = useSessions((s) => s.showPanel);
  const act = useAct(sessionId);
  if (missing === 'noSdk' || missing === 'noEmulator') {
    return (
      <Note>
        <EmptyState halo="calm" icon={<DownloadIcon />} title={words.android[missing].title} text={words.android[missing].text}>
          <div className="cp-sim__buttons">
            {missing === 'noSdk' && <a className="cp-button" data-variant="primary" href={ANDROID_STUDIO} target="_blank" rel="noreferrer">{words.android.site}</a>}
            <button type="button" className="cp-button" onClick={() => act({ kind: 'check' })}><RefreshIcon />{words.check}</button>
          </div>
        </EmptyState>
      </Note>
    );
  }
  if (missing === 'noXcode') {
    return (
      <Note>
        <EmptyState halo="calm" icon={<DownloadIcon />} title={words.noXcodeTitle} text={words.noXcodeText}>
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
      <EmptyState icon={<DeskIcon />} title={missing === 'intel' ? words.intelTitle : words.notMacTitle} text={missing === 'intel' ? words.intelText : words.notMacText}>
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
  const proposed = proposedDevice(devices ?? [], chosenApp(app)?.kind);
  const act = useAppAct(session.id);
  const name = chosenApp(app)?.name;
  if (name && proposed) {
    return (
      <Note>
        <EmptyState halo="calm" icon={<PhoneIcon />} title={words.app.ready(name)} text={words.app.readyText(proposed.name)}>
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
      <EmptyState halo="calm" icon={<PhoneIcon />} title={words.noneTitle} text={session.untrusted ? words.app.untrusted : words.noneText}>
        <div className="cp-sim__buttons">
          {proposed && <button type="button" className="cp-button" data-variant="primary" onClick={() => onStart(proposed)}>{words.start(proposed.name)}</button>}
          <button type="button" className="cp-button" onClick={onChoose}>{words.choose}</button>
        </div>
      </EmptyState>
    </Note>
  );
}

function DevicePicker({ session, beside, onPick, onBack }: { session: SessionInfo; beside?: boolean; onPick: (device: SimulatorDevice, kind: 'start' | 'copy') => void; onBack: () => void }) {
  const devices = useDevices(session.id);
  const sessions = useSessions((s) => s.sessions);
  const hints = useId();
  const [query, setQuery] = useState('');
  const [platform, setPlatform] = useState<PhonePlatform | 'all'>('all');
  const ios = useSessions((s) => s.simulatorSupport === 'ready');
  const android = useSessions((s) => s.androidSupport === 'ready');
  const words = t.session.simulator;
  const act = useAct(session.id);
  const groups = deviceGroups(devices ?? [], query, platform);
  const noteOf = (device: SimulatorDevice) => {
    if (device.broken) return words.broken;
    if (device.sessionId === session.id) return words.here;
    if (device.sessionId) return words.takenBy(sessions[device.sessionId] ? displayName(sessions[device.sessionId]) : '…');
    return device.booted ? words.outside : device.last ? words.last : '';
  };
  return (
    <>
      <header className="cp-panel-view__head cp-browser__bar cp-sim__search">
        <Tool label={words.back} icon={<BackIcon />} onClick={onBack} />
        <SearchIcon />
        <input type="search" autoFocus value={query} aria-label={words.search} placeholder={words.search} onChange={(event) => setQuery(event.target.value)} />
      </header>
      {ios && android && <div className="cp-sim__platforms"><Segmented label={words.platforms.label} value={platform} onChange={setPlatform} items={(['all', 'ios', 'android'] as const).map((key) => ({ key, label: words.platforms[key] }))} /></div>}
      {beside && <p className="cp-sim__hint">{words.several.memory(MAX_SIMULATORS)}</p>}
      {!devices ? <div className="cp-sim__devices"><ListSkeleton label={words.looking} /></div>
        : !devices.length ? (
          <Note>
            <EmptyState halo="calm" icon={<PhoneIcon />} title={words.noDevices} text={ios && android ? `${words.noDevicesText} ${words.noEmulatorsText}` : ios ? words.noDevicesText : words.noEmulatorsText}>
              <div className="cp-sim__buttons"><button type="button" className="cp-button" onClick={() => act({ kind: 'devices' })}><RefreshIcon />{words.check}</button></div>
            </EmptyState>
          </Note>
        )
        : !groups.length ? <Note><EmptyState icon={<SearchIcon />} title={words.noMatch} text={query.trim() ? words.noMatchText(query) : platform === 'android' ? words.noEmulatorsText : words.noDevicesText}>{!query.trim() && <div className="cp-sim__buttons"><button type="button" className="cp-button" onClick={() => act({ kind: 'devices' })}><RefreshIcon />{words.check}</button></div>}</EmptyState></Note>
        : (
          <div className="cp-sim__devices">
            {groups.map((group) => (
              <section key={group.version ?? 'on'} aria-label={group.version ?? words.on}>
                <h3>{group.version ?? words.on}</h3>
                <ul>
                  {group.devices.map((device) => {
                    const taken = !!device.sessionId && (!!beside || device.sessionId !== session.id);
                    const [state, copies] = [noteOf(device), taken && !device.platform];
                    return (
                      <li key={device.udid}>
                        <button type="button" className="cp-sim__device" disabled={taken || !!device.broken} aria-describedby={device.broken && `${hints}-${device.udid}`} onClick={() => onPick(device, 'start')}>
                          {device.family === 'ipad' ? <TabletIcon /> : <PhoneIcon />}
                          <span className="cp-sim__name" title={device.name}>{device.name}{!group.version && <small>{device.version}</small>}</span>
                          <span className="cp-sim__state" data-on={device.booted || !!device.sessionId} title={state}><span>{state}</span></span>
                        </button>
                        {device.broken && <p id={`${hints}-${device.udid}`} className="cp-sim__lacking">{words.brokenHint} <code>{device.broken}</code></p>}
                        {copies && <button type="button" className="cp-button" data-size="small" onClick={() => onPick(device, 'copy')}><CopyIcon />{words.copy}</button>}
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

function SimulatorBar({ session, simulator, together, onAdd, onChoose, onCapture, points, onPoint, settings, elements }: { session: SessionInfo; points: boolean; onPoint: () => void; simulator: SimulatorState; together: boolean; onAdd?: () => void; onChoose: () => void; onCapture?: (picture: File) => void; settings: { shown: boolean; toggle: () => void }; elements?: { shown: boolean; toggle: () => void } }) {
  const words = t.session.simulator;
  const act = useAct(session.id);
  const press = useAct(session.id, together);
  const drives = useCan('simulator');
  const openPip = useSessions((s) => s.openPip);
  const toast = useSessions((s) => s.toast);
  const elsewhere = useElsewhere(session.id);
  const pointed = browserId(session.id, SIMULATOR_LANE);
  const pointing = usePointing((s) => s.browser === pointed);
  const point = () => {
    if (pointing) return usePointing.getState().stop();
    onPoint();
    usePointing.getState().start(pointed);
  };
  const [capturing, setCapturing] = useState(false);
  const live = simulator.phase === 'live';
  const float = live && !elsewhere && !outTarget && !placeOfSimulator(session.id) ? () => openPip({ sessionId: session.id, lane: SIMULATOR_LANE }) : undefined;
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
  const count = useSessions((s) => simulatorsOf(Object.keys(s.simulators), sessionOfSimulator(session.id)).length);
  const off = placeOfSimulator(session.id) ? words.several.remove(simulator.name) : count > 1 ? words.several.off(count) : simulator.owned ? words.off : words.release;
  return (
    <PreviewBar>
      {drives && simulator.phase !== 'starting' ? <Tooltip text={words.chooseOther}><button type="button" className="cp-sim__picked" aria-label={`${simulator.name}, ${simulator.version}. ${words.chooseOther}`} onClick={onChoose}>{name}<ChevronDownIcon /></button></Tooltip> : <span className="cp-sim__picked">{name}</span>}
      <div className="cp-sim__tools">
        {drives && live && (
          <>
            {simulator.platform && <Tool className="cp-sim__back" label={words.goBack} icon={<AndroidBackIcon />} onClick={() => press({ kind: 'back' })} />}
            <Tool label={words.home} icon={<HomeIcon />} onClick={() => press({ kind: 'home' })} />
            {simulator.platform && <Tool className="cp-sim__recents" label={words.settings.buttons.appSwitcher} icon={<OpenAppsIcon />} onClick={() => press({ kind: 'appSwitcher' })} />}
            {onCapture && <Tool label={words.capture} icon={<CaptureIcon />} disabled={capturing} onClick={() => { void capture(); }} />}
            {points && <Tool label={t.session.browser.point} icon={<PointIcon />} on={pointing} onClick={point} />}
            {elements && <Tool id={elementsButton(session.id)} label={words.elements.title} icon={<ElementsIcon />} on={elements.shown} onClick={elements.toggle} />}
            <Tool id={settingsButton(session.id)} label={words.settings.open} icon={<TuneIcon />} on={settings.shown} onClick={settings.toggle} />
          </>
        )}
        {live && <QualityButton />}
        {!drives && float && <Tool label={words.pip} icon={<PipIcon />} onClick={float} />}
        {drives && live && <MoreButtons id={filmButton(session.id)} session={session} off={off} together={together} onAdd={onAdd} onPip={float} />}
        {drives && simulator.phase === 'failed' && <Tool label={off} icon={<PowerIcon />} onClick={() => act({ kind: 'stop' })} />}
      </div>
    </PreviewBar>
  );
}

function Starting({ simulator, cancel, onCancel }: { simulator: SimulatorState; cancel: string; onCancel: () => void }) {
  const words = t.session.simulator;
  const drives = useCan('simulator');
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, []);
  const elapsed = words.seconds(Math.max(0, Math.round((now - simulator.since) / 1000)));
  const booting = simulator.step === 'boot', android = simulator.platform && words.android;
  if (simulator.step === 'erase') return <Note><EmptyState icon={<StartingIcon />} title={words.settings.erasing(simulator.name)} text={words.settings.erasingText} /></Note>;
  return (
    <Note>
      <EmptyState halo="calm" icon={<PhoneIcon />} title={words.startsTitle(simulator.name)} text={android ? android.startsText : words.startsText}>
        <ol className="cp-sim__steps">
          <li data-now={booting || undefined}>{booting ? <StartingIcon /> : <CheckIcon />}<span>{android ? android.boot : words.steps.boot}</span>{booting && <time>{elapsed}</time>}</li>
          <li data-now={!booting || undefined}>{booting ? <span className="cp-sim__dot" /> : <StartingIcon />}<span>{words.steps.picture}</span>{!booting && <time>{elapsed}</time>}</li>
        </ol>
        {drives && <div className="cp-sim__buttons"><button type="button" className="cp-button" onClick={onCancel}>{cancel}</button></div>}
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
      <EmptyState icon={<FailedIcon />} title={words.failedTitle[reason](simulator.name)} text={(simulator.platform ? words.android.failedText : words.failedText)[reason]}>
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
export function SimulatorStage({ session, onChoose, covered, together, elements, marked }: { session: SessionInfo; together?: boolean; onChoose?: () => void; covered?: boolean; elements?: readonly ScreenElement[] | null; marked?: number | null }) {
  const simulator = useSessions((s) => s.simulators[session.id]);
  const count = useSessions((state) => simulatorsOf(Object.keys(state.simulators), sessionOfSimulator(session.id)).length);
  const act = useAct(session.id);
  const words = t.session.simulator;
  if (!simulator) return <Note><EmptyState halo="calm" icon={<PhoneIcon />} title={words.noneTitle} text={words.noneHere} /></Note>;
  if (simulator.phase === 'starting') return <Starting simulator={simulator} cancel={count > 1 && !placeOfSimulator(session.id) ? words.several.off(count) : words.cancel} onCancel={() => act({ kind: 'stop' })} />;
  if (simulator.phase === 'failed') return <Failed simulator={simulator} onRetry={() => act({ kind: 'start', udid: simulator.udid })} onChoose={onChoose} />;
  return <SimulatorScreen session={session} covered={covered} together={together} elements={elements ?? null} marked={marked ?? null} />;
}

/**
 * The screen, live only while someone can see it, since the host draws each of its frames for whoever watches. A video,
 * ten times lighter than the pictures (MJPEG) shown where the browser decodes none.
 */
function LivePicture({ sessionId, version, alt }: { sessionId: string; version: string; alt: string }) {
  const [pictures, setPictures] = useState(!playsLive);
  const linked = useSessions((s) => !!s.device);
  const quality = usePictureQuality((s) => askedQuality(linked, s));
  const screen = useRef<HTMLCanvasElement & HTMLImageElement>(null);
  // another quality is another video: one that failed is tried again
  useEffect(() => { setPictures(!playsLive); }, [quality]);
  useEffect(() => {
    const element = screen.current;
    if (!element) return;
    const address = `/simulator/${sessionId}/${pictures ? 'view' : 'live'}?v=${version}${quality === 'sharp' ? '' : `&quality=${quality}`}`;
    // a browser keeps an endless picture coming after its element is gone, unless told
    const show = () => {
      if (!pictures) return playLive(element, address, () => setPictures(true), usePictureQuality.getState().fallBehind, linked ? streamProof : undefined);
      element.src = address;
      return () => element.removeAttribute('src');
    };
    let hide = document.hidden ? null : show();
    const follow = () => {
      hide?.();
      hide = document.hidden ? null : show();
      if (document.hidden) usePictureQuality.getState().startAfresh();
    };
    document.addEventListener('visibilitychange', follow);
    return () => {
      document.removeEventListener('visibilitychange', follow);
      hide?.();
    };
  }, [sessionId, version, pictures, quality, linked]);
  return pictures ? <img ref={screen} className="cp-sim__picture" alt={alt} draggable={false} /> : <canvas ref={screen} className="cp-sim__picture" role="img" aria-label={alt} />;
}

/** The device's screen, live: a press touches it, a drag swipes, the wheel scrolls, and the keys typed while it has the focus go to it. */
function SimulatorScreen({ session, covered, together, elements, marked }: { session: SessionInfo; covered?: boolean; together?: boolean; elements: readonly ScreenElement[] | null; marked: number | null }) {
  const simulator = useSessions((s) => s.simulators[session.id]);
  const send = useSessions((s) => s.send);
  const drives = useCan('simulatorInput');
  const touchScreen = useMedia('(pointer: coarse)');
  const cursorShown = useSessions((s) => s.preferences.agentCursor);
  const pointing = usePointing((s) => s.browser === browserId(session.id, SIMULATOR_LANE)) && !outTarget;
  const stage = useRef<HTMLDivElement>(null);
  const touching = useRef<'touch' | 'pinch' | null>(null);
  const [fingers, setFingers] = useState<{ x: number; y: number } | null>(null);
  const lastMove = useRef(0);
  /** lifts the finger where it was, when the screen goes while it is pressed */
  const letGo = useRef<(() => void) | null>(null);
  useEffect(() => () => letGo.current?.(), []);
  const words = t.session.simulator;
  if (simulator?.phase !== 'live' || !simulator.size) return null;
  const { size, orientation, pointer } = simulator;
  const act = cursorShown && !pointing ? simulator.act : null;
  const turned = orientation === 'landscape_left';
  const ratio = turned ? size.height / size.width : size.width / size.height;
  const input = (event: SimulatorInput) => { if (drives) send({ t: 'simulatorInput', sessionId: session.id, input: event, ...(together ? { all: true } : {}) }); };
  const touch = (event: PointerEvent, type: 'begin' | 'move' | 'end') => {
    if (!stage.current || !touching.current) return;
    const at = screenFraction(stage.current.getBoundingClientRect(), event), { current: kind } = touching;
    letGo.current = type === 'end' ? null : () => input({ kind, type: 'end', ...at });
    if (touching.current === 'pinch') setFingers(type === 'end' ? null : at);
    input({ kind: touching.current, type, ...at });
  };
  const release = (event: PointerEvent) => {
    if (!touching.current) return;
    touch(event, 'end');
    touching.current = null;
  };
  const key = (event: KeyboardEvent) => {
    const typed = !drives || pointing || event.nativeEvent.isComposing ? null : keyInput(event);
    if (!typed) return;
    event.preventDefault();
    event.stopPropagation();
    input(typed);
  };
  return (
    <div
      className="cp-browser__screen cp-sim__screen" role="application" inert={covered} tabIndex={0} aria-label={drives ? words.view : words.watched} onKeyDown={key}
      onPaste={(event) => { const text = event.clipboardData.getData('text'); if (text && !pointing) { event.preventDefault(); input({ kind: 'text', text }); } }}
    >
      <div
        className="cp-sim__body" data-family={simulator.family} data-turned={turned} data-upright={!!simulator.platform} data-driven={!!act}
        style={{ '--ratio': ratio, '--driver': darkEnoughForWhite(tagColor(displayName(session))) } as CSSProperties}
      >
        <div
          ref={stage} className="cp-sim__stage"
          onPointerDown={(event) => {
            if (!event.isPrimary || event.button !== 0) return;
            event.preventDefault();
            event.currentTarget.closest<HTMLElement>('.cp-sim__screen')?.focus();
            event.currentTarget.setPointerCapture(event.pointerId);
            touching.current = pinches(event) ? 'pinch' : 'touch';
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
            const at = screenFraction(box, event);
            input({ kind: 'wheel', ...at, dx: event.deltaX / box.width, dy: event.deltaY / box.height });
            if (!pointing) return;
            usePointing.getState().moved();
            send({ t: 'simulator', sessionId: session.id, action: { kind: 'point', ...at, pick: false } });
          }}
          onContextMenu={(event) => event.preventDefault()}
        >
          <LivePicture sessionId={session.id} version={`${simulator.udid}-${simulator.since}`} alt={simulator.name} />
          {pointing && <PointingOverlay size={turned ? { width: size.height, height: size.width } : size} at={(event) => (stage.current ? screenFraction(stage.current.getBoundingClientRect(), event) : null)} onAsk={(at, pick) => send({ t: 'simulator', sessionId: session.id, action: { kind: 'point', ...at, pick } })} />}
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
      {drives && touchScreen && <TouchKeyboard onInput={input} />}
    </div>
  );
}

function TouchKeyboard({ onInput }: { onInput: (input: SimulatorInput) => void }) {
  const typed = useRef('');
  const label = t.session.simulator.keyboard;
  const forget = (field: HTMLInputElement) => { field.value = ''; typed.current = ''; };
  return (
    <label className="cp-sim__keyboard" title={label}>
      <KeyboardIcon />
      <input
        type="text" aria-label={label} autoCapitalize="none" autoComplete="off" autoCorrect="off" spellCheck={false}
        onPaste={(event) => event.stopPropagation()}
        onBlur={(event) => forget(event.currentTarget)}
        onChange={(event) => {
          const { erased, typed: text } = typedChange(typed.current, event.target.value);
          typed.current = event.target.value;
          for (let left = erased; left > 0; left--) onInput({ kind: 'key', key: 'Backspace' });
          if (text) onInput({ kind: 'text', text });
        }}
        onKeyDown={(event) => {
          event.stopPropagation();
          if (event.nativeEvent.isComposing) return;
          if (event.key === 'Enter') { event.preventDefault(); forget(event.currentTarget); onInput({ kind: 'key', key: 'Enter' }); }
          else if (event.key === 'Backspace' && !event.currentTarget.value) onInput({ kind: 'key', key: 'Backspace' });
        }}
      />
    </label>
  );
}
