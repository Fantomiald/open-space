import type { LiveAgent, LivePlan, LiveState } from './team-live.ts';

export const TOUR_PAGES = ['automata', 'pipelines', 'tools', 'mods', 'dashboards'] as const;
export type TourPage = (typeof TOUR_PAGES)[number];

export const readToursSeen = (value: unknown): TourPage[] => (Array.isArray(value) ? TOUR_PAGES.filter((page) => value.includes(page)) : []);

/** Where the pages seen are kept: this browser's preferences. */
export interface Seen { read(): unknown; write(pages: TourPage[]): void }

/** Shows the tour of a page by itself: true once, and never again however it is left. */
export function takeTour(page: TourPage, seen: Seen): boolean {
  const pages = readToursSeen(seen.read());
  if (pages.includes(page)) return false;
  seen.write([...pages, page]);
  return true;
}

export const ROLES = ['lead', 'screen', 'server', 'review', 'tests', 'ship'] as const;
export type Role = (typeof ROLES)[number];
/** What an agent of the factory says: one of its own lines by its place, or what a refusal makes it say. */
export type Said = 0 | 1 | 2 | 'refused' | 'fixes' | 'fixed';
type Beat = readonly [at: number, role: Role, state: LiveState, said: Said | null];

/** Where the camera goes: from when, in how long, the point of the stage it looks at, and how close. */
export type Shot = readonly [at: number, over: number, x: number, y: number, zoom: number];
export interface Film { /** in seconds, then it starts again */ lasts: number; camera: readonly Shot[]; /** when something comes or changes */ cues: readonly number[] }

/** How much of the stage the camera sees at a zoom of 1. */
export const SEEN = { width: 606, height: 538 } as const;
/** How long a film takes to come, and to go before it starts again. */
export const FADES = { in: 0.12, out: 0.22 } as const;

/** The pace of every film: how many seconds one of its own takes. */
export const TEMPO = 1.18;
/** How long the end of a film is held, in its own seconds. */
export const HOLD = 1;

export const settled = (share: number) => 1 - (1 - share) ** 4;
/** The camera leaves softly and takes long to settle. */
const glided = (share: number) => 1 - (1 - share ** 1.25) ** 3.5;
/** How much of a shot the eye sees move. */
export const SEEN_MOVING = 0.6;

export function cameraAt({ camera }: Pick<Film, 'camera'>, seconds: number): { x: number; y: number; zoom: number } {
  let [, , x, y, zoom] = camera[0];
  for (const [at, over, toX, toY, toZoom] of camera.slice(1)) {
    if (seconds <= at) break;
    const share = glided(Math.min(1, (seconds - at) / over));
    x += (toX - x) * share;
    y += (toY - y) * share;
    zoom += (toZoom - zoom) * share;
  }
  return { x, y, zoom };
}

/** A close shot stays small enough to see what is around it: past `NEAR`, only a share of its zoom is kept. */
const NEAR = 1.1, KEPT = 0.55;
export const softened = (camera: readonly Shot[]): readonly Shot[] => camera.map(([at, over, x, y, zoom]) => [at, over, x, y, zoom > NEAR ? Math.round((NEAR + (zoom - NEAR) * KEPT) * 1000) / 1000 : zoom]);

/** A film lasts until the last thing in it is over, and its end is held. */
export const lastsOf = (camera: readonly Shot[], ends: readonly number[]) => Math.round((Math.max(...ends, ...camera.map(([at, over]) => at + over * SEEN_MOVING)) + HOLD) * 100) / 100;

/** The last thing that came, `seconds` into a film. */
export const cueAt = ({ cues }: Film, seconds: number) => cues.findLast((cue) => cue <= seconds) ?? 0;

interface Line extends Film { /** when the agents of each step come */ steps: readonly (readonly [at: number, roles: readonly Role[]])[]; beats: readonly Beat[]; ko?: { from: Role; to: readonly Role[] } }

/** What comes beside the agents: the parts of the request and who takes each, the hand on the Go, what is shipped. */
export const PARTS = { come: [1.65, 1.71, 1.77], taken: [2.15, 2.4, 2.65] } as const;
export const WRITTEN = [{ role: 'screen', at: 0.55, over: 1.6, lines: 128 }, { role: 'server', at: 0.65, over: 1.7, lines: 86 }] as const;
export const GO = { hand: 0.8, /** how long the hand takes to get there */ reaches: 0.64, press: 1.5, shipped: 1.8, checks: [2.1, 2.3, 2.5], lines: 214 } as const;

const DONE: readonly Beat[] = [[0, 'lead', 'ok', 2], [0, 'screen', 'ok', 2], [0, 'server', 'ok', 2]];
const line = ({ beats, steps, camera, cues = [], ko }: Pick<Line, 'beats' | 'steps' | 'camera' | 'ko'> & { cues?: readonly number[] }): Line => {
  const all = [...new Set([0, ...beats.map((beat) => beat[0]), ...steps.map((step) => step[0]), ...cues])].sort((a, b) => a - b);
  return { beats, steps, camera: softened(camera), cues: all, lasts: lastsOf(camera, all), ...(ko ? { ko } : {}) };
};

