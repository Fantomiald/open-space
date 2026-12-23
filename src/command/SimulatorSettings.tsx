import { type ChangeEvent, type FormEvent, type ReactNode, useCallback, useEffect, useId, useRef, useState } from 'react';
import type { SessionInfo } from '../../shared/protocol.ts';
import { sessionOfSimulator, SIMULATOR_BUTTONS, SIMULATOR_FOLDS, type SimulatorButton, type SimulatorState } from '../../shared/simulator.ts';
import { ALL_PERMISSIONS, ANSWERS, CITIES, type City, isRoute, MAX_MEDIA, openableUrl, placeOf, pushPayload, ROUTES, type SimulatorSettings, type SimulatorSettingsAction, TEXT_SIZES } from '../../shared/simulator-settings.ts';
import { Tooltip } from '../design/Tooltip.tsx';
import { t } from '../i18n/index.ts';
import { PINCH_KEY } from '../lib/platform.ts';
import { useSessions } from '../state/sessions.ts';
import { AppearanceIcon, BackIcon, BellIcon, CheckIcon, ChevronDownIcon, CloseIcon, ContrastIcon, FilmIcon, ImageIcon, LinkIcon, LockIcon, MoreIcon, OpenAppsIcon, PermissionIcon, PinchIcon, PipIcon, PlaceIcon, PlusIcon, PowerIcon, QuieterIcon, RemoveIcon, RotateDeviceIcon, SoundIcon, TextSizeIcon } from './Icons.tsx';
import { Segmented } from './Segmented.tsx';
import { chosenApp, focusOn, Tool, useKeptFocus } from './SimulatorApp.tsx';
import { ListSkeleton } from './Skeleton.tsx';
import { Switch } from './Switch.tsx';
import { uploadFile } from './useAttachments.ts';
import { useDismiss } from './useDismiss.ts';
import { useMenuBelow } from './useMenuBelow.ts';

/** How long the text size is held on its slider before the device takes it: each step redraws the whole of iOS. */
const SIZE_MS = 250;
const MEDIA_TYPES = '.jpg,.jpeg,.png,.heic,.gif,.mp4,.mov,.m4v';
const permissionsButton = (sessionId: string) => `simulator-permissions-${sessionId}`;

type Act = (action: SimulatorSettingsAction) => void;

function useSettingsAct(sessionId: string): Act {
  const send = useSessions((s) => s.send);
  return useCallback((action) => { send({ t: 'simulatorSettings', sessionId, action }); }, [send, sessionId]);
}

/** The app the permissions and the notifications are for: the one chosen in the bar, once built. */
function useTarget(id: string) {
  const app = useSessions((s) => s.simulatorApps[sessionOfSimulator(id)]);
  return { name: chosenApp(app)?.name ?? '', bundleId: app?.bundleId ?? null };
}

function Setting({ icon, name, hint, children, line }: { icon: ReactNode; name: string; hint?: string; children?: ReactNode; line?: ReactNode }) {
  return <li className="cp-sim__setting">{icon}<p>{name}{hint && <small>{hint}</small>}</p>{children}{line}</li>;
}

