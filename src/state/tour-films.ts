import { type Film, lastsOf, type Shot, settled, softened } from './page-tour.ts';

export type Fill = 'floor' | 'block' | 'field' | 'node' | 'raised' | 'tint1' | 'tint2' | 'tint3' | 'accent' | 'ok' | 'ask' | 'bad' | 'work';
export type Edge = 'quiet' | 'line' | 'strong' | 'ok' | 'ask' | 'bad' | 'work';
export type Tone = 'text' | 'soft' | 'muted' | 'faint' | 'ok' | 'ask' | 'bad' | 'work' | 'onAccent' | 'onOk';
export type FilmIcon = 'clock' | 'webhook' | 'check' | 'ready' | 'question' | 'pencil' | 'sparkles' | 'send' | 'star' | 'server' | 'lock' | 'alert' | 'pull' | 'chart' | 'moon' | 'sun' | 'spinner' | 'trend';
type Words = keyof typeof import('../i18n/fr/tour.ts').tour.film;
type Point = readonly [x: number, y: number];
type Move = readonly [at: number, over: number, x: number, y: number, scale: number];

/** One thing on the stage of a film: where it is, when it comes, moves and leaves, and what it shows. In the order they are drawn. */
export interface Piece {
  x: number; y: number; w: number; h: number;
  /** it comes then, in `over` seconds, from that far and at that scale; there from the start without either */
  at?: number; over?: number; from?: readonly [x: number, y: number, scale: number];
  until?: number;
  /** each goes to a place, from its own, and a scale */
  moves?: readonly Move[];
  dims?: readonly [at: number, to: number];
  grows?: readonly ['across' | 'up', at: number, over: number];
  fill?: Fill; edge?: Edge; radius?: number; clip?: boolean;
  text?: Words; say?: string; size?: number; weight?: 400 | 500 | 600; tone?: Tone; align?: 'middle' | 'end';
  typed?: readonly [at: number, over: number];
  climb?: readonly [from: number, to: number, at: number, over: number]; before?: string; after?: string;
  icon?: FilmIcon; logo?: string; brand?: boolean; mark?: string;
  /** a chart, each value from 0 to 1 */
  line?: readonly number[];
  /** a curve with a light that runs along it */
  wire?: readonly [Point, Point, Point, Point];
  hand?: boolean;
  kids?: readonly Piece[];
}
export interface PieceFilm extends Film { pieces: readonly Piece[] }

const LEAVES = 0.2;
const COMES = 0.36;

export function poseAt(piece: Piece, seconds: number): { x: number; y: number; scale: number; opacity: number; grown: number } {
  const { at = 0, over = COMES, from, until, moves = [], dims, grows } = piece;
  const comes = from !== undefined || at > 0;
  const share = comes ? (seconds < at ? 0 : settled(Math.min(1, (seconds - at) / over))) : 1;
  const [fromX, fromY, fromScale] = from ?? [0, 14, 1];
  let x = 0, y = 0, scale = 1;
  for (const [start, lasts, toX, toY, toScale] of moves) {
    if (seconds <= start) break;
    const moved = settled(Math.min(1, (seconds - start) / lasts));
    x += (toX - x) * moved;
    y += (toY - y) * moved;
    scale += (toScale - scale) * moved;
  }
  const left = until === undefined ? 1 : 1 - Math.min(1, Math.max(0, (seconds - until) / LEAVES));
  const dimmed = dims && seconds > dims[0] ? 1 + (dims[1] - 1) * Math.min(1, (seconds - dims[0]) / LEAVES) : 1;
  const grown = grows ? (seconds < grows[1] ? 0 : settled(Math.min(1, (seconds - grows[1]) / grows[2]))) : 1;
  return { x: x + fromX * (1 - share), y: y + fromY * (1 - share), scale: scale * (fromScale + (1 - fromScale) * share), opacity: share * left * dimmed, grown };
}

/** When a piece is not still: what its keyframes are taken from, and what the tests read. */
export function busyOf(piece: Piece): (readonly [from: number, to: number])[] {
  const { at = 0, over = COMES, from, until, moves = [], dims, grows } = piece;
  return [
    ...(from || at > 0 ? [[at, at + over] as const] : []), ...(until === undefined ? [] : [[until, until + LEAVES] as const]), ...(dims ? [[dims[0], dims[0] + LEAVES] as const] : []),
    ...moves.map(([start, lasts]) => [start, start + lasts] as const), ...(grows ? [[grows[1], grows[1] + grows[2]] as const] : []),
  ];
}

