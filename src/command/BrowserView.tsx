import { useEffect, useMemo, useRef, useState, type CSSProperties, type KeyboardEvent, type PointerEvent, type ReactNode } from 'react';
import { browserId, CHROME_LANE, FORMATS, lanesOf, SHARED_LANE, shownFormat, type BrowserAction, type BrowserFormat, type BrowserInput, type BrowserState, type MouseButton } from '../../shared/browser.ts';
import { providerCan, type SessionInfo } from '../../shared/protocol.ts';
import { buildFeed } from '../state/feed.ts';
import { isRunning } from '../state/labels.ts';
import { darkEnoughForWhite, tagColor } from '../design/tag-colors.ts';
import { t } from '../i18n/index.ts';
import { IS_WINDOWS } from '../lib/platform.ts';
import { accountsBrowserOfLane, accountsLanes, browserActionOf, browserLanes, browserTool, keyboardLift, launchedByLooking, usedAccountsLane, modifiersOf, NO_ZOOM, pagePixels, pictureFraction, shownLane, testersAtWork, zoomAt, type Zoom } from '../state/browser.ts';
import { fileUrl, homeOf } from '../state/machines.ts';
import { formatClock } from '../lib/format.ts';
import { NodeText, RecheckButton } from './AgentCatalog.tsx';
import { useCan } from './useCan.ts';
import { pictureFile, usePointing } from '../state/pointing.ts';
import { useQuotes } from '../state/quotes.ts';
import { useSessions } from '../state/sessions.ts';
import { MoreIcon, PhoneIcon, ChevronLeftIcon, ChevronRightIcon, CloseIcon, CursorIcon, GlobeIcon, PipIcon, PointIcon, PowerIcon, RefreshIcon } from './Icons.tsx';
import { AwayNote, useReach } from './MachineBadge.tsx';
import { BrowserKeys, closePhoneKeyboard, type KeysHandle, typesInBrowser } from './BrowserKeys.tsx';
import { MenuButton, PreviewBar } from './PreviewBar.tsx';
import { EmptyState } from './PrefsRow.tsx';

const BUTTONS = ['left', 'middle', 'right'] as const;
/** pointer moves sent at most this often: enough for hovers, without flooding the socket */
const MOVE_EVERY_MS = 40;
/** how long an answer about the element under the pointer is waited for before asking again */
const ANSWER_MS = 1000;

/** Who works in a browser and with which Playwright tool: its view outlines the page and shows its cursor. */
export interface Driver { name: string; tool: string }

const NO_EVENTS: never[] = [];

/** Who works in the browser of `lane` right now: the session's agent in its own or the shared one, a tester in its own. */
export function useDriver(session: SessionInfo, lane: number): Driver | null {
  const events = useSessions((s) => s.logs[session.id] ?? NO_EVENTS);
  const running = isRunning(session);
  const { name, subagents } = session;
  return useMemo(() => {
    if (!running || lane === CHROME_LANE) return null;
    const own = lane === 0 || lane === SHARED_LANE;
    const tester = own ? null : subagents.find((agent) => agent.type === `browser-tester-${lane}`);
    if (!own && !tester) return null;
    const tool = browserTool(buildFeed(events).items, tester?.id ?? null);
    return tool ? { name: tester?.name ?? name, tool } : null;
  }, [events, running, lane, name, subagents]);
}


/**
 * The lanes of the session's browsers to pick from (its own always, that of the user's accounts with it), each with its
 * name and whether its tester is at work. `liveOnly`: the browsers whose page Snowkite shows live, without the user's Chrome.
 */
export function useLanes(session: SessionInfo, liveOnly = false) {
  const lanes = useSessions((s) => lanesOf(Object.keys(s.browsers), session.id).join(','));
  const used = usedAccountsLane(useAccountsBrowser(session));
  const accounts = accountsLanes(!!session.untrusted, useSessions((s) => homeOf(s, session).browserAvailable)).filter((lane) => lane !== CHROME_LANE || (!liveOnly && providerCan(session.provider, 'chrome')));
  const running = lanes ? lanes.split(',').map(Number) : [];
  const atWork = testersAtWork(session.subagents);
  const words = t.session.browser;
  return browserLanes(running, accounts).map((lane) => ({
    lane,
    name: lane === SHARED_LANE ? words.shared : lane === CHROME_LANE ? words.chrome : lane ? words.tester(lane) : words.own,
    title: lane === SHARED_LANE ? words.sharedTitle : lane === CHROME_LANE ? words.chromeTitle : lane ? undefined : words.ownTitle,
    running: running.includes(lane) || (lane === CHROME_LANE && !!session.chrome),
    live: atWork.includes(lane),
    current: accounts.includes(lane) && lane === used,
  }));
}

