import { type CSSProperties, useEffect, useState } from 'react';
import type { SessionInfo } from '../../shared/protocol.ts';
import type { ScreenElement, SimulatorAction, SimulatorState } from '../../shared/simulator.ts';
import { Tooltip } from '../design/Tooltip.tsx';
import { t } from '../i18n/index.ts';
import { formatSize } from '../lib/format.ts';
import { useNow } from '../lib/useNow.ts';
import { useSessions } from '../state/sessions.ts';
import { filmTime } from '../state/simulator.ts';
import { askSure } from '../state/sure.ts';
import { AlertIcon, CloseIcon, DownloadIcon, ElementsIcon, PaperclipIcon, PlayIcon, RemoveIcon, SendUpIcon, SquareStopIcon } from './Icons.tsx';
import { EmptyState } from './PrefsRow.tsx';
import { focusOn, Tool } from './SimulatorApp.tsx';
import { ListSkeleton } from './Skeleton.tsx';

/** How long after an answer the screen is read again: a read asks iOS about each point of it. */
const READ_AGAIN_MS = 1500;
/** iOS tells nothing the first times it is asked: said to be so only after that long */
const WAKING_MS = 6000;

export const elementsButton = (sessionId: string) => `simulator-elements-${sessionId}`;
export const filmButton = (sessionId: string) => `simulator-filming-${sessionId}`;
export const playButton = (sessionId: string) => `simulator-film-${sessionId}`;

const useAct = (sessionId: string) => {
  const send = useSessions((s) => s.send);
  return (action: SimulatorAction) => { send({ t: 'simulator', sessionId, action }); };
};

/** What is on the screen, read again and again while it is shown (`on`), from nothing once the device is another one or turned; undefined before the first answer, null when iOS does not tell. */
export function useElements(sessionId: string, on: boolean, simulator: SimulatorState | undefined): ScreenElement[] | null | undefined {
  const send = useSessions((s) => s.send);
  const live = useSessions((s) => s.connection === 'live');
  const [elements, setElements] = useState<ScreenElement[] | null | undefined>(undefined);
  const udid = simulator?.udid, orientation = simulator?.orientation;
  useEffect(() => {
    if (!on || !live) return;
    let timer = 0;
    const asked = Date.now();
    const ask = () => { send({ t: 'simulator', sessionId, action: { kind: 'elements' } }); };
    const stop = useSessions.subscribe((now, before) => {
      const answer = now.simulatorElements[sessionId];
      if (!answer || answer === before.simulatorElements[sessionId]) return;
      if ((!answer.udid || answer.udid === udid) && (answer.elements || Date.now() - asked > WAKING_MS)) setElements(answer.elements);
      window.clearTimeout(timer);
      timer = window.setTimeout(ask, READ_AGAIN_MS);
    });
    ask();
    return () => { stop(); window.clearTimeout(timer); setElements(undefined); };
  }, [on, live, udid, orientation, send, sessionId]);
  return elements;
}

/** Two of a kind are never at the same place (server/simulator-elements.ts). */
const placeOf = ({ type, x, y, width, height }: ScreenElement) => `${type}:${x}:${y}:${width}:${height}`;
const percent = (value: number) => `${(value * 100).toFixed(2)}%`;

/** The outlines over the picture, numbered as in the list. */
export function ElementMarks({ elements, marked }: { elements: readonly ScreenElement[]; marked: number | null }) {
  return (
    <ol className="cp-sim__marks" aria-hidden="true">
      {elements.map((element, at) => (
        <li key={placeOf(element)} data-named={element.named} data-marked={marked === at} style={{ '--x': percent(element.x), '--y': percent(element.y), '--w': percent(element.width), '--h': percent(element.height) } as CSSProperties}><span>{at + 1}</span></li>
      ))}
    </ol>
  );
}