const box = (x: number, y: number, w: number, h: number, more: Partial<Piece> = {}): Piece => ({ x, y, w, h, ...more });
const text = (x: number, y: number, w: number, key: Words, more: Partial<Piece> = {}): Piece => ({ x, y, w, h: Math.round((more.size ?? 13) * 1.5), text: key, ...more });
const say = (x: number, y: number, w: number, said: string, more: Partial<Piece> = {}): Piece => ({ x, y, w, h: Math.round((more.size ?? 13) * 1.5), say: said, ...more });
const icon = (x: number, y: number, size: number, name: FilmIcon, tone: Tone, more: Partial<Piece> = {}): Piece => ({ x, y, w: size, h: size, icon: name, tone, ...more });
const logo = (x: number, y: number, size: number, id: string, more: Partial<Piece> = {}): Piece => ({ x, y, w: size, h: size, logo: id, ...more });
const card = (x: number, y: number, w: number, h: number, kids: readonly Piece[], more: Partial<Piece> = {}): Piece => ({ x, y, w, h, fill: 'block', edge: 'line', radius: 12, kids, ...more });
const button = (x: number, y: number, w: number, key: Words, more: Partial<Piece> = {}, main = false): Piece => box(x, y, w, 26, { fill: main ? 'accent' : 'tint3', radius: 7, kids: [text(0, 4, w, key, { size: 12, weight: 500, align: 'middle', tone: main ? 'onAccent' : 'text' })], ...more });
/** A tile with a logo or an icon in its middle. */
const tile = (x: number, y: number, side: number, inside: { logo: string } | { icon: FilmIcon; tone: Tone }, more: Partial<Piece> = {}): Piece => {
  const size = Math.round(side * 0.42), place = (side - size) / 2;
  return box(x, y, side, side, { fill: 'block', edge: 'line', radius: Math.round(side * 0.22), kids: ['logo' in inside ? logo(place, place, size, inside.logo) : icon(place, place, size, inside.icon, inside.tone)], ...more });
};
/** A hand that comes to a place and presses there, then goes, or goes on to the next places. */
const hand = (x: number, y: number, at: number, presses: readonly (readonly [at: number, x?: number, y?: number])[], more: { stays?: number } = {}): Piece => {
  let [lastX, lastY] = [0, 0];
  const moves = presses.flatMap(([press, dx = lastX, dy = lastY]): Move[] => {
    const goes: Move[] = dx === lastX && dy === lastY ? [] : [[press - 0.42, 0.4, dx, dy, 1]];
    [lastX, lastY] = [dx, dy];
    return [...goes, [press, 0.08, dx, dy, 0.8], [press + 0.09, 0.16, dx, dy, 1]];
  });
  return { x, y, w: 20, h: 20, at, over: 0.5, from: [70, 54, 1], moves, until: presses.at(-1)![0] + (more.stays ?? 0.3), hand: true };
};
/** Where a request is typed, and its button once it is sent. */
const field = (x: number, y: number, w: number, key: Words, typed: readonly [number, number], sent: number): Piece => box(x, y, w, 50, {
  fill: 'field', edge: 'strong', radius: 12, kids: [
    icon(15, 17, 16, 'sparkles', 'soft'), text(42, 14, w - 92, key, { size: 14, typed }),
    box(w - 38, 11, 28, 28, { fill: 'tint2', radius: 8, kids: [icon(7, 7, 14, 'send', 'muted')] }),
    box(w - 38, 11, 28, 28, { fill: 'accent', radius: 8, at: sent - 0.25, over: 0.2, from: [0, 0, 1], moves: [[sent, 0.08, 0, 0, 0.84], [sent + 0.09, 0.2, 0, 0, 1]], kids: [icon(7, 7, 14, 'send', 'onAccent')] }),
  ],
});
const stars = (x: number, y: number, lit: number, size: number, at?: number): Piece[] => [0, 1, 2, 3, 4].map((star) => icon(x + star * (size + 2), y, size, 'star', star < lit ? 'ask' : 'faint', at === undefined ? {} : { at: at + star * 0.06, from: [0, 0, 0.3], over: 0.3 }));
const toggle = (x: number, y: number, on?: number): Piece[] => [
  box(x, y, 30, 18, { fill: 'tint3', radius: 9, kids: [box(2, 2, 14, 14, { fill: 'tint3', radius: 7 })] }),
  ...(on === undefined ? [] : [box(x, y, 30, 18, { fill: 'accent', radius: 9, at: on, over: 0.15, from: [0, 0, 1], kids: [box(2, 2, 14, 14, { fill: 'floor', radius: 7, moves: [[on, 0.3, 12, 0, 1]] })] })]),
];
/** All that moves in a piece and in what it holds. */
export const toldBy = (piece: Piece): (readonly [from: number, to: number])[] => [
  ...busyOf(piece), ...(piece.typed ? [[piece.typed[0], piece.typed[0] + piece.typed[1]] as const] : []), ...(piece.climb ? [[piece.climb[2], piece.climb[2] + piece.climb[3]] as const] : []),
  ...(piece.kids ?? []).flatMap(toldBy),
];
const film = (camera: readonly Shot[], pieces: readonly Piece[]): PieceFilm => ({ lasts: lastsOf(camera, pieces.flatMap(toldBy).map(([, to]) => to)), camera: softened(camera), cues: [0], pieces });