/** The device's settings, applied at once: its display, what it is made to believe, the app's permissions, its contents. */
export function SettingsPanel({ session, simulator, onBack, onNotify }: { session: SessionInfo; simulator: SimulatorState; onBack: () => void; onNotify: () => void }) {
  const words = t.session.simulator.settings;
  const act = useSettingsAct(session.id);
  const settings = useSessions((s) => s.simulatorSettings[session.id]);
  const live = useSessions((s) => s.connection === 'live');
  const { name: app, bundleId } = useTarget(session.id);
  const [asking, setAsking] = useState(false);
  useEffect(() => { if (live) act({ kind: 'read', ...(bundleId ? { bundleId } : {}) }); }, [live, bundleId, act]);
  if (!settings) return <><PanelHead title={words.title(simulator.name)} back={words.back} onBack={onBack} /><div className="cp-sim__settings"><ListSkeleton label={words.reading} /></div></>;
  const permissions = bundleId && settings.bundleId === bundleId ? settings.permissions : null;
  if (asking && bundleId && permissions) return <Permissions app={app} bundleId={bundleId} permissions={permissions} android={!!simulator.platform} act={act} onBack={() => { setAsking(false); focusOn(permissionsButton(session.id)); }} />;
  const answers = Object.values(permissions ?? {}), asksNone = !!permissions && !answers.length;
  return (
    <>
      <PanelHead title={words.title(simulator.name)} back={words.back} onBack={onBack} />
      <div className="cp-sim__settings">
        <h3>{words.display}</h3>
        <ul>
            <Setting icon={<AppearanceIcon />} name={words.appearance} hint={settings.appearance ? undefined : words.unavailable}>
              <Segmented label={words.appearance} value={settings.appearance} disabled={!settings.appearance} onChange={(value) => act({ kind: 'appearance', value })} items={[{ key: 'light', label: words.light }, { key: 'dark', label: words.dark }]} />
            </Setting>
          <TextSizeRow settings={settings} act={act} />
          <Setting icon={<ContrastIcon />} name={words.contrast} hint={settings.contrast === null ? words.unavailable : undefined}><Switch checked={!!settings.contrast} disabled={settings.contrast === null} label={words.contrast} onChange={(on) => act({ kind: 'contrast', on })} /></Setting>
        </ul>
        <h3>{words.simulate}</h3>
        <ul>
          <PlaceRow place={settings.place} routes={!simulator.platform} act={act} />
          {!simulator.platform && (
            <Setting icon={<BellIcon muted={false} />} name={words.notification} hint={bundleId ? words.sentTo(app) : words.noApp}>
              <button type="button" className="cp-button" data-size="small" disabled={!bundleId} onClick={onNotify}>{words.compose}</button>
            </Setting>
          )}
          <LinkRow act={act} />
          <MediaRow contacts={!simulator.platform} act={act} />
        </ul>
        <h3>{words.data}</h3>
        <ul>
            <Setting icon={<PermissionIcon />} name={words.permissions(app)} hint={!bundleId ? words.noApp : !permissions ? words.unavailable : asksNone ? words.asksNone : words.permissionsSummary(answers.filter((each) => each === 'granted').length, answers.filter((each) => each === 'denied').length)}>
              <button type="button" className="cp-button" data-size="small" id={permissionsButton(session.id)} disabled={!permissions || asksNone} onClick={() => setAsking(true)}>{words.set}</button>
            </Setting>
          <EraseRow owned={simulator.owned} act={act} />
        </ul>
      </div>
    </>
  );
}

function PanelHead({ title, back, onBack, children }: { title: string; back: string; onBack: () => void; children?: ReactNode }) {
  return <header className="cp-panel-view__head cp-browser__bar cp-sim__app"><Tool autoFocus label={back} icon={<BackIcon />} onClick={onBack} /><h3>{title}</h3>{children && <div className="cp-sim__tools">{children}</div>}</header>;
}

/** The size follows the finger, not the device's answers, until the slider rests and the device took it. */
function TextSizeRow({ settings, act }: { settings: SimulatorSettings; act: Act }) {
  const words = t.session.simulator.settings;
  const [held, setHeld] = useState<number | null>(null);
  const waiting = useRef<{ timer: number; send: () => void } | null>(null);
  const sizes = settings.sizes ?? TEXT_SIZES;
  const known = settings.textSize ? sizes.indexOf(settings.textSize) : -1;
  const shown = held ?? known, name = words.sizes[TEXT_SIZES.indexOf(sizes[shown])];
  useEffect(() => { if (!waiting.current) setHeld(null); }, [settings]);
  useEffect(() => () => waiting.current?.send(), []);
  const change = (event: ChangeEvent<HTMLInputElement>) => {
    const next = Number(event.target.value);
    const send = () => {
      window.clearTimeout(waiting.current?.timer);
      waiting.current = null;
      act({ kind: 'textSize', value: sizes[next] });
    };
    window.clearTimeout(waiting.current?.timer);
    waiting.current = { timer: window.setTimeout(send, SIZE_MS), send };
    setHeld(next);
  };
  return (
    <Setting icon={<TextSizeIcon />} name={words.textSize} hint={shown < 0 ? words.unavailable : name}>
      <span className="cp-sim__size"><span aria-hidden="true">A</span><input type="range" min={0} max={sizes.length - 1} value={Math.max(0, shown)} disabled={shown < 0} aria-label={words.textSize} aria-valuetext={name} onChange={change} /><span aria-hidden="true">A</span></span>
    </Setting>
  );
}

const cityAt = (place: string | null) => (Object.keys(CITIES) as City[]).find((city) => CITIES[city] === place);