/** The elements by name; those a screen reader has no name for are told, and the session asked to name them. */
export function ElementList({ session, android, app, elements, marked, onMark, onClose, onAsk }: {
  session: SessionInfo; android: boolean; app: string; elements: ScreenElement[] | null | undefined; marked: number | null; onMark: (at: number | null) => void; onClose: () => void; onAsk?: (text: string) => void;
}) {
  const words = t.session.simulator.elements;
  const reader = android ? 'TalkBack' : 'VoiceOver';
  const roleOf = (element: ScreenElement) => words.roles[element.type] ?? element.role;
  const unnamed = elements?.filter((element) => !element.named) ?? [];
  useEffect(() => () => onMark(null), [onMark]);
  const ask = () => onAsk?.(words.ask(app, unnamed.map((element) => words.place(roleOf(element), Math.round(element.x * 100), Math.round(element.y * 100))).join('\n'), reader));
  return (
    <section className="cp-sim__list" aria-label={words.title} data-session={session.id}>
      <header><h3>{words.title}</h3><Tool label={words.hide} icon={<CloseIcon />} onClick={onClose} /></header>
      {elements === undefined ? <ListSkeleton label={words.reading} /> : !elements?.length ? <div className="cp-sim__nolog"><EmptyState icon={<ElementsIcon />} title={words.none} text={words.noneText} /></div> : (
        <ul>
          {elements.map((element, at) => (
            <li key={placeOf(element)} data-named={element.named}>
              <button type="button" data-marked={marked === at} onMouseEnter={() => onMark(at)} onFocus={() => onMark(at)} onClick={() => onMark(at)}>
                <span>{at + 1}</span><strong title={element.label || element.value}>{element.named ? [element.label, element.value].filter(Boolean).join(', ') : words.unnamed}</strong><small>{roleOf(element)}</small>
              </button>
            </li>
          ))}
        </ul>
      )}
      {unnamed.length > 0 && <footer><AlertIcon /><span>{words.warning(unnamed.length, reader)}</span>{onAsk && <button type="button" className="cp-button" onClick={ask}><SendUpIcon />{words.askSession}</button>}</footer>}
    </section>
  );
}

/** Over the screen while it is filmed: for how long, and its end. */
export function Filming({ session, film }: { session: SessionInfo; film: NonNullable<SimulatorState['film']> }) {
  const words = t.session.simulator.film;
  const act = useAct(session.id);
  const now = useNow(500);
  const stop = () => {
    act({ kind: 'cut' });
    focusOn(filmButton(session.id));
  };
  return (
    <div className="cp-sim__filming" role="group" aria-label={words.filming}>
      <i aria-hidden="true" /><span>{film.phase === 'on' ? filmTime(Math.max(0, now - film.since)) : words.phases[film.phase]}</span>
      <button type="button" className="cp-button" aria-label={words.stop} disabled={film.phase !== 'on'} onClick={stop}><SquareStopIcon />{words.stopShort}</button>
    </div>
  );
}

type Video = NonNullable<SimulatorState['video']>;
const address = (sessionId: string, video: Video) => `/simulator/${sessionId}/film?v=${video.id}`;

/** The film just made: played, given to the next message, saved, or thrown away. */
export function FilmCard({ session, video, onPlay, onAttach }: { session: SessionInfo; video: Video; onPlay: () => void; onAttach?: (film: File) => void }) {
  const words = t.session.simulator.film;
  const act = useAct(session.id);
  const toast = useSessions((s) => s.toast);
  const [attaching, setAttaching] = useState(false);
  const attach = async () => {
    setAttaching(true);
    try {
      const answer = await fetch(address(session.id, video), { credentials: 'same-origin' });
      if (!answer.ok) throw new Error(String(answer.status));
      onAttach?.(new File([await answer.blob()], `${words.name}.mp4`, { type: 'video/mp4' }));
    } catch {
      toast('error', words.failed);
    } finally {
      setAttaching(false);
    }
  };
  return (
    <section className="cp-sim__film" aria-label={words.title}>
      <Tooltip text={words.play}><button type="button" id={playButton(session.id)} aria-label={words.play} onClick={onPlay}><PlayIcon /></button></Tooltip>
      <p>{words.title}<small>{filmTime(video.ms)} · {formatSize(video.size)}</small></p>
      {onAttach && <button type="button" className="cp-button" data-variant="primary" disabled={attaching} onClick={() => { void attach(); }}><PaperclipIcon />{words.attach}</button>}
      <a className="cp-button" href={address(session.id, video)} download={`${words.name}.mp4`}><DownloadIcon />{words.save}</a>
      <Tool label={words.drop} icon={<RemoveIcon />} danger onClick={() => askSure({ title: t.common.sure.film, said: t.common.sure.filmText, yes: t.common.sure.filmYes, act: () => { act({ kind: 'dropVideo' }); focusOn(filmButton(session.id)); } })} />
    </section>
  );
}

export function FilmPlayer({ session, video, onClose }: { session: SessionInfo; video: Video; onClose: () => void }) {
  const words = t.session.simulator.film;
  return (
    <div className="cp-sim__player" role="dialog" aria-label={words.title} onKeyDown={(event) => { if (event.key === 'Escape') { event.stopPropagation(); onClose(); } }}>
      <Tool autoFocus label={words.close} icon={<CloseIcon />} onClick={onClose} />
      {/* biome-ignore lint/a11y/useMediaCaption: a film of a screen has no sound */}
      <video src={address(session.id, video)} controls autoPlay playsInline />
    </div>
  );
}
