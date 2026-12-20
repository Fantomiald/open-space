import { type PointerEvent, useEffect, useRef } from 'react';
import { type Stillness, watchStillness } from '../lib/motion.ts';
import { useSessions } from '../state/sessions.ts';
import { type AquariumScene, createAquarium } from './aquarium.ts';
import { daylight, hourOf } from './daylight.ts';
import '../design/aquarium.css';

const ROWS = 19;
const SEED = 7;
const FRAME_MS = 1000 / 24;
const RELIGHT_MS = 60_000;

const forcedHour = (): number | null => {
  const value = new URLSearchParams(location.search).get('aquarium-hour');
  const hour = value === null ? Number.NaN : Number.parseFloat(value);
  return Number.isFinite(hour) ? hour : null;
};

export function Aquarium() {
  const frameRef = useRef<HTMLDivElement>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const sceneRef = useRef<AquariumScene | null>(null);
  const reduceMotion = useSessions((s) => s.preferences.reduceMotion);

  useEffect(() => {
    const frame = frameRef.current!;
    const scene = createAquarium(canvasRef.current!, ROWS, SEED);
    sceneRef.current = scene;
    const system = matchMedia('(prefers-reduced-motion: reduce)');
    let clock = 0;
    let last = 0;
    let request = 0;
    let stillness: Stillness = 'awake';
    const relight = () => {
      const light = getComputedStyle(frame).colorScheme === 'light';
      scene.setLight(daylight(forcedHour() ?? hourOf(new Date()), light));
      if (!request) scene.frame(clock, 0);
    };
    const tick = (now: number) => {
      request = requestAnimationFrame(tick);
      if (now - last < FRAME_MS) return;
      const step = Math.min((now - last) / 1000, 0.1);
      last = now;
      clock += step;
      scene.frame(clock, step);
    };
    const start = () => {
      cancelAnimationFrame(request);
      request = 0;
      if (!scene.setWidth(frame.clientWidth)) return;
      scene.frame(clock, 0);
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
  }, [reduceMotion]);

  const poke = (event: PointerEvent<HTMLDivElement>) => {
    const box = canvasRef.current!.getBoundingClientRect();
    sceneRef.current?.poke(event.clientX - box.left, event.clientY - box.top);
  };

  return (
    <div ref={frameRef} className="cp-aquarium" aria-hidden="true" onPointerDown={poke}>
      <canvas ref={canvasRef} />
    </div>
  );
}
