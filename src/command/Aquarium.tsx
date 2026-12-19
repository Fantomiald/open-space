import { useEffect, useRef } from 'react';
import { useSessions } from '../state/sessions.ts';
import { createAquarium } from './aquarium.ts';
import '../design/aquarium.css';

const ROWS = 19;
const SEED = 7;
const FRAME_MS = 1000 / 24;

export function Aquarium() {
  const frameRef = useRef<HTMLDivElement>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const reduceMotion = useSessions((s) => s.preferences.reduceMotion);

  useEffect(() => {
    const frame = frameRef.current!;
    const scene = createAquarium(canvasRef.current!, ROWS, SEED);
    const system = matchMedia('(prefers-reduced-motion: reduce)');
    let clock = 0;
    let last = 0;
    let request = 0;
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
      if (reduceMotion || system.matches) {
        scene.frame(clock, 0);
        return;
      }
      last = performance.now();
      scene.frame(clock, 0);
      request = requestAnimationFrame(tick);
    };
    const observer = new ResizeObserver(start);
    observer.observe(frame);
    system.addEventListener('change', start);
    return () => {
      cancelAnimationFrame(request);
      observer.disconnect();
      system.removeEventListener('change', start);
    };
  }, [reduceMotion]);

  return (
    <div ref={frameRef} className="cp-aquarium" aria-hidden="true">
      <canvas ref={canvasRef} />
    </div>
  );
}
