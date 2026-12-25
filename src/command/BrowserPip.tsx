import { useEffect, useRef, useState, type PointerEvent as ReactPointerEvent } from 'react';
import { browserId, lanesOf, sessionOfBrowser, shownFormat } from '../../shared/browser.ts';
import type { SessionInfo } from '../../shared/protocol.ts';
import { t } from '../i18n/index.ts';
import { readPreference, writePreference } from '../lib/preferences.ts';
import { closePhoneKeyboard, typesInBrowser } from './BrowserKeys.tsx';
import { fitPip, PIP_MARGIN, placePip, resizePip, showsPage } from '../state/pip.ts';
import type { Box } from '../state/room-frame.ts';
import { showsBrowser, useSessions } from '../state/sessions.ts';
import type { Edge } from '../state/windows.ts';
import { BrowserScreen, FormatSwitch, LanePicker, useLanes } from './BrowserView.tsx';
import { boxVariables, floatingSurface } from './boxes.ts';
import { SIMULATOR_LANE } from '../../shared/simulator.ts';
import { SimulatorStage } from './SimulatorView.tsx';
import { FreeHandles } from './FreeHandles.tsx';
import { ChevronDownIcon, ChevronUpIcon, CloseIcon, PopOutIcon, PutBackIcon } from './Icons.tsx';
import { OutControls } from './OutControls.tsx';
import { INTERACTIVE } from './useWindowDrag.ts';
import { displayName } from '../state/queue.ts';

/** how far a press on its title bar goes before it carries the window rather than clicking a name */
const CARRY_AFTER = 4;
const abovePhoneKeyboard = (box: Box): Box => {
  const surface = floatingSurface(), visual = window.visualViewport;
  const bottom = visual ? visual.offsetTop + visual.height : surface.height;
  return { ...box, top: Math.max(surface.top ?? PIP_MARGIN, Math.min(box.top, bottom - box.height - PIP_MARGIN)) };
};
/** where the user left it, and folded or not */
interface Placement { box: Box | null; folded: boolean }

/**
 * A browser of a session floating over the office, picture in picture: carried by its title bar, resized by its edges
 * and corners (the page keeps its proportions), folded to its title bar. The names above it switch to another browser:
 * its session's own or a tester's, of any session with one running.
 */
export function BrowserPip() {
  const pip = useSessions((s) => s.pip);
  const session = useSessions((s) => (s.pip ? s.sessions[s.pip.sessionId] : undefined));
  const closePip = useSessions((s) => s.closePip);
  // its session's window shows its browsers already
  const inView = useSessions((s) => !!s.pip && s.pip.lane !== SIMULATOR_LANE && showsBrowser(s, s.pip.sessionId));
  useEffect(() => { if (pip && !session && useSessions.getState().connection === 'live') closePip(); }, [pip, session, closePip]);
  // leaving a session's browser view (for its conversation, another view or another session), its browser floats on
  useEffect(() => useSessions.subscribe((s, before) => {
    const left = before.panelView === 'browser' ? before.selectedId : null;
    if (!s.preferences.autoPip || !left || showsBrowser(s, left) || s.pip?.sessionId === left || s.pipDismissed.includes(left)) return;
    // a browser on a blank page has nothing to show
    const lanes = lanesOf(Object.keys(s.browsers), left).filter((lane) => showsPage(s.browsers[browserId(left, lane)]));
    if (!lanes.length) return;
    const chosen = s.browserLanes[left] ?? 0;
    s.openPip({ sessionId: left, lane: lanes.includes(chosen) ? chosen : lanes[0] });
  }), []);
  return pip && session && !inView ? <Pip session={session} lane={pip.lane} /> : null;
}