/** Where the device is: a city, a route, or a point written by hand. */
function PlaceRow({ place, routes, act }: { place: string | null; routes: boolean; act: Act }) {
  const words = t.session.simulator.settings;
  const [open, setOpen] = useState(false);
  const [writing, setWriting] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  const button = useRef<HTMLButtonElement>(null);
  const menu = useRef<HTMLDivElement>(null);
  const close = useCallback(() => {
    if (menu.current?.contains(document.activeElement)) button.current?.focus();
    setOpen(false);
  }, []);
  useDismiss(open, box, close);
  useMenuBelow(open, button, menu);
  const city = cityAt(place);
  const shown = !place ? words.noPlace : city ? words.cities[city] : isRoute(place) ? words.routes[place as (typeof ROUTES)[number]] : place;
  const pick = (next: string | null) => { close(); setWriting(false); act({ kind: 'place', place: next }); };
  const item = (label: string, checked: boolean, onClick: () => void) => <button key={label} type="button" role="menuitemradio" aria-checked={checked} onClick={onClick}>{checked ? <CheckIcon /> : <span className="cp-sim__unchecked" />}{label}</button>;
  return (
    <Setting
      icon={<PlaceIcon />} name={words.place} hint={routes ? words.placeHint : words.placeHintPlain}
      line={writing && <LineField label={words.pointHint} start={place && !city && !isRoute(place) ? place : ''} submit={words.go} wrong={words.pointWrong} read={placeOf} onDone={(point) => act({ kind: 'place', place: point })} onClose={() => { setWriting(false); button.current?.focus(); }} />}
    >
      <div ref={box} className="cp-sim__more">
        <button ref={button} type="button" className="cp-button" data-size="small" aria-haspopup="menu" aria-expanded={open} aria-label={`${words.place}: ${shown}`} onClick={() => setOpen(!open)}>{shown}<ChevronDownIcon /></button>
        {open && (
          <div ref={menu} className="cp-detail__menu" popover="manual" role="menu" aria-label={words.place}>
            {(routes || !place) && item(words.noPlace, !place, () => pick(null))}
            {(Object.keys(CITIES) as City[]).map((each) => item(words.cities[each], each === city, () => pick(CITIES[each])))}
            {routes && ROUTES.map((route) => item(words.routes[route], route === place, () => pick(route)))}
            {item(words.point, !!place && !city && !isRoute(place), () => { close(); setWriting(true); })}
          </div>
        )}
      </div>
    </Setting>
  );
}

/** A field under its setting, sent once what it holds reads as it should. */
function LineField({ label, start, submit, wrong, read, onDone, onClose }: { label: string; start: string; submit: string; wrong: string; read: (text: string) => string | null; onDone: (value: string) => void; onClose: () => void }) {
  const [text, setText] = useState(start);
  const [refused, setRefused] = useState(false);
  const problem = useId();
  const send = (event: FormEvent) => {
    event.preventDefault();
    const value = read(text);
    setRefused(!value);
    if (value) onDone(value);
  };
  return (
    <>
      <form className="cp-sim__line" onSubmit={send} onKeyDown={(event) => { if (event.key === 'Escape') { event.stopPropagation(); onClose(); } }}>
        <input autoFocus value={text} aria-label={label} placeholder={label} aria-invalid={refused} aria-describedby={refused ? problem : undefined} onChange={(event) => { setText(event.target.value); setRefused(false); }} />
        <button type="submit" className="cp-button">{submit}</button>
      </form>
      {refused && <p id={problem} className="cp-sim__wrong" role="alert">{wrong}</p>}
    </>
  );
}

function LinkRow({ act }: { act: Act }) {
  const words = t.session.simulator.settings;
  const button = useRef<HTMLButtonElement>(null);
  const [writing, setWriting] = useState(false);
  return (
    <Setting icon={<LinkIcon />} name={words.link} hint={words.linkHint} line={writing && <LineField label={words.linkHint} start="" submit={words.openLink} wrong={words.linkWrong} read={openableUrl} onDone={(url) => act({ kind: 'open', url })} onClose={() => { setWriting(false); button.current?.focus(); }} />}>
      <button ref={button} type="button" aria-expanded={writing} className="cp-button" data-size="small" onClick={() => setWriting(!writing)}>{words.openLink}</button>
    </Setting>
  );
}

