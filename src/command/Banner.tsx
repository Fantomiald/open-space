import { type KeyboardEvent, type PointerEvent, useEffect, useRef } from 'react';
import type { Banner as Kind } from '../../shared/app-preferences.ts';
import type { ModInfo } from '../../shared/mods.ts';
import { t } from '../i18n/index.ts';
import { type Stillness, watchStillness } from '../lib/motion.ts';
import { writePreference } from '../lib/preferences.ts';
import { useSessions } from '../state/sessions.ts';
import { Aquarium } from './Aquarium.tsx';
import { hourOf } from './daylight.ts';
import type { BannerScene } from './scenes/grid.ts';
import { KiteScene } from './scenes/kite.ts';
import { useModPage } from './useModPage.tsx';
import { createScene, fit, KITE_BEST, type PaintedBanner, show } from './scenes/paint.ts';

const SLOW_MS = 1000 / 24;
const RELIGHT_MS = 60_000;

function Painted({ kind }: { kind: PaintedBanner }) {
  const frameRef = useRef<HTMLDivElement>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const sceneRef = useRef<BannerScene | null>(null);
  const reduceMotion = useSessions((s) => s.preferences.reduceMotion);

  useEffect(() => {
    const frame = frameRef.current!, canvas = canvasRef.current!, scene = createScene(kind);
    sceneRef.current = scene;
    const system = matchMedia('(prefers-reduced-motion: reduce)');
    let last = 0, request = 0, stillness: Stillness = 'awake';
    const playing = () => scene instanceof KiteScene && scene.state === 'run';
    const relight = () => {
      const now = new Date();
      scene.setMoment({ hour: hourOf(now), month: now.getMonth() + 1 });
      scene.setLight(getComputedStyle(frame).colorScheme === 'light');
      if (!request && scene.grid.width) { scene.frame(0); show(canvas, scene); }
    };
    const tick = (now: number) => {
      request = requestAnimationFrame(tick);
      if (!playing() && now - last < SLOW_MS) return;
      const step = Math.min((now - last) / 1000, 0.1);
      last = now;
      const played = playing();
      scene.frame(step);
      if (played && scene instanceof KiteScene && scene.state === 'over') writePreference(KITE_BEST, scene.best);
      show(canvas, scene);
    };
    const start = () => {
      cancelAnimationFrame(request);
      request = 0;
      if (!frame.clientWidth) return;
      fit(canvas, scene, frame.clientWidth);
      scene.frame(0);
      show(canvas, scene);
      if (reduceMotion || system.matches || stillness !== 'awake') return;
      last = performance.now();
      request = requestAnimationFrame(tick);
    };
    relight();
    const timer = setInterval(relight, RELIGHT_MS);
    const theme = new MutationObserver(relight);
    theme.observe(document.documentElement, { attributes: true, attributeFilter: ['style', 'data-window-style'] });
    const observer = new ResizeObserver(start);
    observer.observe(frame);
    system.addEventListener('change', start);
    const unwatch = watchStillness((next) => {
      stillness = next;
      if (next === 'away' && scene instanceof KiteScene) scene.pause();
      start();
    });
    return () => {
      cancelAnimationFrame(request);
      clearInterval(timer);
      theme.disconnect();
      observer.disconnect();
      system.removeEventListener('change', start);
      unwatch();
      sceneRef.current = null;
    };
  }, [kind, reduceMotion]);

  const press = (event: PointerEvent<HTMLDivElement>) => {
    const box = canvasRef.current!.getBoundingClientRect(), scene = sceneRef.current;
    if (scene) scene.press((event.clientX - box.left) / scene.pixel, (event.clientY - box.top) / scene.pixel);
  };
  const type = (event: KeyboardEvent<HTMLDivElement>) => {
    const scene = sceneRef.current;
    if (!(scene instanceof KiteScene)) return;
    if (event.key === 'Escape') event.currentTarget.blur();
    else if (event.key === ' ' || event.key === 'ArrowUp') { if (!event.repeat) scene.jump(); }
    else if (event.key === 'ArrowDown') scene.duck();
    else return;
    event.preventDefault();
    event.stopPropagation();
  };
  const leave = () => { if (sceneRef.current instanceof KiteScene) sceneRef.current.pause(); };

  const game = kind === 'kite' ? { tabIndex: 0, role: 'application', 'aria-label': t.settings.prefs.rows.aquarium.options.kite, onKeyDown: type, onBlur: leave } : { 'aria-hidden': true };
  return (
    <div ref={frameRef} className="cp-aquarium" onPointerDown={press} {...game}>
      <canvas ref={canvasRef} />
    </div>
  );
}

function ModStrip({ mod }: { mod: ModInfo }) {
  const { page, question } = useModPage(mod, true, true);
  return <div className="cp-aquarium" data-mod role="group" aria-label={mod.name}>{page}{question}</div>;
}

export function Banner({ kind, mod }: { kind: Kind; mod?: ModInfo }) {
  if (mod) return <ModStrip key={mod.id} mod={mod} />;
  return kind === 'aquarium' ? <Aquarium /> : <Painted key={kind} kind={kind} />;
}