/* An error falls at night: who starts, what it was asked, what it does, and what is left of it in the morning. */
const AUTOMATA: readonly PieceFilm[] = [
  film([[0, 0, 152, 62, 2.2], [0.05, 0.9, 260, 118, 1.32], [1.35, 1, 260, 172, 1.34]], [
    ...([['clock', 'daily', 49, 40, 0], ['github', 'pullOpens', 265, 40, 0.14], ['sentry', 'errorFalls', 49, 90, 0.2], ['webhook', 'serverCalls', 265, 90, 0.26]] as const).map(([mark, words, x, y, at]) => box(x, y, 206, 42, {
      fill: 'block', edge: 'line', radius: 10, ...(at ? { at } : {}), ...(words === 'errorFalls' ? {} : { dims: [0.98, 0.35] as const }),
      kids: [mark === 'github' || mark === 'sentry' ? logo(13, 13, 16, mark) : icon(13, 13, 16, mark, 'soft'), text(39, 11, 160, words, { weight: 500 })],
    })),
    box(49, 90, 206, 42, { edge: 'work', radius: 10, at: 0.95, over: 0.2, from: [0, 0, 1.06], kids: [icon(178, 13, 16, 'check', 'work')] }),
    box(0, 0, 520, 300, { at: 1.1, from: [0, 0, 1], wire: [[152, 133], [152, 180], [260, 160], [260, 206]] }),
    card(85, 207, 350, 68, [
      box(14, 18, 32, 32, { mark: 'triage' }), text(58, 13, 200, 'triage', { weight: 600 }), text(58, 34, 200, 'onError', { size: 12, tone: 'muted', at: 1.6 }),
      text(232, 24, 62, 'active', { size: 12, weight: 500, tone: 'ok', align: 'end', at: 2.1 }), ...toggle(306, 25, 1.95),
    ], { at: 1.3, from: [0, 22, 0.96] }),
    hand(204, 114, 0.3, [[0.9]]), hand(408, 236, 1.5, [[1.95]]),
  ]),
  film([[0, 0, 260, 45, 1.6], [0.95, 1, 260, 150, 1.3], [2.1, 0.9, 260, 159, 1.6]], [
    field(80, 20, 360, 'asked', [0.05, 0.95], 1.15),
    card(80, 84, 360, 176, (([['when', 'onError', 1.45], ['folder', null, 1.62], ['withTool', null, 1.79], ['limit', 'limitSet', 1.96]] as const).flatMap(([name, value, at], row) => [
      ...(row ? [box(0, row * 44, 358, 1, { fill: 'tint2' })] : []),
      text(16, row * 44 + 12, 120, name, { weight: 500 }),
      box(158, row * 44 + 8, 188, 28, { fill: 'field', edge: 'line', radius: 7, at, from: [18, 0, 1], kids: value ? [text(10, 5, 168, value, { size: 12, align: 'end' })] : row === 1 ? [say(10, 5, 168, '~/boutique', { size: 12, align: 'end' })] : [logo(118, 7, 14, 'sentry'), say(138, 5, 40, 'Sentry', { size: 12, align: 'end' })] }),
    ])), { at: 1.25, from: [0, 24, 0.97] }),
    box(80, 84, 360, 176, { edge: 'ok', radius: 12, at: 2.4, from: [0, 0, 1.03] }),
    box(212, 270, 96, 28, { fill: 'ok', radius: 14, at: 2.45, from: [0, 10, 0.7], kids: [icon(13, 7, 14, 'check', 'onOk'), text(33, 5, 56, 'ready', { size: 12, weight: 600, tone: 'onOk' })] }),
  ]),
  film([[0, 0, 260, 41, 1.66], [0.25, 1, 260, 176, 1.3], [1.95, 1, 260, 204, 1.48]], [
    box(90, 14, 340, 52, { fill: 'field', edge: 'bad', radius: 12, from: [0, -46, 1], over: 0.45, until: 1.95, kids: [logo(14, 17, 18, 'sentry'), text(44, 7, 190, 'crash', { weight: 600 }), text(44, 26, 190, 'crashTimes', { size: 12, tone: 'muted' }), icon(262, 19, 14, 'moon', 'muted'), say(282, 16, 46, '03:12', { weight: 500, tone: 'soft' })] }),
    card(70, 86, 380, 236, [
      icon(14, 13, 16, 'spinner', 'work', { until: 2.5 }), icon(14, 13, 16, 'ready', 'ok', { at: 2.6, from: [0, 0, 0.4] }), text(40, 11, 180, 'triage', { weight: 600 }),
      say(310, 11, 56, '03:12', { tone: 'muted', align: 'end', until: 1.2 }), say(310, 11, 56, '03:14', { tone: 'muted', align: 'end', at: 1.3, until: 2.1 }), say(310, 11, 56, '03:16', { tone: 'muted', align: 'end', at: 2.2 }),
      box(0, 42, 378, 1, { fill: 'tint2' }),
      box(14, 56, 340, 20, { at: 0.6, kids: [logo(0, 3, 14, 'sentry'), text(24, 0, 300, 'errorsRead', { tone: 'muted' })] }),
      text(14, 86, 350, 'finding', { at: 0.95 }),
      box(14, 116, 340, 20, { at: 1.4, kids: [icon(0, 3, 14, 'pencil', 'muted'), say(24, 0, 84, 'checkout.ts', { tone: 'muted' }), { ...say(108, 0, 34, '', { tone: 'ok', weight: 600 }), climb: [0, 6, 1.4, 0.5], before: '+' }, { ...say(140, 0, 34, '', { tone: 'bad', weight: 600 }), climb: [0, 2, 1.4, 0.5], before: '-' }] }),
      box(176, 148, 188, 34, { fill: 'tint3', radius: 12, at: 1.8, from: [30, 6, 0.95], kids: [text(12, 7, 164, 'addTest', { align: 'middle' })] }),
      box(14, 198, 340, 20, { at: 2.2, kids: [icon(0, 3, 14, 'check', 'ok'), text(24, 0, 160, 'testsPass', {}), { ...say(190, 0, 150, '', { tone: 'ok', weight: 600, align: 'end' }), climb: [0, 121, 2.2, 0.65], after: ' / 121' }] }),
    ], { at: 0.35, from: [0, 30, 0.95], over: 0.5 }),
  ]),
  film([[0, 0, 260, 61, 1.58], [0.95, 0.9, 260, 128, 1.26], [1.9, 1, 260, 194, 1.42]], [
    card(80, 30, 360, 62, [icon(16, 23, 16, 'question', 'ask'), text(44, 11, 180, 'asksYou', { weight: 600 }), text(44, 31, 180, 'publish', { size: 12, tone: 'muted' }), button(230, 18, 56, 'yes', { moves: [[0.8, 0.08, 0, 0, 0.88], [0.9, 0.16, 0, 0, 1]] }, true), button(294, 18, 52, 'no')], { edge: 'ask', from: [0, 18, 0.96], until: 0.86 }),
    card(80, 30, 360, 62, [icon(16, 23, 16, 'ready', 'ok'), text(44, 11, 220, 'online', { weight: 600 }), text(44, 31, 220, 'triage', { size: 12, tone: 'muted' }), say(270, 20, 76, '08:00', { tone: 'muted', align: 'end' }), icon(290, 23, 14, 'sun', 'ask')], { edge: 'ok', at: 1.03, from: [0, 0, 1.04] }),
    hand(352, 64, 0.25, [[0.8]], { stays: 0.15 }),
    ...([['recap', 4], ['packages', 9], ['links', 2]] as const).map(([name, minutes], row) => box(80, 104 + row * 42, 360, 36, { fill: 'block', edge: 'quiet', radius: 10, at: 1.2 + row * 0.07, kids: [icon(14, 11, 14, 'check', 'ok', { at: 1.4 + row * 0.12, from: [0, 0, 0.3] }), text(40, 8, 200, name, { tone: 'soft' }), say(276, 8, 70, `${minutes} min`, { tone: 'muted', align: 'end' })] })),
    text(80, 252, 360, 'calmNight', { size: 24, weight: 600, align: 'middle', at: 2, from: [0, 20, 0.92] }),
    text(80, 290, 360, 'calmNote', { tone: 'muted', align: 'middle', at: 2.3 }),
  ]),
];