function MediaRow({ contacts, act }: { contacts: boolean; act: Act }) {
  const words = t.session.simulator.settings;
  const toast = useSessions((s) => s.toast);
  const input = useRef<HTMLInputElement>(null);
  const [adding, setAdding] = useState(false);
  const add = async (files: File[]) => {
    if (!files.length) return;
    if (files.length > MAX_MEDIA) toast('info', words.tooMany(MAX_MEDIA, files.length - MAX_MEDIA));
    setAdding(true);
    try {
      act({ kind: 'media', uploads: await Promise.all(files.slice(0, MAX_MEDIA).map((file) => uploadFile(file))) });
    } catch {
      toast('error', words.mediaFailed);
    } finally {
      setAdding(false);
    }
  };
  return (
    <Setting icon={<ImageIcon />} name={words.media} hint={words.mediaHint}>
      <input ref={input} type="file" multiple hidden accept={contacts ? `${MEDIA_TYPES},.vcf` : MEDIA_TYPES} onChange={(event) => { void add([...event.target.files ?? []]); event.target.value = ''; }} />
      <button type="button" className="cp-button" data-size="small" disabled={adding} onClick={() => input.current?.click()}><PlusIcon />{adding ? words.adding : words.add}</button>
    </Setting>
  );
}

function EraseRow({ owned, act }: { owned: boolean; act: Act }) {
  const words = t.session.simulator.settings;
  const [asking, setAsking] = useState(false);
  const row = useRef<HTMLSpanElement>(null);
  useKeptFocus(row, String(asking));
  return (
    <Setting icon={<RemoveIcon />} name={words.erase} hint={owned ? words.eraseHint : words.eraseElsewhere}>
      <span ref={row} className="cp-sim__choice">{asking ? (
        <>
          <button type="button" className="cp-button" data-size="small" autoFocus onClick={() => setAsking(false)}>{words.keep}</button>
          <button type="button" className="cp-button" data-size="small" data-variant="danger" onClick={() => { setAsking(false); act({ kind: 'erase' }); }}>{words.confirmErase}</button>
        </>
      ) : <button type="button" className="cp-button" data-size="small" disabled={!owned} onClick={() => setAsking(true)}>{words.eraseButton}</button>}</span>
    </Setting>
  );
}

function Permissions({ app, bundleId, permissions, android, act, onBack }: { app: string; bundleId: string; permissions: NonNullable<SimulatorSettings['permissions']>; android: boolean; act: Act; onBack: () => void }) {
  const words = t.session.simulator.settings;
  return (
    <>
      <PanelHead title={words.permissions(app)} back={words.backToSettings} onBack={onBack}><button type="button" className="cp-button" onClick={() => act({ kind: 'askAgain', bundleId })}>{words.askAll}</button></PanelHead>
      <p className="cp-sim__hint">{android ? words.permissionsNoteAndroid : words.permissionsNote}</p>
      <div className="cp-sim__settings">
        <ul>
          {ALL_PERMISSIONS.filter((permission) => permissions[permission]).map((permission) => (
            <li key={permission} className="cp-sim__setting">
              <p>{words.names[permission]}</p>
              <Segmented label={words.names[permission]} value={permissions[permission] ?? 'ask'} onChange={(answer) => act({ kind: 'permission', bundleId, permission, answer })} items={ANSWERS.map((key) => ({ key, label: words.answers[key] }))} />
            </li>
          ))}
        </ul>
      </div>
    </>
  );
}

const payloadOf = (title: string, body: string) => JSON.stringify({ aps: { alert: { title, body }, sound: 'default' } }, null, 2);

/** A notification for the app, under the screen where it shows: a title and a text, or the whole of its JSON. */
export function NotificationForm({ session, onClose }: { session: SessionInfo; onClose: () => void }) {
  const words = t.session.simulator.settings;
  const act = useSettingsAct(session.id);
  const { name: app, bundleId } = useTarget(session.id);
  const problem = useId();
  const [title, setTitle] = useState('');
  const [body, setBody] = useState('');
  const [json, setJson] = useState<string | null>(null);
  const [refused, setRefused] = useState(false);
  const send = (event: FormEvent) => {
    event.preventDefault();
    const payload = pushPayload(json ?? payloadOf(title, body));
    setRefused(!payload);
    if (payload && bundleId) act({ kind: 'notify', bundleId, payload });
  };
  return (
    <form className="cp-sim__form" aria-label={words.notifyTitle(app)} onSubmit={send}>
      <header><h3>{words.notifyTitle(app)}</h3><Tool label={words.close} icon={<CloseIcon />} onClick={onClose} /></header>
      {json === null ? (
        <>
          <label>{words.subject}<input autoFocus value={title} onChange={(event) => setTitle(event.target.value)} /></label>
          <label>{words.body}<input value={body} onChange={(event) => setBody(event.target.value)} /></label>
        </>
      ) : <label>{words.payload}<textarea autoFocus spellCheck={false} value={json} aria-invalid={refused} aria-describedby={refused ? problem : undefined} onChange={(event) => { setJson(event.target.value); setRefused(false); }} /></label>}
      {refused && <p id={problem} className="cp-sim__wrong" role="alert">{words.payloadWrong}</p>}
      <footer>
        <button type="submit" className="cp-button" data-variant="primary" disabled={!bundleId || (json === null && !title.trim() && !body.trim())}><BellIcon muted={false} />{words.send}</button>
        <button type="button" className="cp-button" onClick={() => { setRefused(false); setJson(json === null ? payloadOf(title, body) : null); }}>{json === null ? words.json : words.plain}</button>
      </footer>
    </form>
  );
}

