import type { MarkKind } from './agent-mark.ts';

type Light = (x: number, y: number) => number;

const bell = (distance: number, width: number) => Math.exp(-((distance / width) ** 2));
const spot = (x: number, y: number, centerX: number, centerY: number, width: number) => bell(Math.hypot(x - centerX, y - centerY), width);

const LIGHTS: Record<MarkKind, Light> = {
  lead: (x, y) => (y > 0 ? bell(Math.abs(x) - 0.62, 0.27) : bell(Math.hypot(x, y) - 0.62, 0.27)),
  code: (x, y) => bell((x + y) * 0.71, 0.34),
  review: (x, y) => bell(Math.hypot(x, y) - 0.66, 0.25),
  test: (x, y) => Math.max(spot(x, y, 0.52, -0.52, 0.52), spot(x, y, -0.52, 0.52, 0.52)),
  write: (x, y) => bell(y - 0.5 * Math.sin(x * 3.1), 0.3),
  deploy: (x, y) => bell(y + 0.75 - Math.abs(x) * 1.2, 0.32),
  design: (_, y) => bell(Math.max(0, 0.75 - y), 0.75),
  legal: (x, y) => bell(Math.hypot(x, y) - 0.66, 0.3) * (x < 0.25 ? 1 : 0.05),
  health: (x, y) => Math.max(bell(x, 0.24), bell(y, 0.24)),
  translate: (x) => bell(Math.abs(x) - 0.62, 0.24),
  merge: (x, y) => (y < 0 ? bell(Math.abs(x) + y * 0.9, 0.3) : bell(x, 0.26)),
  data: (x, y) => (y > -x * 0.8 - 0.05 ? 1 : 0.02),
  store: (_, y) => bell(Math.abs(y) - 0.62, 0.24),
  research: (x, y) => Math.max(bell(Math.hypot(x + 0.25, y + 0.25) - 0.5, 0.24), x > 0.1 && y > 0.1 ? bell(x - y, 0.24) : 0),
  money: (x, y) => bell(Math.abs(x) + Math.abs(y) - 0.85, 0.28),
  plan: (x, y) => Math.max(bell(x + 0.66, 0.24), bell(y - 0.66, 0.24)),
  grow: (x, y) => bell(Math.hypot(x + 1, y - 1) - 1.35, 0.32),
  agent: (x, y) => spot(x, y, 0, 0, 0.8),
};

const LEVELS = 6;
const VIEW = 100;
const SIDES = [[0, -1], [1, 0], [0, 1], [-1, 0]] as const;
const drawn = new Map<string, readonly { d: string; level: number }[]>();

export function lightDots(kind: MarkKind, side: number, small: boolean): readonly { d: string; level: number }[] {
  const key = `${kind}-${side}-${small}`;
  const known = drawn.get(key);
  if (known) return known;
  const at = LIGHTS[kind];
  const [sunX, sunY] = SIDES[side];
  const cells = small ? 5 : 7;
  const pitch = 80 / cells;
  const start = VIEW / 2 - (pitch * (cells - 1)) / 2;
  const lights = Array.from({ length: cells * cells }, (_, index) => {
    const x = ((index % cells) / (cells - 1) - 0.5) * 2;
    const y = (Math.floor(index / cells) / (cells - 1) - 0.5) * 2;
    return at(x, y) * (0.4 + 0.6 * spot(x, y, sunX, sunY, 1.3));
  });
  const top = Math.max(...lights);
  const paths = Array.from({ length: LEVELS }, () => '');
  lights.forEach((light, index) => {
    const lit = (light / top) ** 0.8;
    const radius = pitch * (0.1 + (small ? 0.4 : 0.37) * lit);
    const left = start + (index % cells) * pitch - radius;
    const middle = start + Math.floor(index / cells) * pitch;
    paths[Math.min(LEVELS - 1, Math.floor(lit * LEVELS))] += `M${left.toFixed(1)} ${middle.toFixed(1)}a${radius.toFixed(1)} ${radius.toFixed(1)} 0 1 0 ${(radius * 2).toFixed(1)} 0a${radius.toFixed(1)} ${radius.toFixed(1)} 0 1 0 ${(-radius * 2).toFixed(1)} 0`;
  });
  const dots = paths.map((d, level) => ({ d, level })).filter(({ d }) => d);
  drawn.set(key, dots);
  return dots;
}