/** The browser of the user's accounts the session uses: its own choice, else the setting's. */
const useAccountsBrowser = (session: SessionInfo) => useSessions((s) => session.accountsBrowser ?? homeOf(s, session).preferences?.accountsBrowser ?? s.preferences.accountsBrowser);

const tabTitle = (title: string) => (title && title !== 'about:blank' ? title : t.session.browser.untitled);

/** The session's browsers as buttons, the one shown pressed. */
export function LanePicker({ lanes, shown, onPick }: { lanes: ReturnType<typeof useLanes>; shown: number | null; onPick: (lane: number) => void }) {
  return lanes.map((each) => (
    <button key={each.lane} type="button" role="tab" aria-selected={each.lane === shown} data-off={!each.running} data-live={each.live} data-current={each.current} title={each.current ? `${each.title} · ${t.session.browser.inUse}` : each.title} onClick={() => onPick(each.lane)}>{each.name}</button>
  ));
}

/** The screen the browser's pages lay out for: a computer's (1920 × 1080) or a phone's. */
export function FormatSwitch({ session, lane, format }: { session: SessionInfo; lane: number; format: BrowserFormat | undefined }) {
  const send = useSessions((s) => s.send);
  const words = t.session.browser;
  const pick = (next: BrowserFormat) => send({ t: 'browser', sessionId: session.id, lane, action: { kind: 'format', format: next } });
  return (
    <button type="button" className="cp-browser__format" aria-pressed={format === 'mobile'} title={format === 'mobile' ? words.mobileTitle : words.desktopTitle} disabled={!format} onClick={() => pick(format === 'mobile' ? 'desktop' : 'mobile')}>{words.mobile}</button>
  );
}

/**
 * The session's browsers in place of its thread: its own, and one per tester it launched (a sub-agent with a browser of
 * its own), picked above the page. Its own is shown unless the user picks another.
 */
export function BrowserView({ session, message }: { session: SessionInfo; message?: MessageField }) {
  const lanes = useLanes(session);
  const chosen = useSessions((s) => s.browserLanes[session.id] ?? 0);
  const showLane = useSessions((s) => s.showBrowserLane);
  const running = lanes.filter((each) => each.running).map((each) => each.lane);
  const accounts = lanes.filter((each) => accountsBrowserOfLane(each.lane) !== null).map((each) => each.lane);
  const lane = shownLane(chosen, running, accounts);
  // the row comes with the other browser's pane: the name shown is brought back in sight, and keeps the keyboard if picked
  const row = useRef<HTMLDivElement>(null);
  const picked = useRef(false);
  useEffect(() => {
    const name = row.current?.querySelector<HTMLElement>('[aria-selected="true"]');
    name?.scrollIntoView({ block: 'nearest', inline: 'nearest' });
    if (picked.current) name?.focus();
    picked.current = false;
  }, [lane]);
  const pick = (each: number) => {
    picked.current = each !== lane;
    showLane(session.id, each);
  };
  const picker = (
    <>
      {lanes.length > 1 && (
        <div ref={row} className="cp-browser__lanes" role="tablist" aria-label={t.session.browser.lanes}>
          <LanePicker lanes={lanes} shown={lane} onPick={pick} />
        </div>
      )}
      {accounts.includes(lane) && <AccountsSwitch session={session} lane={lane} />}
    </>
  );
  if (lane === CHROME_LANE) return <ChromePane session={session}>{picker}</ChromePane>;
  return <BrowserPane key={lane} session={session} lane={lane} message={message}>{picker}</BrowserPane>;
}

/**
 * Over a browser of the user's accounts the session does not use: which one it uses, and the button that switches it to
 * this one (its process is released and its next message starts with it, see SessionManager.switchBrowsers).
 */
