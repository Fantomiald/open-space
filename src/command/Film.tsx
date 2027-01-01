import { createContext, type ReactNode, useContext, useEffect, useLayoutEffect, useRef, useState } from 'react';
import { useReducedMotion } from '../lib/motion.ts';
import { cameraAt, climbed, cueAt, FADES, TEMPO, type Film as Plan, SEEN } from '../state/page-tour.ts';
import { useSessions } from '../state/sessions.ts';

/** Between two keyframes of the camera, in seconds of the film. */
const SAMPLE = 1 / 40;
/** When the film started, on the page's clock; null when nothing may move: it shows its end. */
export const FilmClock = createContext<number | null>(null);

/** A short film that starts again: a camera over a stage, and what comes on it, drawn again at each cue only. */
export function Film({ plan, children }: { plan: Plan; children: (now: number) => ReactNode }) {
  const still = useReducedMotion(useSessions((s) => s.preferences.reduceMotion));
  const [round, setRound] = useState(0);
  const box = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const element = box.current;
    if (!element) return;
    const fit = () => element.style.setProperty('--film-fit', String(Math.min(element.clientWidth / SEEN.width, element.clientHeight / SEEN.height)));
    const watcher = new ResizeObserver(fit);
    watcher.observe(element);
    fit();
    return () => watcher.disconnect();
  }, []);
  return <div ref={box} className="cp-film"><div className="cp-film__fit">{still ? <Posed plan={plan}>{children}</Posed> : <Round key={round} plan={plan} onEnd={() => setRound(round + 1)}>{children}</Round>}</div></div>;
}

const placed = ({ x, y, zoom }: { x: number; y: number; zoom: number }) => `scale(${zoom}) translate(${-x}px, ${-y}px)`;

function Posed({ plan, children }: { plan: Plan; children: (now: number) => ReactNode }) {
  const stage = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => { if (stage.current) stage.current.style.transform = placed(cameraAt(plan, plan.lasts)); }, [plan]);
  return <div ref={stage} className="cp-film__stage">{children(plan.lasts)}</div>;
}

function Round({ plan, onEnd, children }: { plan: Plan; onEnd: () => void; children: (now: number) => ReactNode }) {
  const [started] = useState(() => performance.now());
  const [now, setNow] = useState(0);
  const stage = useRef<HTMLDivElement>(null);
  const end = useRef(onEnd);
  useEffect(() => { end.current = onEnd; });
  useEffect(() => {
    let timer = 0;
    const next = () => {
      const seconds = (performance.now() - started) / 1000 / TEMPO;
      if (seconds >= plan.lasts) { end.current(); return; }
      setNow(cueAt(plan, seconds + 0.004));
      const cue = plan.cues.find((each) => each > seconds + 0.004) ?? plan.lasts;
      timer = window.setTimeout(next, (cue - seconds) * 1000 * TEMPO);
    };
    next();
    return () => window.clearTimeout(timer);
  }, [plan, started]);
  useLayoutEffect(() => {
    const element = stage.current;
    if (!element) return;
    const { lasts, camera } = plan;
    const times = [0, ...camera.slice(1).flatMap(([at, over]) => Array.from({ length: Math.ceil(over / SAMPLE) + 1 }, (_, step) => Math.min(at + step * SAMPLE, at + over))), lasts].filter((at) => at <= lasts);
    const travels = [...new Set(times)].sort((a, b) => a - b).map((at) => ({ offset: at / lasts, transform: placed(cameraAt(plan, at)) }));
    const moves = element.animate(travels, { duration: lasts * 1000 * TEMPO, fill: 'both' });
    const fades = element.animate([{ opacity: 0 }, { opacity: 1, offset: FADES.in / lasts }, { opacity: 1, offset: 1 - FADES.out / lasts }, { opacity: 0 }], { duration: lasts * 1000 * TEMPO, fill: 'both' });
    return () => { moves.cancel(); fades.cancel(); };
  }, [plan]);
  return <FilmClock value={started}><div ref={stage} className="cp-film__stage" data-begun={now > 0 || undefined}>{children(now)}</div></FilmClock>;
}

const typedAt = (words: string, at: number, over: number, seconds: number) => words.slice(0, Math.ceil(words.length * Math.min(1, Math.max(0, (seconds - at) / over))));

/** Words that are typed, letter after letter. */
export const Typed = ({ words, at, over }: { words: string; at: number; over: number }) => <Told at={at} over={over} said={(seconds) => typedAt(words, at, over, seconds)} />;

/** A counter that climbs, from `at` and in `over` seconds of the film. */
export const Climb = ({ from = 0, to, at, over, written = String }: { from?: number; to: number; at: number; over: number; written?: (count: number) => string }) => <Told at={at} over={over} said={(seconds) => written(from + climbed(to - from, at, over, seconds))} />;

function Told({ at, over, said }: { at: number; over: number; said: (seconds: number) => string }) {
  const started = useContext(FilmClock);
  const text = useRef<HTMLSpanElement>(null);
  const words = useRef(said);
  useEffect(() => { words.current = said; });
  useLayoutEffect(() => {
    const element = text.current;
    if (!element) return;
    let request = 0;
    const step = () => {
      const seconds = started === null ? Number.POSITIVE_INFINITY : (performance.now() - started) / 1000 / TEMPO;
      const next = words.current(seconds);
      if (element.textContent !== next) element.textContent = next;
      if (seconds < at + over) request = requestAnimationFrame(step);
    };
    step();
    return () => cancelAnimationFrame(request);
  }, [started, at, over]);
  return <span ref={text} />;
}