/** One request, from its ticket to what is shipped. */
export const FACTORY: readonly Line[] = [
  line({
    steps: [[0.35, ['lead']]], cues: [...PARTS.come, ...PARTS.taken],
    camera: [[0, 0, 260, 34, 1.9], [0.3, 1, 260, 92, 1.65], [1.5, 1.1, 260, 224, 1.66]],
    beats: [[0.45, 'lead', 'work', 0], [1.05, 'lead', 'work', 1], [1.65, 'lead', 'work', 2], [2.85, 'lead', 'ok', 2]],
  }),
  line({
    steps: [[0, ['lead']], [0.38, ['screen', 'server']], [2.35, ['review']]],
    camera: [[0, 0, 260, 130, 2.2], [0.02, 1, 260, 200, 1.28], [2.2, 1.1, 260, 262, 1.28]],
    beats: [
      [0, 'lead', 'ok', 2], [0.55, 'screen', 'work', 0], [0.65, 'server', 'work', 0], [1.15, 'screen', 'work', 1], [1.25, 'server', 'work', 1],
      [1.75, 'screen', 'work', 2], [1.85, 'server', 'work', 2], [2.24, 'screen', 'ok', 2], [2.34, 'server', 'ok', 2], [2.6, 'review', 'work', 0],
    ],
  }),
  line({
    steps: [[0, ['lead']], [0, ['screen', 'server']], [0, ['review']]], ko: { from: 'review', to: ['server'] },
    camera: [[0, 0, 260, 378, 1.46], [0.95, 1.1, 292, 250, 1.1], [2, 1.1, 260, 378, 1.46]],
    beats: [...DONE, [0, 'review', 'work', 1], [0.75, 'review', 'ko', 'refused'], [1.3, 'server', 'work', 'fixes'], [1.95, 'server', 'ok', 'fixed'], [1.95, 'review', 'work', 0], [2.65, 'review', 'ok', 2]],
  }),
  line({
    steps: [[0, ['lead']], [0, ['screen', 'server']], [0, ['review']], [0.08, ['ship']]], cues: [GO.hand, GO.press, GO.shipped, ...GO.checks],
    camera: [[0, 0, 260, 495, 1.56], [0.5, 0.95, 260, 465, 2.5], [1.65, 1.1, 260, 520, 1.55]],
    beats: [...DONE, [0, 'review', 'ok', 2], [0.15, 'ship', 'work', 0], [0.75, 'ship', 'go', 1], [1.65, 'ship', 'ok', 2]],
  }),
];

const planOf = (steps: readonly (readonly Role[])[], agent: (role: Role) => LiveAgent, ko?: Line['ko']): LivePlan => ({ steps: steps.map((roles) => roles.map(agent)), ...(ko ? { ko: [ko] } : {}) });

/** The agents of a step of the tour, `seconds` after its film started. */
export function factoryPlan(step: number, seconds: number, words: (role: Role, said: Said | null) => Pick<LiveAgent, 'name' | 'role' | 'says'>): LivePlan {
  const { steps, beats, ko } = FACTORY[step];
  return planOf(steps.filter(([at]) => at <= seconds).map(([, roles]) => roles), (role) => {
    const last = beats.filter((beat) => beat[1] === role && beat[0] <= seconds).at(-1);
    return { id: role, about: [role], ...words(role, last?.[3] ?? null), state: last?.[2] ?? 'wait' };
  }, ko);
}

/** The lines that run at night, side by side: the first is that of the request. */
export const NIGHT: readonly (readonly (readonly Role[])[])[] = [
  [['lead'], ['screen', 'server'], ['review'], ['ship']],
  [['lead'], ['screen'], ['review'], ['ship']],
  [['lead'], ['screen', 'server'], ['tests'], ['ship']],
  [['lead'], ['screen'], ['review'], ['tests']],
  [['lead'], ['screen', 'server'], ['review'], ['tests']],
  [['lead'], ['screen'], ['tests'], ['ship']],
];
const TURN = 0.42;
export const turnOf = (row: number) => TURN - row * 0.03;
/** The counter of what is shipped, and the clock over it, in minutes after 22:00. */
export const DELIVERED = { at: 0.3, /** the lines leave, the counter stays alone */ alone: 2.45, over: 2.3, count: 23, minutes: 9 * 60 } as const;
export const nightComes = (row: number) => (row ? 0.3 + row * 0.05 : 0);
const NIGHT_CAMERA = softened([[0, 0, 127, 174, 2], [0.1, 1.2, 260, 234, 1.07], [2.48, 1.05, 260, 56, 2.1]]);
const NIGHT_LASTS = lastsOf(NIGHT_CAMERA, [DELIVERED.at + DELIVERED.over]);
export const NIGHT_FILM: Film = {
  lasts: NIGHT_LASTS,
  camera: NIGHT_CAMERA,
  cues: [...new Set([0, DELIVERED.at, DELIVERED.alone, ...NIGHT.flatMap((_, row) => [nightComes(row), ...Array.from({ length: Math.ceil(NIGHT_LASTS / turnOf(row)) }, (_turn, at) => Math.round(at * turnOf(row) * 1000) / 1000)])])].sort((a, b) => a - b),
};

export function nightPlan(row: number, seconds: number, name: (role: Role) => string): LivePlan {
  const steps = NIGHT[row];
  const working = Math.floor(seconds / turnOf(row) + 0.01) % (steps.length + 1);
  return planOf(steps, (role) => {
    const at = steps.findIndex((roles) => roles.includes(role));
    return { id: role, name: name(role), about: [role], state: at < working ? 'ok' : at === working ? 'work' : 'wait' };
  });
}

/** How far a counter has climbed: fast, then slower. */
export const climbed = (to: number, at: number, over: number, seconds: number) => Math.round(to * (1 - (1 - Math.min(1, Math.max(0, (seconds - at) / over))) ** 2));