function AccountsSwitch({ session, lane }: { session: SessionInfo; lane: number }) {
  const send = useSessions((s) => s.send);
  const used = useAccountsBrowser(session);
  const shown = accountsBrowserOfLane(lane);
  const switches = useCan('accountsBrowser', session);
  const words = t.session.browser;
  if (!switches || !shown || shown === used) return null;
  return (
    <div className="cp-browser__switch">
      <span>{used === 'chrome' ? words.usesChrome : words.usesShared}</span>
      <button type="button" className="cp-button" data-size="small" onClick={() => send({ t: 'accountsBrowser', sessionId: session.id, browser: shown })}>{words.useHere}</button>
    </div>
  );
}

/**
 * The user's own Chrome, which Snowkite does not show live (the session drives it through Claude in Chrome): the page
 * its agent last worked on there, and the last screenshot it took, as its calls tell them (SessionInfo.chrome).
 */
function ChromePane({ session, children }: { session: SessionInfo; children: ReactNode }) {
  const words = t.session.browser;
  const seen = session.chrome;
  const picture = seen?.picture;
  return (
    <section className="cp-panel-view cp-browser" aria-label={words.chrome}>
      <PreviewBar>
        <div className="cp-browser__address" data-readonly="true">
          <span className="cp-browser__page" title={seen?.url}>{seen ? seen.url : words.chromeIdle}</span>
        </div>
        {seen && <time className="cp-browser__seen" dateTime={new Date(seen.at).toISOString()}>{formatClock(seen.at)}</time>}
      </PreviewBar>
      {children}
      <div className="cp-browser__screen">
        {picture
          ? <img className="cp-browser__picture" src={fileUrl(session.id, `/attachments/${picture.name}`)} alt={seen?.title ?? ''} draggable={false} />
          : <div className="cp-browser__note"><p>{seen ? words.chromeNoPicture : words.chromeEmpty}</p></div>}
      </div>
      <p className="cp-browser__caption">{picture && picture.url !== seen?.url ? words.chromeOlderPicture(picture.url, formatClock(picture.at)) : words.chromeCaption}</p>
    </section>
  );
}

/** Why the session's agent cannot drive the browser shown: its computer has a Chrome, and no recent Node. The page below stays the user's. */
function NodeNote({ session, lane }: { session: SessionInfo; lane: number }) {
  const lacking = useSessions((s) => { const home = homeOf(s, session); return home.browserAvailable && home.needsNode.includes('browser'); });
  const machine = useSessions((s) => (session.machine ? (s.machines[session.machine]?.name ?? session.machine) : null));
  const reach = useReach(session.machine);
  const checks = useCan('checkSetup');
  const words = t.session.browser;
  if (!lacking || reach === null || (lane !== 0 && lane !== SHARED_LANE)) return null;
  return (
    <div className="cp-browser__switch">
      <span role="status"><NodeText text={machine === null ? words.needsNode : words.needsNodeOn(machine)} /></span>
      {checks && machine === null && <RecheckButton size="small" />}
    </div>
  );
}

/** One browser of the session with its address bar, its tabs and the page. */
/** The message being written where the browser is shown, to which an element of its page is joined. */
export interface MessageField { field: string; attach: (file: File) => number | undefined }

export function usePicked(session: SessionInfo, lane: number, message: MessageField | undefined, nothing: string) {
  const id = browserId(session.id, lane);
  const picked = usePointing((s) => (s.picked?.browser === id ? s.picked : null));
  const written = useRef(message);
  useEffect(() => { written.current = message; });
  useEffect(() => () => { if (usePointing.getState().browser === id) usePointing.getState().stop(); }, [id]);
  useEffect(() => {
    if (!picked) return;
    usePointing.getState().taken();
    const { element } = picked;
    const { toast, fillDraft } = useSessions.getState();
    const to = written.current;
    if (!to) return;
    if (!element?.text) { toast('error', nothing); return; }
    const file = pictureFile(element, t.session.browser.elementPicture);
    const picture = file ? to.attach(file) : undefined;
    useQuotes.getState().quote(to.field, { text: element.text, element: element.label, ...(picture !== undefined && { picture }) });
    fillDraft(to.field, '');
  }, [picked, nothing]);
}

