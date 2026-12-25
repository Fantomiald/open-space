import { useEffect, useLayoutEffect, useRef, useState, type CSSProperties } from 'react';
import { createPortal } from 'react-dom';
import { t } from '../i18n/index.ts';
import { themeVariables, THEMES } from '../design/themes.ts';
import { introSound, type IntroSound } from '../lib/intro-sound.ts';
import { useSessions } from '../state/sessions.ts';

export const INTRO_COLORS = themeVariables(THEMES.classic) as CSSProperties;
const ARCHES = ['M14 57.2V24A18 18 0 0 1 26.859 6.75C28.186 6.44 28.733 7.044 28.299 8.338C26.12 15.368 24 27.358 24 40V57.2A0.8 0.8 0 0 1 23.2 58H14.8A0.8 0.8 0 0 1 14 57.2Z', 'M50 57.2V24A18 18 0 0 0 37.141 6.75C35.814 6.44 35.267 7.044 35.701 8.338C37.88 15.368 40 27.358 40 40V57.2A0.8 0.8 0 0 0 40.8 58H49.2A0.8 0.8 0 0 0 50 57.2Z'];
const FEET = [{ x: 14, side: -1 }, { x: 50, side: 1 }];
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
  const box = mark.getBoundingClientRect(), scale = box.width / 64, footY = box.top + 58 * scale;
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
        <svg ref={mark} className="cp-intro__mark" viewBox="0 0 64 64" aria-hidden="true">{ARCHES.map((d) => <path key={d} d={d} />)}</svg>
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