const BUTTON_ICONS: Record<SimulatorButton, ReactNode> = { lock: <LockIcon />, appSwitcher: <OpenAppsIcon />, volumeUp: <SoundIcon muted={false} />, volumeDown: <QuieterIcon /> };

/** What the bar has no room for: the device's other buttons, how to pinch, and turning it off. */
export function MoreButtons({ id, session, off, together, onAdd, onPip }: { id: string; session: SessionInfo; off: string; together: boolean; onAdd?: () => void; onPip?: () => void }) {
  const words = t.session.simulator.settings;
  const send = useSessions((s) => s.send);
  const [open, setOpen] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  const button = useRef<HTMLButtonElement>(null);
  const menu = useRef<HTMLDivElement>(null);
  const close = useCallback(() => {
    if (menu.current?.contains(document.activeElement)) button.current?.focus();
    setOpen(false);
  }, []);
  useDismiss(open, box, close);
  useMenuBelow(open, button, menu);
  const fold = useSessions((s) => s.simulators[session.id]?.fold);
  const android = useSessions((s) => !!s.simulators[session.id]?.platform);
  const film = useSessions((s) => s.simulators[session.id]?.film);
  const press = (kind: SimulatorButton | 'stop', stays = false) => { send({ t: 'simulator', sessionId: session.id, action: { kind }, ...(together && kind !== 'stop' ? { all: true } : {}) }); if (!stays) close(); };
  return (
    <div ref={box} className="cp-sim__more">
      <Tooltip text={words.more}><button ref={button} id={id} type="button" className="cp-icon-button" data-size="small" aria-haspopup="menu" aria-expanded={open} aria-label={words.more} onClick={() => setOpen(!open)}><MoreIcon /></button></Tooltip>
      {open && (
        <div ref={menu} className="cp-detail__menu" popover="manual" role="menu" aria-label={words.more}>
          <button type="button" role="menuitem" onClick={() => { send({ t: 'simulator', sessionId: session.id, action: { kind: 'rotate' }, ...(together ? { all: true } : {}) }); close(); }}><RotateDeviceIcon />{t.session.simulator.rotate}</button>
          {!film && <button type="button" role="menuitem" onClick={() => { send({ t: 'simulator', sessionId: session.id, action: { kind: 'film' } }); close(); }}><FilmIcon />{t.session.simulator.film.start}</button>}
          {onPip && <button type="button" role="menuitem" onClick={() => { close(); onPip(); }}><PipIcon />{t.session.simulator.pip}</button>}
          {SIMULATOR_BUTTONS.map((kind) => <button key={kind} type="button" role="menuitem" className={android && kind === 'appSwitcher' ? 'cp-sim__narrow-item' : undefined} onClick={() => press(kind, kind === 'volumeUp' || kind === 'volumeDown')}>{BUTTON_ICONS[kind]}{words.buttons[kind]}</button>)}
          {fold && (
            <>
              <hr className="cp-list__menu-line" />
              <div className="cp-sim__folds" role="group" aria-label={words.fold}>
                {SIMULATOR_FOLDS.map((to) => <button key={to} type="button" role="menuitemradio" aria-checked={to === fold} onClick={() => { send({ t: 'simulator', sessionId: session.id, action: { kind: 'fold', to } }); close(); }}>{to === fold ? <CheckIcon /> : <span className="cp-sim__unchecked" />}{words.folds[to]}</button>)}
              </div>
              <hr className="cp-list__menu-line" />
            </>
          )}
          {onAdd && <button type="button" role="menuitem" onClick={() => { close(); onAdd(); }}><PlusIcon />{t.session.simulator.several.add}</button>}
          <button type="button" role="menuitem" onClick={() => press('stop')}><PowerIcon />{off}</button>
          <p className="cp-sim__pinch"><PinchIcon />{words.pinch}<span><kbd className="cp-kbd">{PINCH_KEY}</kbd>{words.drag}</span></p>
        </div>
      )}
    </div>
  );
}
