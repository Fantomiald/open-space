import { useEffect, useLayoutEffect, useRef, useState, type CSSProperties } from 'react';
import { createPortal } from 'react-dom';
import { t } from '../i18n/index.ts';
import { themeVariables, THEMES } from '../design/themes.ts';
import { introSound, type IntroSound } from '../lib/intro-sound.ts';
import { useSessions } from '../state/sessions.ts';
import { createLogoDots, LIGHT_AT, LOGO_DONE } from './logo-dots.ts';

export const INTRO_COLORS = themeVariables(THEMES.classic) as CSSProperties;
const PHASES = [['rise', 200], ['draw', 1500], ['bloom', LIGHT_AT * 1000], ['name', 2300], ['tagline', 2800], ['lift', 4500]] as const;
const LIFT_MS = 700;
type Phase = (typeof PHASES)[number][0];

export const introSkipped = () => matchMedia('(prefers-reduced-motion: reduce)').matches || document.documentElement.dataset.motion === 'reduced';

const lettersOf = (name: string) => [...name].map((letter, at) => ({ letter, at: String(at) }));

export function Intro({ onDone }: { onDone: () => void }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const mark = useRef<HTMLSpanElement>(null);
  const [reached, setReached] = useState<Phase[]>([]);
  const ended = useRef(false);
  const latest = useRef(onDone);
  latest.current = onDone;
  const done = useRef(() => { if (!ended.current) { ended.current = true; latest.current(); } });
  const audio = useRef<IntroSound | null>(null);

  useLayoutEffect(() => {
    const draw = createLogoDots(canvas.current!);
    const place = () => {
      const { left, top, width, height } = mark.current!.getBoundingClientRect();
      return { x: left + width / 2, y: top + height / 2, height };
    };
    const still = introSkipped(), began = performance.now();
    let request = 0;
    const frame = () => {
      const seconds = still ? LOGO_DONE : (performance.now() - began) / 1000;
      draw(seconds, place());
      request = seconds < LOGO_DONE ? requestAnimationFrame(frame) : 0;
    };
    frame();
    const onResize = () => { if (!request) frame(); };
    window.addEventListener('resize', onResize);
    const sound = introSound(useSessions.getState().sound);
    audio.current = sound;
    const timers = PHASES.map(([phase, at]) => window.setTimeout(() => { setReached((current) => [...current, phase]); sound.cue(phase); }, at));
    timers.push(window.setTimeout(() => done.current(), PHASES.at(-1)![1] + LIFT_MS));
    return () => { cancelAnimationFrame(request); window.removeEventListener('resize', onResize); timers.forEach(clearTimeout); sound.stop(1.6); };
  }, []);

  const [skipping, setSkipping] = useState(false);
  const skip = () => {
    if (skipping) return;
    setSkipping(true);
    if (!reached.includes('lift')) audio.current?.cue('lift');
    audio.current?.stop(LIFT_MS / 1000);
    window.setTimeout(() => done.current(), LIFT_MS);
  };
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => { if (['Enter', 'Escape', ' '].includes(event.key)) { event.preventDefault(); skip(); } };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  });

  const at = (phase: Phase) => reached.includes(phase) || undefined;
  const words = t.onboarding.intro;
  return (
    <section className="cp-intro" aria-label={words.name} data-name={at('name')} data-tagline={at('tagline')} data-lift={at('lift') || skipping || undefined} onClick={skip}>
      <div className="cp-intro__scene">
        <canvas ref={canvas} className="cp-intro__dots" />
        <div className="cp-intro__hero">
          <span ref={mark} className="cp-intro__mark" aria-hidden="true" />
          <h1 className="cp-intro__name" aria-label={words.name}>
            {lettersOf(words.name).map(({ letter, at }) => <span key={at} style={{ '--letter': at } as CSSProperties} aria-hidden="true">{letter}</span>)}
          </h1>
          <p className="cp-intro__tagline">{words.tagline}</p>
        </div>
      </div>
      <p className="cp-intro__skip">{words.skip} <kbd>⏎</kbd></p>
    </section>
  );
}

export function IntroReplay({ onDone }: { onDone: () => void }) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [open, setOpen] = useState(false);
  useLayoutEffect(() => { dialog.current?.showModal(); setOpen(true); }, []);
  return createPortal(<dialog ref={dialog} className="cp-onb" data-replay="" style={INTRO_COLORS} onCancel={(event) => event.preventDefault()}>{open && <Intro onDone={onDone} />}</dialog>, document.body);
}