function BrowserPane({ session, lane, message, children }: { session: SessionInfo; lane: number; message: MessageField | undefined; children: ReactNode }) {
  const send = useSessions((s) => s.send);
  const browser = useSessions((s) => s.browsers[browserId(session.id, lane)]);
  const available = useSessions((s) => homeOf(s, session).browserAvailable);
  const openPip = useSessions((s) => s.openPip);
  const words = t.session.browser;
  const tab = browser?.tabs.find((each) => each.id === browser.active);
  const [address, setAddress] = useState('');
  const [typing, setTyping] = useState(false);
  useEffect(() => { if (!typing) setAddress(tab && tab.url !== 'about:blank' ? tab.url : ''); }, [tab, typing]);
  const act = (action: BrowserAction) => send({ t: 'browser', sessionId: session.id, lane, action });
  // a linked phone watches the page, it does not drive the browser (server/src/devices/linked/device_scope.rs)
  const drives = useCan('browser', session);
  const pagesOpen = browser?.tabs ?? [];
  const points = useCan('pointElement', session) && !!message;
  const pointing = usePointing((s) => s.browser === browserId(session.id, lane));
  const { start: startPointing, stop: stopPointing } = usePointing.getState();
  usePicked(session, lane, message, words.pointedNothing);

  return (
    <section className="cp-panel-view cp-browser" aria-label={words.label}>
      <PreviewBar>
        {!drives ? (
          <div className="cp-browser__address" data-readonly="true">
            <span className="cp-browser__page" title={tab?.url}>{tab?.title || tab?.url || words.addressPlaceholder}</span>
          </div>
        ) : <>
        <div className="cp-browser__nav">
          <button type="button" className="cp-icon-button" data-size="small" aria-label={words.back} title={words.back} disabled={!browser} onClick={() => act({ kind: 'back' })}><ChevronLeftIcon /></button>
          <button type="button" className="cp-icon-button" data-size="small" aria-label={words.forward} title={words.forward} disabled={!browser} onClick={() => act({ kind: 'forward' })}><ChevronRightIcon /></button>
          <button type="button" className="cp-icon-button" data-size="small" aria-label={words.reload} title={words.reload} disabled={!browser} onClick={() => act({ kind: 'reload' })}><RefreshIcon /></button>
        </div>
        <form className="cp-browser__address" onSubmit={(event) => { event.preventDefault(); if (address.trim()) act({ kind: 'navigate', url: address }); setTyping(false); event.currentTarget.querySelector('input')?.blur(); }}>
          <label className="cp-sr-only" htmlFor={`browser-address-${session.id}`}>{words.address}</label>
          <input
            id={`browser-address-${session.id}`} value={address} placeholder={words.addressPlaceholder} spellCheck={false} autoComplete="off" disabled={!available}
            onChange={(event) => setAddress(event.target.value)} onFocus={(event) => { setTyping(true); event.target.select(); }} onBlur={() => setTyping(false)}
            onKeyDown={(event) => { if (event.key === 'Escape') { event.stopPropagation(); event.currentTarget.blur(); } }}
          />
        </form>
        </>}
        {points && <button type="button" className="cp-icon-button" data-size="small" aria-label={words.point} title={words.point} aria-pressed={pointing} disabled={!tab || tab.url === 'about:blank'} onClick={() => (pointing ? stopPointing() : startPointing(browserId(session.id, lane)))}><PointIcon /></button>}
        {pagesOpen.length > 1 && <MenuButton label={words.tabs} icon={<span className="cp-browser__count">{pagesOpen.length}</span>} items={[
          ...pagesOpen.map((each) => ({ label: tabTitle(each.title), icon: <GlobeIcon />, checked: each.id === browser?.active, run: () => act({ kind: 'tab', id: each.id }) })),
          ...(tab ? [{ label: words.closeTab(tabTitle(tab.title)), icon: <CloseIcon />, apart: true, run: () => act({ kind: 'closeTab', id: tab.id }) }] : []),
        ]} />}
        <MenuButton label={words.more} icon={<MoreIcon />} items={[
          ...(drives && browser ? [{ label: words.mobile, icon: <PhoneIcon />, checked: shownFormat(browser) === 'mobile', run: () => act({ kind: 'format', format: shownFormat(browser) === 'mobile' ? 'desktop' : 'mobile' }) }] : []),
          { label: words.pip, icon: <PipIcon />, disabled: !available, run: () => openPip({ sessionId: session.id, lane }) },
          ...(drives && browser ? [{ label: words.close, icon: <PowerIcon />, danger: true, run: () => act({ kind: 'stop' }) }] : []),
        ]} />
      </PreviewBar>
      <NodeNote session={session} lane={lane} />
      {children}
      <BrowserScreen session={session} lane={lane} />
    </section>
  );
}