function Pip({ session, lane }: { session: SessionInfo; lane: number }) {
  const browser = useSessions((s) => s.browsers[browserId(session.id, lane)]);
  // the sessions with a browser running, and this one, in the order of the sessions: the names stay in place when one is picked
  const shownSessions = useSessions((s) => {
    const running = new Set([...Object.keys(s.browsers).map(sessionOfBrowser), ...Object.keys(s.simulators)]);
    return Object.keys(s.sessions).filter((id) => id === session.id || running.has(id)).join(',');
  });
  const { openPip, dismissPip, dockPip, popOut } = useSessions.getState();
  const words = t.session.browser;
  const simulator = lane === SIMULATOR_LANE;
  const turned = useSessions((s) => s.simulators[session.id]?.orientation === 'landscape_left');
  const format = simulator ? (turned ? 'desktop' : 'mobile') : browser ? shownFormat(browser) : 'desktop';
  const [placement, setPlacement] = useState<Placement>(() => readPreference<Placement>('pip-placement', { box: null, folded: false }));
  const [, setSight] = useState(0);
  const before = useRef<Box | null>(null);
  const settled = before.current && typesInBrowser() ? before.current : placement.box ? placePip(placement.box, floatingSurface()) : fitPip(null, format, floatingSurface());
  before.current = settled;
  const box = typesInBrowser() ? abovePhoneKeyboard(settled) : settled;
  const place = (next: Placement) => { setPlacement(next); writePreference('pip-placement', next); };
  const carried = useRef<{ start: Box; x: number; y: number; edge: Edge | null; started: boolean } | null>(null);
  const [moving, setMoving] = useState(false);

  // a new format: the page's proportions change, the window follows
  const fitted = useRef(format);
  useEffect(() => {
    if (fitted.current === format) return;
    fitted.current = format;
    place({ ...placement, box: fitPip(box, format, floatingSurface()) });
  });
  // a smaller window: it stays within reach
  useEffect(() => {
    const keep = () => {
      setSight(window.visualViewport?.height ?? window.innerHeight);
      if (!typesInBrowser()) setPlacement((now) => (now.box ? { ...now, box: placePip(now.box, floatingSurface()) } : now));
    };
    const views = [window, window.visualViewport];
    for (const view of views) view?.addEventListener('resize', keep);
    return () => { for (const view of views) view?.removeEventListener('resize', keep); };
  }, []);


  // the names are buttons but carry it too: it only moves once the pointer has gone a little way, else they are clicked
  const grab = (edge: Edge | null, event: ReactPointerEvent<HTMLElement>) => {
    const target = event.target as HTMLElement;
    if (event.button !== 0 || (!edge && target.closest(INTERACTIVE) && !target.closest('.cp-pip__lanes'))) return;
    closePhoneKeyboard();
    carried.current = { start: box, x: event.clientX, y: event.clientY, edge, started: false };
  };
  const drag = (event: ReactPointerEvent<HTMLElement>) => {
    const from = carried.current;
    if (!from) return;
    const dx = event.clientX - from.x, dy = event.clientY - from.y;
    if (!from.started) {
      if (!from.edge && Math.hypot(dx, dy) < CARRY_AFTER) return;
      from.started = true;
      event.currentTarget.setPointerCapture(event.pointerId);
      setMoving(true);
    }
    const next = from.edge ? resizePip(from.start, from.edge, dx, dy, format, floatingSurface()) : placePip({ ...from.start, left: from.start.left + dx, top: from.start.top + dy }, floatingSurface());
    setPlacement((now) => ({ ...now, box: next }));
  };
  const drop = () => {
    const from = carried.current;
    carried.current = null;
    if (!from?.started) return;
    setMoving(false);
    setPlacement((now) => { writePreference('pip-placement', now); return now; });
  };

  return (
    <section
      className="cp-pip" aria-label={simulator ? t.session.simulator.pipLabel(displayName(session)) : words.pipLabel(displayName(session))} data-folded={placement.folded} data-moving={moving}
      style={boxVariables(box)}
      onPointerMove={drag} onPointerUp={drop} onPointerCancel={drop}
    >
      <header className="cp-pip__head" onPointerDown={(event) => grab(null, event)} onDoubleClick={(event) => { if (!(event.target as HTMLElement).closest(INTERACTIVE)) place({ ...placement, folded: !placement.folded }); }}>
        <div className="cp-browser__lanes cp-pip__lanes" role="tablist" aria-label={words.pipLanes}>
          {shownSessions.split(',').map((id, at) => (
            <SessionLanes key={id} sessionId={id} first={at === 0} shown={id === session.id ? lane : null} onPick={(each) => openPip({ sessionId: id, lane: each })} />
          ))}
        </div>
        {!placement.folded && !simulator && <FormatSwitch session={session} lane={lane} format={browser && format} />}
        <button type="button" className="cp-icon-button" data-size="small" aria-label={placement.folded ? words.unfold : words.fold} title={placement.folded ? words.unfold : words.fold} onClick={() => place({ ...placement, folded: !placement.folded })}>
          {placement.folded ? <ChevronDownIcon /> : <ChevronUpIcon />}
        </button>
        <button type="button" className="cp-icon-button" data-size="small" aria-label={t.common.out.popOut} title={t.common.out.popOut} onClick={() => popOut({ kind: 'browser', sessionId: session.id, lane })}><PopOutIcon /></button>
        <button type="button" className="cp-icon-button" data-size="small" aria-label={words.dock} title={words.dock} onClick={dockPip}><PutBackIcon /></button>
        <button type="button" className="cp-icon-button" data-size="small" aria-label={words.pipClose} title={words.pipClose} onClick={dismissPip}><CloseIcon /></button>
      </header>
      {!placement.folded && (simulator ? <SimulatorStage session={session} /> : <BrowserScreen key={browserId(session.id, lane)} session={session} lane={lane} />)}
      {!placement.folded && <FreeHandles onPull={grab} />}
    </section>
  );
}

