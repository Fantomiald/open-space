import { useEffect, useRef } from 'react';
import { type Stillness, watchStillness } from '../lib/motion.ts';
import { useSessions } from '../state/sessions.ts';
import { createDotField } from './dot-field.ts';

const WAITING_FRAME_MS = 1000 / 30;
const REVEAL_FRAME_MS = 1000 / 60;
const REVEAL_MS = 1300;
const CALM = 0.55;
const NOTHING = () => {};
const POSED_SECONDS = 3;

interface PictureFieldProps { seed: number; drawing: boolean; picture?: string | null; onRevealed?: () => void; around?: number }

export function PictureField({ seed, drawing, picture = null, onRevealed = NOTHING, around }: PictureFieldProps) {
  const quiet = around !== undefined && !drawing;
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const drawingRef = useRef(drawing);
  drawingRef.current = drawing;
  const revealRef = useRef<((image: HTMLImageElement) => void) | null>(null);
  const revealedRef = useRef(onRevealed);
  revealedRef.current = onRevealed;
  const reduceMotion = useSessions((s) => s.preferences.reduceMotion);

  useEffect(() => {
    const canvas = canvasRef.current!;
    const field = createDotField(canvas, seed, around === undefined ? undefined : { around });
    const system = matchMedia('(prefers-reduced-motion: reduce)');
    let request = 0;
    let last = 0;
    let energy = drawingRef.current ? 1 : CALM;
    let shown = true;
    let stillness: Stillness = 'awake';
    let revealing: { image: HTMLImageElement; since: number } | null = null;
    const still = () => reduceMotion || system.matches;

    const draw = (now: number) => {
      if (revealing) field.reveal(now / 1000, energy, revealing.image, Math.min(1, (now - revealing.since) / REVEAL_MS));
      else field.frame(still() ? POSED_SECONDS : now / 1000, still() ? 1 : energy);
    };
    const tick = (now: number) => {
      request = requestAnimationFrame(tick);
      if (now - last < (revealing ? REVEAL_FRAME_MS : WAITING_FRAME_MS) - 2) return;
      energy += ((drawingRef.current ? 1 : CALM) - energy) * Math.min(1, (now - last) / 600);
      last = now;
      draw(now);
      if (revealing && now - revealing.since >= REVEAL_MS) finish();
    };
    const run = () => {
      cancelAnimationFrame(request);
      request = 0;
      draw(performance.now());
      if (!revealing && (still() || !shown || stillness === 'away')) return;
      last = performance.now();
      request = requestAnimationFrame(tick);
    };
    const finish = () => {
      cancelAnimationFrame(request);
      request = 0;
      revealedRef.current();
    };
    let deadline = 0;
    revealRef.current = (image) => {
      if (still() || !shown || document.hidden) return finish();
      revealing = { image, since: performance.now() };
      deadline = window.setTimeout(finish, REVEAL_MS * 1.5);
      run();
    };

    const recolor = () => {
      const style = getComputedStyle(canvas);
      const ink = `rgb(${style.getPropertyValue('--ink').trim().split(/\s+/).join(', ')})`;
      field.setColors({ rest: ink, glow: quiet ? ink : (style.getPropertyValue('--halo-tone') || style.getPropertyValue('--tone-work')).trim(), crest: ink });
      if (!request) draw(performance.now());
    };
    const measure = () => {
      if (field.resize(canvas.clientWidth, canvas.clientHeight, Math.min(2, devicePixelRatio))) draw(performance.now());
    };
    recolor();
    measure();
    const theme = new MutationObserver(recolor);
    theme.observe(document.documentElement, { attributes: true, attributeFilter: ['style', 'data-window-style'] });
    const size = new ResizeObserver(measure);
    size.observe(canvas);
    const sight = new IntersectionObserver(([entry]) => { shown = entry.isIntersecting; run(); });
    sight.observe(canvas);
    system.addEventListener('change', run);
    const unwatch = watchStillness((next) => { stillness = next; run(); });
    return () => {
      cancelAnimationFrame(request);
      clearTimeout(deadline);
      theme.disconnect();
      size.disconnect();
      sight.disconnect();
      system.removeEventListener('change', run);
      unwatch();
      revealRef.current = null;
    };
  }, [seed, reduceMotion, around, quiet]);

  useEffect(() => {
    if (!picture) return;
    let gone = false;
    const image = new Image();
    image.src = picture;
    image.decode().then(() => { if (!gone) revealRef.current?.(image); }, () => { if (!gone) revealedRef.current(); });
    return () => { gone = true; };
  }, [picture]);

  return <canvas ref={canvasRef} className="cp-picture__field" />;
}