/**
 * The page of one browser of the session as its pictures come (server/drivers/src/browser/), and the user's clicks, scrolls and
 * keys passed on to it. The same browser its Playwright tools drive, so both see what the other does.
 */
export function BrowserScreen({ session, lane }: { session: SessionInfo; lane: number }) {
  const driver = useDriver(session, lane);
  const pointing = usePointing((s) => s.browser === browserId(session.id, lane));
  const cursorShown = useSessions((s) => s.preferences.agentCursor);
  const send = useSessions((s) => s.send);
  const browser = useSessions((s) => s.browsers[browserId(session.id, lane)]);
  const available = useSessions((s) => homeOf(s, session).browserAvailable);
  const words = t.session.browser;
  const tab = browser?.tabs.find((each) => each.id === browser.active);
  // a browser seen running then closed: its picture stream is over, it comes back on demand
  const [seen, setSeen] = useState(false);
  const [generation, setGeneration] = useState(0);
  useEffect(() => { if (browser) setSeen(true); }, [browser]);
  // a machine's: its picture stream ends with the link, and is asked again once it is back
  const reach = useReach(session.machine);
  const machineName = useSessions((s) => (session.machine ? (s.machines[session.machine]?.name ?? session.machine) : null));
  const stream = reach ? `${generation}.${reach}` : String(generation);
  // a tester's browser is only ever launched by the tester
  const closed = (seen || !launchedByLooking(lane)) && !browser;
  const picture = useRef<HTMLImageElement>(null);
  const lastMove = useRef(0);
  const pressed = useRef<MouseButton>('none');
  const keys = useRef<KeysHandle>(null);
  const screen = useRef<HTMLDivElement>(null);
  const [hold, setHold] = useState<{ height: number; point: number } | null>(null);
  const [lift, setLift] = useState(0);
  const typingHere = hold !== null;
  const [zoom, setZoom] = useState<Zoom>(NO_ZOOM);
  const zoomNow = useRef(zoom);
  zoomNow.current = zoom;
  // the fingers on the view: one taps (a click) or slides (a scroll of the page), two zoom and move the view
  const fingers = useRef(new Map<number, { x: number; y: number }>());
  const gesture = useRef<{ mode: 'tap' | 'scroll' | 'pinch' | 'done'; from: { x: number; y: number }; distance: number; zoom: Zoom; scroll: { x: number; y: number } }>({ mode: 'done', from: { x: 0, y: 0 }, distance: 1, zoom: NO_ZOOM, scroll: { x: 0, y: 0 } });

  // a linked phone's clicks and keys stay with it: it only watches
  const drives = useCan('browserInput', session);
  const input = (event: BrowserInput) => { if (drives) send({ t: 'browserInput', sessionId: session.id, lane, input: event }); };
  const point = (event: { clientX: number; clientY: number }) => {
    const image = picture.current;
    return image ? pictureFraction(image.getBoundingClientRect(), { width: image.naturalWidth, height: image.naturalHeight }, { x: event.clientX, y: event.clientY }) : null;
  };
  const local = (at: { x: number; y: number }) => {
    const box = screen.current?.getBoundingClientRect();
    return box ? { x: at.x - box.left, y: at.y - box.top + lift } : at;
  };
  const viewSize = () => { const box = screen.current?.getBoundingClientRect(); return { width: box?.width ?? 0, height: hold?.height ?? box?.height ?? 0 }; };
  const mouse = (event: { clientX: number; clientY: number; altKey: boolean; ctrlKey: boolean; metaKey: boolean; shiftKey: boolean }, type: 'mousePressed' | 'mouseReleased' | 'mouseMoved', button: MouseButton, clicks: number) => {
    const at = point(event);
    if (at) input({ kind: 'mouse', type, ...at, button, clicks, modifiers: modifiersOf(event) });
  };
  const press = (name: string) => { for (const type of ['keyDown', 'keyUp'] as const) input({ kind: 'key', type, key: name, code: name, modifiers: 0 }); };

  const key = (event: KeyboardEvent<HTMLDivElement>, type: 'keyDown' | 'keyUp') => {
    if (event.key === 'Unidentified' || event.nativeEvent.isComposing) return;
    // ⌘V (Ctrl+V on Windows) comes as a paste event, with the text of the computer's clipboard
    if ((event.metaKey || (IS_WINDOWS && event.ctrlKey)) && event.key.toLowerCase() === 'v') return;
    event.preventDefault();
    event.stopPropagation();
    input({ kind: 'key', type, key: event.key, code: event.code, modifiers: modifiersOf(event) });
  };
  const reopen = () => { setSeen(false); setGeneration(generation + 1); };
  // what stands in place of the page: the machine away, no Chrome on the session's computer, the browser closed
  const note = ((): ReactNode => {
    if (reach === null) return <AwayNote machine={session.machine} className="cp-browser__note" />;
    if (!available) return <p className="cp-browser__note">{machineName === null ? words.missing : t.focus.machineNoChrome(machineName)}</p>;
    if (!closed) return null;
    return (
      <div className="cp-browser__note">
        <p>{words.closed}</p>
        {lane === 0 && <button type="button" className="cp-button" onClick={reopen}>{words.reopen}</button>}
      </div>
    );
  })();

  // a trackpad's pinch comes as a wheel with Ctrl: it zooms the view around the pointer instead of scrolling the page
  useEffect(() => {
    const view = screen.current;
    if (!view) return;
    const pinch = (event: WheelEvent) => {
      if (!event.ctrlKey) return;
      event.preventDefault();
      const now = zoomNow.current;
      setZoom(zoomAt(now, now.scale * Math.exp(-event.deltaY * 0.01), local({ x: event.clientX, y: event.clientY }), viewSize()));
    };
    view.addEventListener('wheel', pinch, { passive: false });
    return () => view.removeEventListener('wheel', pinch);
  });

  useEffect(() => {
    const view = screen.current;
    if (!view || !hold) { setLift(0); return; }
    const visual = window.visualViewport;
    const measure = () => {
      const box = view.getBoundingClientRect();
      const visible = Math.min(box.bottom, visual ? visual.offsetTop + visual.height : window.innerHeight) - box.top;
      if (visible > 0) setLift((now) => keyboardLift(hold.point, now, visible, hold.height));
    };
    const sizes = new ResizeObserver(measure);
    sizes.observe(view);
    visual?.addEventListener('resize', measure);
    visual?.addEventListener('scroll', measure);
    return () => { sizes.disconnect(); visual?.removeEventListener('resize', measure); visual?.removeEventListener('scroll', measure); };
  }, [hold]);
  const paste = () => { void navigator.clipboard.readText().then((text) => { if (text) input({ kind: 'text', text }); }, () => {}); };

  const touchDown = (event: PointerEvent<HTMLDivElement>) => {
    fingers.current.set(event.pointerId, { x: event.clientX, y: event.clientY });
    const all = [...fingers.current.values()];
    if (all.length === 1) gesture.current = { ...gesture.current, mode: 'tap', from: all[0], scroll: { x: 0, y: 0 } };
    else if (all.length === 2) {
      const [a, b] = all;
      gesture.current = { ...gesture.current, mode: 'pinch', from: local({ x: (a.x + b.x) / 2, y: (a.y + b.y) / 2 }), distance: Math.hypot(a.x - b.x, a.y - b.y) || 1, zoom: zoomNow.current };
    }
  };
  const touchMove = (event: PointerEvent<HTMLDivElement>) => {
    const before = fingers.current.get(event.pointerId);
    if (!before) return;
    const now = { x: event.clientX, y: event.clientY };
    fingers.current.set(event.pointerId, now);
    const state = gesture.current;
    if (state.mode === 'tap' && Math.hypot(now.x - state.from.x, now.y - state.from.y) > 8) state.mode = 'scroll';
    if (state.mode === 'scroll') {
      const image = picture.current;
      const ratio = image ? pagePixels(image.getBoundingClientRect(), { width: image.naturalWidth, height: image.naturalHeight }) : 1;
      state.scroll = { x: state.scroll.x - (now.x - before.x) * ratio, y: state.scroll.y - (now.y - before.y) * ratio };
      if (event.timeStamp - lastMove.current < MOVE_EVERY_MS) return;
      lastMove.current = event.timeStamp;
      const at = point({ clientX: now.x, clientY: now.y });
      if (at) input({ kind: 'wheel', ...at, dx: state.scroll.x, dy: state.scroll.y });
      state.scroll = { x: 0, y: 0 };
    } else if (state.mode === 'pinch' && fingers.current.size === 2) {
      const [a, b] = [...fingers.current.values()];
      const middle = local({ x: (a.x + b.x) / 2, y: (a.y + b.y) / 2 });
      const scale = (state.zoom.scale * Math.hypot(a.x - b.x, a.y - b.y)) / state.distance;
      setZoom(zoomAt(state.zoom, scale, state.from, viewSize(), { x: middle.x - state.from.x, y: middle.y - state.from.y }));
    }
  };
  const touchUp = (event: PointerEvent<HTMLDivElement>, cancelled: boolean) => {
    if (!fingers.current.delete(event.pointerId)) return;
    const state = gesture.current;
    if (state.mode === 'tap' && !cancelled) {
      mouse(event, 'mousePressed', 'left', 1);
      mouse(event, 'mouseReleased', 'left', 1);
      if (!drives || !point(event)) closePhoneKeyboard();
      else {
        keys.current?.open();
        if (typesInBrowser()) setHold({ height: viewSize().height, point: local({ x: event.clientX, y: event.clientY }).y });
      }
    }
    state.mode = 'done';
  };

  return (
    // focusable, so the keys typed while it is in focus go to the page
    <div
      ref={screen} className="cp-browser__screen" role="application" tabIndex={0} aria-label={words.view} data-driving={!!driver}
      onKeyDown={(event) => key(event, 'keyDown')} onKeyUp={(event) => key(event, 'keyUp')}
      onPaste={(event) => { const text = event.clipboardData.getData('text'); if (text) { event.preventDefault(); input({ kind: 'text', text }); } }}
    >
      {note ?? (
          <>
            <div
              className="cp-browser__zoom" style={{ '--zoom': zoom.scale, '--zoom-x': `${zoom.x}px`, '--zoom-y': `${zoom.y - lift}px`, ...(hold ? { '--held-height': `${hold.height}px` } : {}) } as CSSProperties}
              onPointerDown={(event) => {
                event.preventDefault();
                event.currentTarget.setPointerCapture(event.pointerId);
                if (event.pointerType !== 'mouse') { touchDown(event); return; }
                event.currentTarget.parentElement?.focus();
                pressed.current = BUTTONS[event.button] ?? 'left';
                mouse(event, 'mousePressed', pressed.current, event.detail || 1);
              }}
              onPointerUp={(event) => {
                if (event.pointerType !== 'mouse') { touchUp(event, false); return; }
                mouse(event, 'mouseReleased', pressed.current, event.detail || 1);
                pressed.current = 'none';
              }}
              onPointerCancel={(event) => { if (event.pointerType !== 'mouse') touchUp(event, true); }}
              onPointerMove={(event) => {
                if (event.pointerType !== 'mouse') { touchMove(event); return; }
                if (event.timeStamp - lastMove.current < MOVE_EVERY_MS) return;
                lastMove.current = event.timeStamp;
                mouse(event, 'mouseMoved', pressed.current, 0);
              }}
              onWheel={(event) => { if (event.ctrlKey) return; const at = point(event); if (at) input({ kind: 'wheel', ...at, dx: event.deltaX, dy: event.deltaY }); }}
              onTouchEnd={(event) => event.preventDefault()}
              onContextMenu={(event) => event.preventDefault()}
            >
              <img key={stream} ref={picture} className="cp-browser__picture" src={fileUrl(session.id, `/browser/${session.id}/view?lane=${lane}&v=${stream}`)} alt={tab?.title ?? ''} draggable={false} />
              {driver && cursorShown && !pointing && <DriverOverlay driver={driver} browser={browser} />}
              {pointing && <PointingOverlay size={browser?.size ?? FORMATS[browser?.format ?? 'desktop']} at={point} onAsk={(at, pick) => send({ t: 'pointElement', sessionId: session.id, lane, ...at, pick })} />}
            </div>
            {typingHere && !!navigator.clipboard?.readText && <button type="button" className="cp-button cp-browser__paste" onMouseDown={(event) => event.preventDefault()} onClick={paste}>{words.paste}</button>}
            {zoom.scale > 1 && <button type="button" className="cp-button cp-browser__unzoom" aria-label={words.resetZoom} title={words.resetZoom} onClick={() => setZoom(NO_ZOOM)}>{Math.round(zoom.scale * 100)} %</button>}
            {drives && <BrowserKeys ref={keys} browser={browser} onPress={press} onText={(text) => input({ kind: 'text', text })} onOpen={(open) => { if (!open) setHold(null); }} />}
            {!browser && <div className="cp-browser__blank"><EmptyState halo="busy" icon={<GlobeIcon />} title={words.starting} /></div>}
            {browser && (!tab || tab.url === 'about:blank') && <div className="cp-browser__blank"><EmptyState halo="calm" icon={<GlobeIcon />} title={words.blankTitle} text={words.blankText} /></div>}
          </>
      )}
    </div>
  );
}