/* A tool signed in to once: who gets it, who may use it, and one of the user's own beside the others. */
const WALL = ['github', 'sentry', 'figma', 'slack', 'linear', 'notion', 'stripe', 'supabase', 'cloudflare'];
const AGENTS = [['Claude', 'claude'], ['Codex', 'openai'], ['Gemini', 'gemini']] as const;
const ROWS = [20, 104, 188];
const TOOLS: readonly PieceFilm[] = [
  film([[0, 0, 260, 51, 1.95], [0.95, 0.9, 260, 190, 1.35], [2, 0.9, 260, 251, 1.62]], [
    card(110, 20, 300, 62, [tile(12, 12, 36, { logo: 'linear' }), say(60, 11, 110, 'Linear', { weight: 600 }), text(60, 31, 130, 'tickets', { size: 12, tone: 'muted' }),
      button(196, 17, 92, 'connect', { moves: [[0.6, 0.08, 0, 0, 0.9], [0.69, 0.16, 0, 0, 1]], until: 0.78 }, true),
      icon(234, 22, 16, 'spinner', 'work', { at: 0.75, over: 0.15, from: [0, 0, 1], until: 1 }),
      box(190, 17, 98, 26, { at: 1.05, from: [0, 0, 0.8], kids: [icon(82, 5, 16, 'ready', 'ok'), text(0, 4, 76, 'connected', { size: 12, weight: 600, tone: 'ok', align: 'end' })] }),
    ], { from: [0, 16, 0.96], until: 2.05 }),
    box(110, 20, 300, 62, { edge: 'ok', radius: 12, at: 1.05, from: [0, 0, 1.05], until: 2.05 }),
    hand(385, 52, 0.1, [[0.6]]),
    ...WALL.map((id, at) => tile(145 + (at % 3) * 82, 108 + Math.floor(at / 3) * 82, 66, { logo: id }, { at: 1.15 + at * 0.045, from: [0, 24, 0.8] })),
    ...WALL.map((_, at) => box(197 + (at % 3) * 82, 160 + Math.floor(at / 3) * 82, 20, 20, { fill: 'ok', radius: 10, at: 1.65 + at * 0.06, from: [0, 0, 0.2], kids: [icon(4, 4, 12, 'check', 'onOk')] })),
  ]),
  film([[0, 0, 86, 130, 1.9], [0.3, 1, 300, 130, 0.99], [1.9, 1, 450, 130, 1.58]], [
    ...ROWS.map((y, at) => box(0, 0, 600, 260, { wire: [[62, y + 26], [110, y + 26], [110, 130], [158, 130]], at: 0.08 + at * 0.08, from: [0, 0, 1] })),
    ...ROWS.map((y, at) => box(0, 0, 600, 260, { wire: [[222, 130], [270, 130], [270, y + 26], [318, y + 26]], at: 0.6 + at * 0.1, from: [0, 0, 1] })),
    ...ROWS.map((y, at) => tile(10, y, 52, { logo: ['linear', 'sentry', 'figma'][at] }, at ? { at: 0.04 * at, from: [-20, 0, 1] } : {})),
    box(158, 98, 64, 64, { fill: 'node', edge: 'strong', radius: 16, moves: [[0.5, 0.12, 0, 0, 1.12], [0.64, 0.3, 0, 0, 1]], kids: [box(19, 19, 26, 26, { brand: true })] }),
    ...AGENTS.map(([, id], at) => tile(318, ROWS[at], 52, { logo: id }, { dims: [0, 1] })),
    ...AGENTS.map((_, at) => box(318, ROWS[at], 52, 52, { edge: 'ok', radius: 11, at: 0.95 + at * 0.12, from: [0, 0, 1.2] })),
    ...(['ticketRead', 'errorsRead', 'designRead'] as const).map((key, at) => box(386, ROWS[at] + 6, 204, 40, { fill: 'field', edge: 'line', radius: 10, at: 1.35 + at * 0.28, from: [-26, 0, 0.94], kids: [logo(12, 12, 16, ['linear', 'sentry', 'figma'][at]), text(38, 10, 138, key, { weight: 500 }), icon(178, 12, 16, 'check', 'ok', { at: 1.6 + at * 0.28, from: [0, 0, 0.3] })] })),
  ]),
  film([[0, 0, 260, 118, 1.62], [0.7, 0.9, 260, 128, 1.4], [1.7, 1, 260, 156, 1.58]], [
    card(85, 16, 350, 204, [
      tile(14, 12, 36, { logo: 'sentry' }), say(62, 11, 160, 'Sentry', { weight: 600 }), text(62, 31, 200, 'whoUses', { size: 12, tone: 'muted' }),
      ...AGENTS.flatMap(([name, id], row) => {
        const y = 60 + row * 48, on = [0.62, 1.1, undefined][row];
        return [
          box(0, y, 348, 1, { fill: 'tint2' }), logo(18, y + 15, 18, id), say(50, y + 14, 100, name, { weight: 500, ...(on === undefined ? { dims: [1.5, 0.5] as const } : {}) }),
          text(150, y + 15, 138, 'noAccess', { size: 12, tone: 'faint', align: 'end', ...(on === undefined ? { until: 1.5 } : { until: on }) }),
          ...(on === undefined ? [box(190, y + 14, 98, 20, { at: 1.66, from: [0, 0, 0.9], kids: [icon(0, 3, 14, 'lock', 'muted'), text(18, 1, 80, 'noAccess', { size: 12, weight: 500, tone: 'muted', align: 'end' })] })] : [text(150, y + 15, 138, 'access', { size: 12, weight: 600, tone: 'ok', align: 'end', at: on + 0.18, from: [0, 0, 0.9] })]),
          ...toggle(302, y + 15, on),
        ];
      }),
    ], { from: [0, 14, 1] }),
    hand(400, 104, 0.08, [[0.62], [1.1, 0, 48]]),
    box(85, 234, 350, 54, { fill: 'field', edge: 'ask', radius: 12, at: 1.72, from: [0, 24, 0.95], kids: [logo(16, 18, 18, 'openai'), text(46, 17, 190, 'wantsToWrite', { weight: 500 }), button(244, 14, 92, 'allow', { at: 1.88, from: [10, 0, 0.9], moves: [[2.5, 0.08, 0, 0, 0.9], [2.59, 0.16, 0, 0, 1]], until: 2.62 }, true), box(250, 14, 86, 26, { at: 2.74, from: [0, 0, 0.8], kids: [icon(70, 5, 16, 'ready', 'ok'), text(0, 4, 64, 'allowed', { size: 12, weight: 600, tone: 'ok', align: 'end' })] })] }),
    box(85, 234, 350, 54, { edge: 'ok', radius: 12, at: 2.68, from: [0, 0, 1.04] }),
    hand(406, 268, 2, [[2.5]], { stays: 0.25 }),
  ]),
  film([[0, 0, 260, 45, 1.6], [0.85, 1, 260, 140, 1.3], [2, 0.9, 260, 214, 1.6]], [
    { ...field(80, 20, 360, 'address', [0.04, 0.72], 0.9), until: 2 },
    card(80, 84, 360, 62, [tile(12, 12, 36, { icon: 'server', tone: 'text' }), text(60, 11, 180, 'company', { weight: 600 }), text(60, 31, 180, 'looksForTools', { size: 12, tone: 'muted', until: 1.62 }), text(60, 31, 180, 'toolsFound', { size: 12, tone: 'ok', weight: 500, at: 1.74 }), icon(326, 23, 16, 'spinner', 'work', { until: 1.62 }), icon(326, 23, 16, 'ready', 'ok', { at: 1.74, from: [0, 0, 0.3] })], { at: 1, from: [0, 24, 0.96] }),
    ...(['toolClients', 'toolStock', 'toolBills', 'toolOrders', 'toolStaff', 'toolStats'] as const).map((key, at) => box(80 + (at % 3) * 122, 158 + Math.floor(at / 3) * 40, 116, 32, { fill: 'block', edge: 'quiet', radius: 9, at: 1.8 + at * 0.05, from: [0, 16, 0.9], kids: [text(0, 6, 114, key, { size: 12, weight: 500, tone: 'soft', align: 'middle' })] })),
    ...['github', 'sentry', 'linear', 'figma'].map((id, at) => tile([92, 164, 308, 380][at], 262, 48, { logo: id }, { at: 2.1 + at * 0.05, from: [at < 2 ? -24 : 24, 0, 1] })),
    tile(232, 258, 56, { icon: 'server', tone: 'ok' }, { edge: 'ok', at: 2.4, from: [0, -60, 1.1], over: 0.45 }),
    text(110, 324, 300, 'besideOthers', { weight: 500, tone: 'soft', align: 'middle', at: 2.55 }),
  ]),
];

