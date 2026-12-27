import { useEffect, useLayoutEffect, useRef, useState, type CSSProperties } from 'react';
import { createPortal } from 'react-dom';
import { t } from '../i18n/index.ts';
import { themeVariables, THEMES } from '../design/themes.ts';
import { introSound, type IntroSound } from '../lib/intro-sound.ts';
import { useSessions } from '../state/sessions.ts';

export const INTRO_COLORS = themeVariables(THEMES.classic) as CSSProperties;
const SAILS = ['M11.626 12.982C11.231 13.01 11.071 13.317 11.103 13.678C11.956 23.352 12.946 33.015 13.579 42.707C13.79 45.944 13.963 49.184 14.084 52.426C14.125 53.519 14.159 54.613 14.187 55.707C14.203 56.3 14.198 56.899 14.228 57.492C14.291 58.028 14.945 58.18 15.251 57.742C18.34 53.304 21.29 48.773 24.067 44.133C25.415 41.881 26.712 39.593 27.937 37.271C29.479 34.347 30.932 31.385 32.283 28.368C33.752 25.087 35.033 21.724 36.185 18.319C36.981 15.966 37.684 13.57 38.274 11.157C38.526 10.128 38.765 9.096 38.993 8.061C39.075 7.687 39.214 7.069 39.286 6.626C39.329 6.174 38.865 5.861 38.462 6.072C34.075 8.551 29.401 10.474 24.508 11.679C21.997 12.298 19.432 12.669 16.856 12.872C15.633 12.969 14.406 13 13.18 13.005C12.662 13.008 12.144 12.979 11.626 12.982Z', 'M18.822 55.091C18.503 55.617 19.103 56.188 19.613 55.844C26.68 50.719 33.961 45.903 41.295 41.171C43.826 39.539 46.363 37.914 48.895 36.284C49.717 35.755 50.539 35.226 51.359 34.695C51.8 34.41 52.254 34.135 52.684 33.835C52.935 33.635 52.976 33.29 52.781 33.037C49.151 28.634 46.233 23.658 44.343 18.264C43.995 17.271 43.668 16.271 43.376 15.26C43.201 14.657 43.057 14.045 42.883 13.443C42.7 12.935 42.014 12.933 41.828 13.44C40.686 16.907 39.386 20.313 37.909 23.652C35.029 30.157 31.55 36.383 27.71 42.367C25.843 45.277 23.889 48.132 21.872 50.94C21.19 51.889 20.501 52.832 19.806 53.771C19.512 54.167 19.124 54.66 18.822 55.091Z'];
const FEET = [{ x: 14.8, side: -1 }, { x: 19.2, side: 1 }];
const STRANDS = 5;
const SVG = 'http://www.w3.org/2000/svg';
const PHASES = [['draw', 1480], ['bloom', 2350], ['name', 2650], ['tagline', 3250], ['lift', 5600]] as const;
const LIFT_MS = 700;
type Phase = (typeof PHASES)[number][0];

export const introSkipped = () => matchMedia('(prefers-reduced-motion: reduce)').matches || document.documentElement.dataset.motion === 'reduced';

function drawStrands(svg: SVGSVGElement, group: SVGGElement, mark: SVGSVGElement) {
  const width = innerWidth, height = innerHeight;
  svg.setAttribute('viewBox', `0 0 ${width} ${height}`);
  group.replaceChildren();
  const box = mark.getBoundingClientRect(), scale = box.width / 64, footY = box.top + 57 * scale;
  const line = (d: string, kind: string) => {
    const path = document.createElementNS(SVG, 'path');
    path.setAttribute('d', d);
    path.setAttribute('class', `cp-intro__${kind}`);
    group.appendChild(path);
    return path;
  };
  for (const foot of FEET) {
    const footX = box.left + foot.x * scale;
    for (let strand = 0; strand < STRANDS; strand++) {
      const startX = foot.side < 0 ? -20 : width + 20, startY = footY + 70 + strand * 34, bend = Math.abs(footX - startX);
      const d = `M${startX} ${startY} C${startX - foot.side * bend * 0.45} ${startY} ${footX + foot.side * (bend * 0.38 + strand * 10)} ${footY} ${footX} ${footY}`;
      const delay = 250 + strand * 110;
      const timing = { duration: 1250, delay, easing: 'cubic-bezier(.55,0,.25,1)', fill: 'forwards' as const };
      const base = line(d, 'strand');
      const length = base.getTotalLength();
      base.style.opacity = String(0.9 - strand * 0.14);
      base.style.strokeDasharray = String(length);
      base.animate([{ strokeDashoffset: length }, { strokeDashoffset: 0 }], timing);
      const pulse = line(d, 'pulse');
      const head = 70, shine = 1 - strand * 0.15;
      pulse.style.strokeDasharray = `${head} ${length + head}`;
      pulse.animate([{ strokeDashoffset: head, opacity: 0 }, { opacity: shine, offset: 0.12 }, { opacity: shine, offset: 0.9 }, { strokeDashoffset: -length + 4, opacity: 0 }], timing);
    }
  }
  group.animate([{ opacity: 1 }, { opacity: 0 }], { duration: 1600, delay: 2500, easing: 'ease', fill: 'forwards' });
}

const lettersOf = (name: string) => [...name].map((letter, at) => ({ letter, at: String(at) }));

export function Intro({ onDone }: { onDone: () => void }) {
  const svg = useRef<SVGSVGElement>(null);
  const group = useRef<SVGGElement>(null);
  const mark = useRef<SVGSVGElement>(null);
  const [reached, setReached] = useState<Phase[]>([]);
  const ended = useRef(false);
  const latest = useRef(onDone);
  latest.current = onDone;
  const done = useRef(() => { if (!ended.current) { ended.current = true; latest.current(); } });
  const audio = useRef<IntroSound | null>(null);

  useLayoutEffect(() => {
    if (svg.current && group.current && mark.current) drawStrands(svg.current, group.current, mark.current);
    const sound = introSound(useSessions.getState().sound);
    audio.current = sound;
    sound.cue('rise');
    const timers = PHASES.map(([phase, at]) => window.setTimeout(() => { setReached((current) => [...current, phase]); sound.cue(phase); }, at));
    timers.push(window.setTimeout(() => done.current(), PHASES.at(-1)![1] + LIFT_MS));
    return () => { timers.forEach(clearTimeout); sound.stop(1.6); };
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
    <section className="cp-intro" aria-label={words.name} data-draw={at('draw')} data-bloom={at('bloom')} data-name={at('name')} data-tagline={at('tagline')} data-lift={at('lift') || skipping || undefined} onClick={skip}>
      <svg ref={svg} className="cp-intro__threads" aria-hidden="true"><g ref={group} /></svg>
      <div className="cp-intro__hero">
        <span className="cp-intro__bloom" aria-hidden="true" />
        <svg ref={mark} className="cp-intro__mark" viewBox="0 0 64 64" aria-hidden="true">{SAILS.map((d) => <path key={d} d={d} />)}</svg>
        <h1 className="cp-intro__name" aria-label={words.name}>
          {lettersOf(words.name).map(({ letter, at }) => <span key={at} style={{ '--letter': at } as CSSProperties} aria-hidden="true">{letter}</span>)}
        </h1>
        <p className="cp-intro__tagline">{words.tagline}</p>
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