/** Over the page while an element is pointed at: the one under the pointer is outlined, a click picks it, Escape gives up. */
export function PointingOverlay({ size, at, onAsk }: { size: { width: number; height: number }; at: (event: { clientX: number; clientY: number }) => { x: number; y: number } | null; onAsk: (at: { x: number; y: number }, pick: boolean) => void }) {
  const over = usePointing((s) => s.over);
  const last = useRef(0);
  useEffect(() => {
    const leave = (event: globalThis.KeyboardEvent) => {
      if (event.key !== 'Escape') return;
      event.preventDefault();
      event.stopPropagation();
      usePointing.getState().stop();
    };
    window.addEventListener('keydown', leave, true);
    return () => window.removeEventListener('keydown', leave, true);
  }, []);
  const ask = (event: PointerEvent<HTMLDivElement>, pick: boolean) => {
    event.stopPropagation();
    const now = event.timeStamp;
    if (!pick && (usePointing.getState().asking ? now - last.current < ANSWER_MS : now - last.current < MOVE_EVERY_MS)) return;
    const point = at(event);
    if (!point) return;
    last.current = now;
    usePointing.getState().asked();
    onAsk(point, pick);
  };
  const box = over?.box;
  return (
    <div className="cp-browser__pointing" onPointerDown={(event) => { event.preventDefault(); event.stopPropagation(); }} onPointerMove={(event) => ask(event, false)} onPointerUp={(event) => ask(event, true)}>
      <div className="cp-browser__stage" style={{ '--ratio': size.width / size.height } as CSSProperties}>
        {box && (
          <div className="cp-browser__element" data-low={box.y < 0.05 || undefined} style={{ '--x': `${box.x * 100}%`, '--y': `${box.y * 100}%`, '--width': `${box.width * 100}%`, '--height': `${box.height * 100}%` } as CSSProperties}>
            <span>{over.label}</span>
          </div>
        )}
      </div>
    </div>
  );
}