/* A sentence that becomes a screen: asked, built, kept up to date, and put to work. */
const SHARES = [0.88, 0.5, 0.2, 0.1, 0.06];
const reviewsHead = (side: Piece[]): Piece[] => [icon(14, 13, 16, 'star', 'muted'), text(40, 11, 120, 'reviews', { weight: 600 }), ...side, box(0, 42, 358, 1, { fill: 'tint2' })];
const rating = (said: Words, more: Partial<Piece> = {}) => text(0, 0, 92, said, { size: 24, weight: 600, ...more });
const review = (y: number, lit: number, key: Words, more: Partial<Piece> = {}): Piece => box(14, y, 330, 48, { kids: [...stars(0, 4, lit, 12), text(0, 22, 330, key, {}), box(0, 50, 330, 1, { fill: 'tint2' })], ...more });
const MODS: readonly PieceFilm[] = [
  film([[0, 0, 260, 45, 1.6], [1.15, 1.1, 260, 167, 1.4]], [
    field(80, 20, 360, 'reviewsAsked', [0.04, 1.06], 1.25),
    card(80, 84, 360, 230, [
      ...reviewsHead([text(190, 12, 132, 'building', { size: 12, tone: 'muted', align: 'end' }), icon(330, 14, 14, 'spinner', 'work')]),
      box(14, 58, 72, 30, { fill: 'tint2', radius: 8, at: 1.6, until: 2.35 }), box(14, 58, 92, 36, { at: 2.4, from: [0, 0, 0.7], kids: [rating('rating')] }),
      ...SHARES.map((_, row) => box(150, 62 + row * 11, 194, 5, { fill: 'tint2', radius: 2, at: 1.68 + row * 0.06, from: [24, 0, 1] })),
      box(14, 132, 120, 12, { fill: 'tint2', radius: 4, at: 2, from: [24, 0, 1] }), box(14, 154, 300, 12, { fill: 'tint2', radius: 4, at: 2.08, from: [24, 0, 1] }), box(14, 182, 330, 34, { fill: 'tint1', radius: 8, at: 2.16, from: [24, 0, 1] }),
    ], { at: 1.35, from: [0, 40, 0.94], over: 0.5 }),
  ]),
  film([[0, 0, 260, 190, 1.6], [0.35, 1, 260, 204, 1.34], [2.35, 1, 260, 216, 1.58]], [
    card(80, 84, 360, 230, [
      ...reviewsHead([text(190, 12, 132, 'building', { size: 12, tone: 'muted', align: 'end', until: 1.95 }), icon(330, 14, 14, 'spinner', 'work', { until: 1.95 }), box(260, 11, 86, 20, { at: 2.1, kids: [box(80, 7, 6, 6, { fill: 'ok', radius: 3 }), text(0, 1, 74, 'justNow', { size: 12, tone: 'muted', align: 'end' })] })]),
      box(14, 54, 92, 62, { moves: [[2.5, 0.45, 18, 6, 1.38]], kids: [rating('rating'), ...stars(0, 40, 5, 14, 0.08)] }),
      ...SHARES.flatMap((share, row) => [box(166, 62 + row * 11, 178, 5, { fill: 'tint2', radius: 2 }), box(166, 62 + row * 11, Math.round(178 * share), 5, { fill: 'ask', radius: 2, grows: ['across', 0.4 + row * 0.07, 0.5] })]),
      box(0, 128, 358, 1, { fill: 'tint2' }),
      box(14, 138, 330, 42, { at: 0.95, kids: [...stars(0, 2, 4, 12), text(0, 18, 330, 'review')] }),
      box(14, 184, 330, 36, { fill: 'tint1', radius: 8, at: 1.3, kids: [icon(10, 11, 14, 'sparkles', 'muted'), text(32, 8, 210, 'answer', { size: 12, tone: 'soft', typed: [1.35, 0.5] }), button(250, 5, 74, 'send', { at: 1.9, from: [0, 0, 0.8] })] }),
    ]),
    box(264, 326, 176, 34, { fill: 'accent', radius: 12, at: 2.1, from: [30, 10, 0.9], kids: [text(0, 7, 176, 'bigger', { weight: 500, tone: 'onAccent', align: 'middle' })] }),
  ]),
  film([[0, 0, 260, 199, 1.6], [0.05, 1, 260, 200, 1.38], [1.9, 1, 260, 199, 1.58]], [
    card(80, 84, 360, 230, [
      ...reviewsHead([box(260, 11, 86, 20, { kids: [box(80, 7, 6, 6, { fill: 'ok', radius: 3, moves: [[0.3, 0.2, 0, 0, 1.8], [0.5, 0.3, 0, 0, 1], [1, 0.2, 0, 0, 1.8], [1.2, 0.3, 0, 0, 1], [1.7, 0.2, 0, 0, 1.8], [1.9, 0.3, 0, 0, 1]] }), text(0, 1, 74, 'justNow', { size: 12, tone: 'muted', align: 'end' })] })]),
      box(14, 52, 92, 36, { until: 1.85, kids: [rating('rating')] }), box(14, 52, 92, 36, { at: 2.02, from: [0, 16, 0.8], kids: [rating('ratingUp', { tone: 'ok' })] }), icon(62, 62, 18, 'trend', 'ok', { at: 2.15, from: [0, 14, 0.5] }),
      { ...say(190, 54, 154, '', { size: 19, weight: 600, align: 'end' }), climb: [128, 131, 0.3, 1.7] }, text(190, 78, 154, 'reviewsCount', { size: 12, tone: 'muted', align: 'end' }),
      box(0, 104, 358, 124, { clip: true, kids: [box(0, 0, 358, 124, { moves: [[0.3, 0.45, 0, 58, 1], [1, 0.45, 0, 116, 1], [1.7, 0.45, 0, 174, 1]], kids: [review(-168, 5, 'reviewThree'), review(-110, 5, 'reviewTwo'), review(-52, 4, 'reviewOne'), review(6, 4, 'review'), review(64, 5, 'reviewOld')] })] }),
    ]),
  ]),
  film([[0, 0, 260, 146, 1.6], [0.75, 0.9, 260, 200, 1.38], [1.9, 1, 260, 200, 1.58]], [
    card(80, 84, 360, 124, [
      ...reviewsHead([box(260, 11, 86, 20, { kids: [box(80, 7, 6, 6, { fill: 'ok', radius: 3 }), text(0, 1, 74, 'justNow', { size: 12, tone: 'muted', align: 'end' })] })]),
      ...stars(14, 60, 1, 13), text(14, 82, 230, 'badReview', { weight: 500 }),
      button(254, 70, 90, 'fix', { moves: [[0.7, 0.08, 0, 0, 0.88], [0.79, 0.16, 0, 0, 1]], until: 2.46 }, true),
      box(248, 70, 98, 26, { at: 2.58, from: [0, 0, 0.8], kids: [icon(82, 5, 16, 'ready', 'ok'), text(0, 4, 76, 'fixed', { size: 12, weight: 600, tone: 'ok', align: 'end' })] }),
    ]),
    hand(408, 170, 0.12, [[0.7]]),
    card(80, 222, 360, 92, [
      icon(16, 17, 16, 'spinner', 'work', { until: 2.24 }), icon(16, 17, 16, 'ready', 'ok', { at: 2.34, from: [0, 0, 0.3] }), text(44, 14, 290, 'crash', { weight: 600 }),
      text(44, 36, 290, 'seeking', { size: 12, tone: 'muted', until: 1.5 }), text(44, 36, 290, 'found', { size: 12, tone: 'soft', at: 1.6, until: 2.24 }), text(44, 36, 290, 'fixReady', { size: 12, weight: 500, tone: 'ok', at: 2.35 }),
      box(44, 64, 300, 6, { fill: 'tint2', radius: 3 }), box(44, 64, 300, 6, { fill: 'work', radius: 3, grows: ['across', 0.95, 1.5], until: 2.34 }), box(44, 64, 300, 6, { fill: 'ok', radius: 3, at: 2.3, from: [0, 0, 1] }),
    ], { at: 0.85, from: [0, 30, 0.94], over: 0.45 }),
  ]),
];

