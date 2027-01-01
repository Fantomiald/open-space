import { type ComponentType, type CSSProperties, useContext, useLayoutEffect, useRef } from 'react';
import { t } from '../i18n/index.ts';
import { TEMPO } from '../state/page-tour.ts';
import { busyOf, type FilmIcon, type Piece, type PieceFilm as Plan, poseAt } from '../state/tour-films.ts';
import { AgentMark } from './AgentMark.tsx';
import { Climb, Film, FilmClock, Typed } from './Film.tsx';
import { AlertIcon, BrandMark, ChartIcon, CheckIcon, ClockIcon, CursorIcon, LockIcon, MachineIcon, PencilIcon, PullRequestIcon, QuestionIcon, ReadyIcon, RestIcon, SendUpIcon, SparklesIcon, StarIcon, StartingIcon, TrendIcon, WakeIcon, WebhookIcon } from './Icons.tsx';
import { ToolMark } from './ToolLogo.tsx';

const ICONS: Record<FilmIcon, ComponentType> = {
  clock: ClockIcon, webhook: WebhookIcon, check: CheckIcon, ready: ReadyIcon, question: QuestionIcon, pencil: PencilIcon, sparkles: SparklesIcon, send: SendUpIcon, star: StarIcon, server: MachineIcon,
  lock: LockIcon, alert: AlertIcon, pull: PullRequestIcon, chart: ChartIcon, moon: RestIcon, sun: WakeIcon, spinner: StartingIcon, trend: TrendIcon,
};
/** Between two keyframes of what moves, in seconds. */
const SAMPLE = 1 / 30;

export const PieceFilm = ({ plan }: { plan: Plan }) => <Film plan={plan}>{() => <Pieces all={plan.pieces} lasts={plan.lasts} />}</Film>;

// biome-ignore lint/suspicious/noArrayIndexKey: the pieces of a film never change
const Pieces = ({ all, lasts }: { all: readonly Piece[]; lasts: number }) => all.map((piece, at) => <Drawn key={at} piece={piece} lasts={lasts} />);

const look = (piece: Piece, seconds: number) => {
  const { x, y, scale, opacity, grown } = poseAt(piece, seconds);
  const [wide, tall] = piece.grows?.[0] === 'across' ? [grown, 1] : [1, grown];
  return { opacity, transform: `translate(${x}px, ${y}px) scale(${scale * wide}, ${scale * tall})` };
};

/** A piece, moved by the browser alone from the keyframes of the whole film. */
function Drawn({ piece, lasts }: { piece: Piece; lasts: number }) {
  const started = useContext(FilmClock);
  const box = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const element = box.current, busy = busyOf(piece);
    if (!element || !busy.length) return;
    if (started === null) { Object.assign(element.style, look(piece, lasts)); return; }
    const times = new Set([0, lasts]);
    for (const [from, to] of busy) {
      times.add(Math.max(0, from - 0.001));
      for (let at = from; at < to; at += SAMPLE) times.add(at);
      times.add(to);
    }
    const frames = [...times].filter((at) => at >= 0 && at <= lasts).sort((a, b) => a - b).map((at) => ({ offset: at / lasts, ...look(piece, at) }));
    const moves = element.animate(frames, { duration: lasts * 1000 * TEMPO, fill: 'both' });
    return () => moves.cancel();
  }, [piece, lasts, started]);
  const { x, y, w, h, fill, edge, radius = 0, clip, size = 13, weight = 400, tone = 'text', align, grows } = piece;
  const place = { '--x': `${x}px`, '--y': `${y}px`, '--w': `${w}px`, '--h': `${h}px`, '--r': `${radius}px`, '--size': `${size}px`, '--weight': weight } as CSSProperties;
  return <div ref={box} className="cp-piece" data-fill={fill} data-edge={edge} data-tone={tone} data-align={align} data-clip={clip} data-grows={grows?.[0]} style={place}><Inside piece={piece} />{piece.kids && <Pieces all={piece.kids} lasts={lasts} />}</div>;
}

function Inside({ piece }: { piece: Piece }) {
  const { text, say, typed, climb, before = '', after = '', icon, logo, brand, mark, line, wire, hand, w, h } = piece;
  if (climb) return <span className="cp-piece__words"><Climb from={climb[0]} to={climb[1]} at={climb[2]} over={climb[3]} written={(count) => `${before}${count}${after}`} /></span>;
  const words = text ? t.tour.film[text] : say;
  if (typed && words) return <span className="cp-piece__words"><Typed words={words} at={typed[0]} over={typed[1]} /></span>;
  if (words) return <span className="cp-piece__words">{words}</span>;
  if (icon) { const Icon = ICONS[icon]; return <span className="cp-piece__mark" data-icon={icon}><Icon /></span>; }
  if (logo) return <span className="cp-piece__mark"><ToolMark id={logo} small /></span>;
  if (brand) return <span className="cp-piece__mark"><BrandMark /></span>;
  if (mark) return <span className="cp-piece__mark"><AgentMark name={t.tour.film.triage} about={['review']} /></span>;
  if (hand) return <span className="cp-film__hand"><CursorIcon /></span>;
  if (line) {
    const points = line.map((value, at) => `${(at / (line.length - 1)) * w} ${(1 - value) * h}`).join(' ');
    return <svg aria-hidden="true" className="cp-piece__line" viewBox={`0 0 ${w} ${h}`}><path data-ground d={`M${points}L${w} ${h}L0 ${h}Z`} /><path d={`M${points}`} /></svg>;
  }
  if (wire) {
    const [start, one, two, end] = wire, path = `M${start}C${one} ${two} ${end}`;
    return <svg aria-hidden="true" className="cp-piece__wire" viewBox={`0 0 ${w} ${h}`}><path d={path} /><path data-light pathLength={1} d={path} /></svg>;
  }
  return null;
}