/**
 * The agent at work in the page, as over the user's Chrome with Claude in Chrome: an outline in its colour, and its
 * cursor gliding to each point its mouse goes to, with what it does next to it.
 */
function DriverOverlay({ driver, browser }: { driver: Driver; browser: BrowserState | undefined }) {
  const words = t.session.browser;
  const size = browser?.size ?? FORMATS[browser?.format ?? 'desktop'], pointer = browser?.pointer;
  const style = { '--driver': darkEnoughForWhite(tagColor(driver.name)), '--ratio': size.width / size.height } as CSSProperties;
  return (
    <div className="cp-browser__driver" style={style} aria-hidden>
      {/* the picture's own box (it is contained in the screen): the outline goes round the page, the cursor lands on it */}
      <div className="cp-browser__stage">
        {pointer && (
          <div className="cp-browser__cursor" style={{ '--pointer-x': `${pointer.x * 100}%`, '--pointer-y': `${pointer.y * 100}%` } as CSSProperties}>
            {pointer.clicks > 0 && <span key={pointer.clicks} className="cp-browser__ripple" />}
            <CursorIcon />
            <span className="cp-browser__action">{words.actions[browserActionOf(driver.tool)] ?? words.acting}</span>
          </div>
        )}
      </div>
    </div>
  );
}