/* The mods of a day land on one board, are asked for, moved by hand, then live on a screen of their own. */
const SPIKE = [0.13, 0.17, 0.13, 0.2, 0.17, 0.27, 0.23, 0.78, 0.33, 0.23, 0.2, 0.23, 0.17, 0.2];
const CLIMBS = [0.2, 0.28, 0.24, 0.42, 0.36, 0.6, 0.54, 0.76, 0.7, 0.9, 0.97];
const BARS = [0.3, 0.45, 0.4, 0.6, 0.5, 0.75, 0.65, 0.45, 0.55, 0.85, 1, 0.8];
type Mod = 'errors' | 'pulls' | 'reviews' | 'sales';
const MOD: Record<Mod, { icon: FilmIcon; name: Words; note: Words; count: number }> = {
  errors: { icon: 'alert', name: 'errors', note: 'newToday', count: 7 }, pulls: { icon: 'pull', name: 'pulls', note: 'toReview', count: 12 },
  reviews: { icon: 'star', name: 'reviews', note: 'reviewsCount', count: 131 }, sales: { icon: 'chart', name: 'sales', note: 'salesToday', count: 128 },
};
/** A mod on a board: its figure climbs and its chart rises from `at`. */
function modTile(mod: Mod, x: number, y: number, w: number, h: number, at: number, more: Partial<Piece> = {}, count: readonly [number, number, number] = [0, MOD[mod].count, 0.7]): Piece {
  const look = MOD[mod], top = 76, high = h - top - 12, wide = w - 28, step = (wide + 4) / BARS.length;
  const chart: Piece[] = mod === 'pulls' ? BARS.map((share, bar) => { const tall = Math.round(high * share); return box(14 + bar * step, top + high - tall, step - 4, tall, { fill: 'work', radius: 2, grows: ['up', at + bar * 0.025, 0.5] }); })
    : mod === 'reviews' ? SHARES.flatMap((share, row) => [box(14, top + 2 + (row * (high - 6)) / 5, wide, 5, { fill: 'tint2', radius: 2 }), box(14, top + 2 + (row * (high - 6)) / 5, Math.round(wide * share), 5, { fill: 'ask', radius: 2, grows: ['across', at + row * 0.05, 0.5] })])
    : [box(14, top, wide, high, { line: mod === 'errors' ? SPIKE : CLIMBS, tone: mod === 'errors' ? 'bad' : 'ok', grows: ['up', at, 0.6] })];
  return card(x, y, w, h, [
    icon(14, 12, 14, look.icon, 'muted'), text(36, 9, w - 60, look.name, { weight: 600 }),
    { ...say(14, 34, 90, '', { size: 19, weight: 600 }), climb: [count[0], count[1], at, count[2]] }, text(14, 58, w - 28, look.note, { size: 11, tone: 'muted' }), ...chart,
  ], { edge: 'quiet', ...more });
}
const PLACES: readonly Point[] = [[12, 50], [264, 50], [12, 206], [264, 206]];
const board = (order: readonly Mod[], at: number): Piece[] => order.map((mod, place) => modTile(mod, ...PLACES[place], 244, 148, at));
const tab = (x: number, w: number, key: Words, more: Partial<Piece> = {}): Piece => box(x, 4, w, 32, { radius: 9, kids: [text(0, 6, w, key, { weight: 500, align: 'middle', tone: 'soft' })], ...more });
const DASHBOARDS: readonly PieceFilm[] = [
  film([[0, 0, 134, 116, 2], [0.02, 0.9, 260, 180, 1.16], [1.55, 0.9, 260, 182, 1.16]], [
    tab(12, 110, 'morning'), tab(128, 140, 'releaseDay'),
    box(12, 4, 110, 32, { edge: 'strong', radius: 9, until: 1.3 }), box(128, 4, 140, 32, { edge: 'strong', radius: 9, at: 1.32, from: [-30, 0, 1] }),
    ...(['errors', 'pulls', 'reviews', 'sales'] as const).map((mod, place) => modTile(mod, ...PLACES[place], 244, 148, 0.1 + place * 0.1, { ...(place ? { at: 0.12 + place * 0.07 } : {}), from: [place % 2 ? 150 : -60, place > 1 ? 120 : -40, 0.8], over: 0.55, until: 1.35 + place * 0.03 })),
    hand(252, 24, 0.75, [[1.28]]),
    modTile('sales', 12, 50, 496, 148, 1.6, { at: 1.5, from: [0, 40, 0.94], over: 0.45 }), modTile('errors', 12, 206, 244, 148, 1.75, { at: 1.6, from: [0, 40, 0.94], over: 0.45 }), modTile('reviews', 264, 206, 244, 148, 1.85, { at: 1.68, from: [0, 40, 0.94], over: 0.45 }, [0, 131, 0.8]),
  ]),
  film([[0, 0, 260, 30, 1.6], [0.4, 1, 260, 180, 1.14], [1.75, 0.9, 260, 196, 1.16]], [
    field(80, 5, 360, 'boardAsked', [0.04, 1.3], 1.5),
    modTile('errors', 12, 70, 244, 304, 0.55, { at: 0.48, from: [-90, 60, 0.85], over: 0.5 }), modTile('reviews', 264, 70, 244, 148, 0.98, { at: 0.9, from: [110, 20, 0.85], over: 0.5 }), modTile('sales', 264, 226, 244, 148, 1.45, { at: 1.36, from: [110, 60, 0.85], over: 0.5 }, [0, 128, 1]),
    box(10, 68, 500, 308, { edge: 'ok', radius: 14, at: 2, from: [0, 0, 1.03], until: 2.5 }),
  ]),
  film([[0, 0, 140, 124, 1.9], [0.02, 1.1, 260, 190, 1.16], [1.7, 0.9, 260, 202, 1.16]], [
    modTile('reviews', ...PLACES[2], 244, 148, -1, { moves: [[2, 0.4, 0, 0, 1]], until: 1.72 }), modTile('sales', ...PLACES[3], 244, 148, -1, { until: 1.72 }),
    modTile('pulls', ...PLACES[1], 244, 148, -1, { moves: [[0.72, 0.45, -252, 0, 1]] }),
    modTile('errors', ...PLACES[0], 244, 148, -1, { edge: 'strong', moves: [[0.42, 0.15, 0, -4, 1.05], [0.6, 0.5, 252, 0, 1.05], [1.12, 0.25, 252, 0, 1]] }),
    modTile('sales', 12, 206, 496, 148, 1.8, { at: 1.74, from: [60, 0, 0.92], over: 0.45 }),
    { ...hand(150, 62, 0.05, [[0.42], [1.05, 252, 0]], { stays: 0.1 }), moves: [[0.42, 0.1, 0, 0, 0.82], [0.6, 0.5, 252, 0, 0.82], [1.12, 0.15, 252, 0, 1]], until: 1.25 },
    { ...hand(262, 340, 1.2, [[1.55]]), from: [60, -60, 1], over: 0.35, moves: [[1.55, 0.1, 0, 0, 0.82], [1.66, 0.45, -236, 0, 0.82], [2.15, 0.15, -236, 0, 1]], until: 2.3 },
    box(12, 206, 496, 148, { edge: 'ok', radius: 12, at: 2.2, from: [0, 0, 1.02], until: 2.6 }),
  ]),
  film([[0, 0, 134, 262, 2], [0.02, 1.5, 260, 206, 1], [2.3, 1, 260, 190, 1.09]], [
    box(-8, 32, 536, 342, { fill: 'raised', radius: 18 }), box(0, 40, 520, 326, { fill: 'floor', radius: 12 }),
    box(215, 374, 90, 34, { fill: 'raised' }), box(165, 406, 190, 8, { fill: 'raised', radius: 4 }),
    ...board(['errors', 'pulls'], 0.35), modTile('sales', ...PLACES[2], 244, 148, 0.05, {}, [104, 164, 2.6]), modTile('reviews', ...PLACES[3], 244, 148, 1.1, {}, [128, 134, 1.6]),
    ...[0.55, 1.15, 1.75, 2.35].map((at, sale) => box(150 - (sale % 2) * 22, 236, 96, 26, { fill: 'ok', radius: 13, at, from: [0, 16, 0.7], over: 0.3, moves: [[at + 0.3, 0.5, 0, -14, 1]], until: at + 0.45, kids: [text(0, 4, 96, 'newSale', { size: 12, weight: 600, tone: 'onOk', align: 'middle' })] })),
  ]),
];

export const PIECE_FILMS = { automata: AUTOMATA, tools: TOOLS, mods: MODS, dashboards: DASHBOARDS } as const;