/** A session's browser alone in a window taken out of Open Space (OutApp), which the app's window carries and resizes. */
export function OutBrowser({ session, lane }: { session: SessionInfo; lane: number }) {
  const browser = useSessions((s) => s.browsers[browserId(session.id, lane)]);
  const simulator = lane === SIMULATOR_LANE;
  const format = browser ? shownFormat(browser) : 'desktop';
  return (
    <section className="cp-pip" data-detached="true" aria-label={(simulator ? t.session.simulator : t.session.browser).pipLabel(displayName(session))}>
      <header className="cp-pip__head">
        <span className="cp-pip__name">{displayName(session)}</span>
        {!simulator && <FormatSwitch session={session} lane={lane} format={browser && format} />}
        <OutControls target={{ kind: 'browser', sessionId: session.id, lane }} variant="small" />
      </header>
      {simulator ? <SimulatorStage session={session} /> : <BrowserScreen key={browserId(session.id, lane)} session={session} lane={lane} />}
    </section>
  );
}

/** A session's browsers, after a line but for the first. */
function SessionLanes({ sessionId, first, shown, onPick }: { sessionId: string; first: boolean; shown: number | null; onPick: (lane: number) => void }) {
  const session = useSessions((s) => s.sessions[sessionId]);
  if (!session) return null;
  return <>{!first && <span className="cp-pip__divider" aria-hidden="true" />}<Lanes session={session} shown={shown} onPick={onPick} /></>;
}

/** The names scroll in a narrow window: the one shown comes into sight. */
const showTab = (tab: HTMLButtonElement | null) => { if (tab?.ariaSelected === 'true') tab.scrollIntoView({ block: 'nearest', inline: 'nearest' }); };

function Lanes({ session, shown, onPick }: { session: SessionInfo; shown: number | null; onPick: (lane: number) => void }) {
  const simulator = useSessions((s) => s.simulators[session.id]);
  return (
    <>
      <LanePicker lanes={useLanes(session, true)} shown={shown} onPick={onPick} />
      {simulator && <button ref={showTab} type="button" role="tab" aria-selected={shown === SIMULATOR_LANE} data-live={!!simulator.act} title={simulator.name} onClick={() => onPick(SIMULATOR_LANE)}>{t.focus.tabs.simulator}</button>}
    </>
  );
}
