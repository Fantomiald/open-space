import { AQUARIUM, SPECIES, type Species, type SpeciesName } from '../design/aquarium-palette.ts';
import { type Daylight, daylight } from './daylight.ts';
type Put = (x: number, y: number, c: number) => void;
type Random = () => number;

interface Grid { w: number; h: number; c: Uint32Array }

const hex = (h: string): number => {
  const n = parseInt(h.slice(1), 16);
  return ((255 << 24) | ((n & 255) << 16) | (((n >> 8) & 255) << 8) | ((n >> 16) & 255)) >>> 0;
};
const pal = (list: readonly string[]): number[] => list.map(hex);
const hexes = (map: Readonly<Record<string, string>>): Record<string, number> => Object.fromEntries(Object.entries(map).map(([key, value]) => [key, hex(value)]));
const clamp = (v: number, a: number, b: number): number => v < a ? a : v > b ? b : v;
const BAYER = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5].map(v => (v + 0.5) / 16);
const bay = (x: number, y: number): number => BAYER[((y & 3) << 2) | (x & 3)];

function rng(seed: number): Random {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

// Written out, not sort(() => R() - 0.5): how often and in what order a sort asks its comparator belongs to
// the engine, and one chance more or less plants another garden. The native window does the same.
export function shuffle<T>(list: T[], R: Random): T[] {
  if (list.length < 2) return list;
  const before = (): boolean => R() - 0.5 < 0;
  // The run the list starts with, turned round if it falls, then each one put in its place.
  const falling = before();
  let run = 2;
  while (run < list.length && before() === falling) run++;
  if (falling) list.splice(0, run, ...list.slice(0, run).reverse());
  for (let at = run; at < list.length; at++) {
    let low = 0;
    let high = at;
    while (low < high) {
      const middle = (low + high) >> 1;
      if (before()) high = middle;
      else low = middle + 1;
    }
    list.splice(low, 0, ...list.splice(at, 1));
  }
  return list;
}

const WATER = pal(AQUARIUM.water);
const SAND = pal(AQUARIUM.sand);
const SLATE = pal(AQUARIUM.slate);
const STONE = pal(AQUARIUM.stone);
const GREEN = pal(AQUARIUM.green);
const DEEP_GREEN = pal(AQUARIUM.deepGreen);
const RED_PLANT = pal(AQUARIUM.redPlant);
const CORAL_RED = pal(AQUARIUM.coralRed);
const CORAL_SUN = pal(AQUARIUM.coralSun);
const BRAIN = pal(AQUARIUM.brain);
const PEBBLES = [SLATE, STONE, STONE, pal(AQUARIUM.pebble)];
const PLANKTON = pal(AQUARIUM.plankton);

function grid(w: number, h: number): Grid { return { w, h, c: new Uint32Array(w * h) }; }
function gset(g: Grid, x: number, y: number, v: number): void { if (x >= 0 && y >= 0 && x < g.w && y < g.h) g.c[y * g.w + x] = v; }
function gget(g: Grid, x: number, y: number): number { return x >= 0 && y >= 0 && x < g.w && y < g.h ? g.c[y * g.w + x] : 0; }
function outline(g: Grid, col: number, skipBottom?: boolean): void {
  const marks: number[] = [];
  for (let y = 0; y < g.h; y++) for (let x = 0; x < g.w; x++) {
    if (gget(g, x, y)) continue;
    if (gget(g, x - 1, y) || gget(g, x + 1, y) || gget(g, x, y - 1) || (!skipBottom && gget(g, x, y + 1))) marks.push(x, y);
  }
  for (let i = 0; i < marks.length; i += 2) gset(g, marks[i], marks[i + 1], col);
}
function stamp(buf: Uint32Array, W: number, H: number, g: Grid, ox: number, oy: number): void {
  for (let y = 0; y < g.h; y++) for (let x = 0; x < g.w; x++) {
    const v = g.c[y * g.w + x];
    if (!v) continue;
    const X = ox + x, Y = oy + y;
    if (X >= 0 && Y >= 0 && X < W && Y < H) buf[Y * W + X] = v;
  }
}
function fromRows(rows: string[], colors: Record<string, number>): Grid {
  const g = grid(rows[0].length, rows.length);
  rows.forEach((r, y) => { [...r].forEach((ch, x) => { if (colors[ch]) g.c[y * g.w + x] = colors[ch]; }); });
  return g;
}

function fishFrames(sp: Species): Grid[] {
  const C: Record<string, number> = {};
  for (const [ch, col] of Object.entries(sp.colors)) C[ch] = hex(col);
  const rows = sp.rows, w = rows[0].length, h = rows.length;
  const tailRows = (x: number) => rows.map((r, y) => r[x] !== '.' ? y : -1).filter(y => y >= 0);
  return [0, 1, 0].map(narrow => {
    const g = grid(w + 2, h + 4);
    rows.forEach((r, y) => { [...r].forEach((ch, x) => {
      if (ch === '.') return;
      if (narrow && x < sp.wag) {
        const col = tailRows(x);
        if (col.length > 2 && (y === col[0] || y === col[col.length - 1])) return;
      }
      gset(g, x + 1 + (narrow && x < sp.wag ? 1 : 0), y + 2, C[ch]);
    }); });
    outline(g, hex(sp.outline));
    return g;
  });
}

const CRAB_C = hexes(AQUARIUM.crab);
const CRAB_TOP = ['.LR.......RL.', '.RD.E...E.DR.', '..DDLLLRRDD..', '..DLRRRRRRD..', '..DDDDDDDDD..'];
const CRAB = [
  fromRows([...CRAB_TOP, '.D.D.....D.D.'], CRAB_C),
  fromRows([...CRAB_TOP, '..D.D...D.D..'], CRAB_C),
  fromRows(['L.R.......R.L', '.RD.E...E.DR.', ...CRAB_TOP.slice(2), '.D.D.....D.D.'], CRAB_C)
];
const SNAIL_C = hexes(AQUARIUM.snail);
const SNAIL = [
  fromRows(['..sss......', '.sLHLs.....', 'sLSssLs.e..', 'sSsLsSs.B..', 'sSLLSs.BBb.', 'dbbbbbbbbBd'], SNAIL_C),
  fromRows(['..sss......', '.sLHLs.....', 'sLSssLs..e.', 'sSsLsSs..B.', 'sSLLSs..BBb', 'dbbbbbbbbbB'], SNAIL_C)
];
const BUBBLES = [
  fromRows(['a'], hexes(AQUARIUM.bubbles[0])),
  fromRows(['hm', 'md'], hexes(AQUARIUM.bubbles[1])),
  fromRows(['.h.', 'h.m', '.m.'], hexes(AQUARIUM.bubbles[2])),
  fromRows(['.hh.', 'hw.m', 'm..m', '.mm.'], hexes(AQUARIUM.bubbles[3]))
];

function makeRock(R: Random, rw: number, rh: number, ramp: number[], moss: boolean): Grid {
  const g = grid(rw + 2, rh + 3);
  const mask = new Uint8Array(g.w * g.h);
  const s1 = R() * 6.28, s2 = R() * 6.28, p = 2 + R() * 0.9, tilt = (R() - 0.5) * 0.5;
  for (let y = 0; y < rh; y++) for (let x = 0; x < rw; x++) {
    const nx = (x + 0.5 - rw / 2) / (rw / 2);
    const ny = (rh - (y + 0.5)) / rh;
    const a = Math.atan2(ny, nx);
    const r = 1 + 0.09 * Math.sin(a * 3 + s1) + 0.06 * Math.sin(a * 7 + s2);
    if (Math.abs(nx + tilt * ny) ** p + ny ** p <= r) mask[(y + 1) * g.w + x + 1] = 1;
  }
  const m = (x: number, y: number) => x >= 0 && y >= 0 && x < g.w && y < g.h && mask[y * g.w + x];
  for (let y = 0; y < g.h; y++) for (let x = 0; x < g.w; x++) {
    if (!m(x, y)) continue;
    const nx = (x - 0.5 - rw / 2) / (rw / 2);
    const ny = (rh - (y - 0.5)) / rh;
    const s = clamp(0.3 + 0.65 * ny - 0.35 * nx, 0, 0.999) * 4;
    let idx = 1 + Math.floor(s + bay(x, y) - 0.5 + 0.5);
    idx = clamp(Math.floor(s) + 1 + ((s % 1) > bay(x, y) ? 1 : 0), 1, 4);
    const r = R();
    if (r < 0.05) idx = Math.max(1, idx - 1);
    let c = ramp[idx];
    if (!m(x, y - 1) && ny > 0.25 && nx < 0.5) c = ramp[5];
    else if (!m(x + 1, y) || !m(x, y + 1)) c = ramp[1];
    g.c[y * g.w + x] = c;
  }
  if (moss) for (let x = 0; x < g.w; x++) {
    for (let y = 0; y < g.h; y++) if (m(x, y)) {
      const nx = (x - 0.5 - rw / 2) / (rw / 2);
      if (Math.abs(nx) < 0.7 && R() < 0.5) {
        g.c[y * g.w + x] = R() < 0.5 ? GREEN[6] : GREEN[5];
        if (m(x, y + 1) && R() < 0.6) g.c[(y + 1) * g.w + x] = GREEN[3];
        if (R() < 0.12 && y > 0) g.c[(y - 1) * g.w + x] = R() < 0.5 ? GREEN[7] : GREEN[5];
      }
      break;
    }
  }
  outline(g, ramp[0], true);
  return g;
}

const SPONGE_PURPLE = pal(AQUARIUM.spongePurple);
function makeTubes(R: Random, h: number, ramp: number[]): Grid {
  const n = 3 + Math.floor(R() * 3);
  const g = grid(n * 5 + 4, h + 3);
  const order = shuffle([...new Array(n).keys()], R);
  for (const i of order) {
    const x = 1 + i * 4;
    const mid = 1 - Math.abs(i - (n - 1) / 2) / n;
    const th = Math.max(3, Math.round(h * (0.45 + 0.55 * mid) * (0.75 + R() * 0.35)));
    const top = h + 2 - th;
    for (let y = top; y < h + 2; y++) {
      const low = y > h - 1;
      gset(g, x, y, low ? ramp[2] : ramp[3]);
      gset(g, x + 1, y, low ? ramp[1] : ramp[2]);
      gset(g, x + 2, y, ramp[1]);
    }
    gset(g, x, top, ramp[4]); gset(g, x + 1, top, ramp[0]); gset(g, x + 2, top, ramp[3]);
    gset(g, x + 1, top + 1, ramp[1]);
    if (R() < 0.5) gset(g, x, top + 2 + Math.floor(R() * Math.max(1, th - 3)), ramp[4]);
  }
  outline(g, ramp[0], true);
  return g;
}

function makeBrain(R: Random, rw: number, rh: number, ramp: number[]): Grid {
  const g = grid(rw + 2, rh + 2);
  const k1 = 0.9 + R() * 0.5, ph = R() * 6;
  for (let y = 0; y < rh; y++) for (let x = 0; x < rw; x++) {
    const nx = (x + 0.5 - rw / 2) / (rw / 2), ny = (rh - (y + 0.5)) / rh;
    if (nx * nx + ny * ny > 1) continue;
    const s = clamp(0.35 + 0.6 * ny - 0.3 * nx, 0, 0.999) * 3;
    let idx = clamp(Math.floor(s) + 1 + ((s % 1) > bay(x, y) ? 1 : 0), 1, 4);
    const groove = Math.sin(x * k1 + Math.sin(y * 1.3 + ph) * 1.8);
    if (groove > 0.72) idx = Math.max(1, idx - 2);
    g.c[(y + 1) * g.w + x + 1] = ramp[idx];
  }
  outline(g, ramp[0], true);
  return g;
}

interface Ray { x0: number; w: number; s: number; slant: number; om: number; ph: number; dp: number }
interface Blade { type: 'blade'; x: number; y: number; h: number; ramp: number[]; w: number; lean: number; amp: number; om: number; ph: number }
interface Stem { type: 'stem'; x: number; y: number; h: number; ramp: number[]; amp: number; om: number; ph: number; every: number; flip: number }
interface Leaf { a: number; curl: number; len: number }
interface Rosette { type: 'rosette'; x: number; y: number; leaves: Leaf[]; om: number; ph: number; red: boolean }
type MidPlant = Blade | Stem | Rosette;
interface Anemone { x: number; y: number; w: number; h: number; ph: number; orange: boolean }
interface Source { x: number; y: number; next: number; burst: number }
interface Fish { spec: Species; frames: Grid[]; w: number; h: number; x: number; y: number; dir: number; speed: number; turn: number; from: number; z: number; tail: number; ph: number; ty: number; tyT: number; yMin: number; yMax: number; fright: number; home?: Anemone }
interface Lead { x: number; y: number; dir: number; speed: number; ty: number; tyT: number; yMin: number; yMax: number; ph: number; fright: number }
interface Member { ox: number; oy: number; x: number; y: number; vx: number; face: number; turn: number; from: number; tail: number; lag: number; frames: Grid[]; w: number; h: number; ph: number }
interface School { lead: Lead; members: Member[] }
interface FarFish { x: number; y: number; dir: number; sp: number; ph: number; big: boolean }
interface Crab { x: number; dir: number; walk: number; pause: number; step: number; snap: number; fright: number }
interface Snail { x: number; dir: number; t: number }
interface Bubble { x: number; y: number; size: number; vy: number; ph: number; amp: number }
interface Dust { x: number; y: number; vx: number; vy: number; ph: number }
interface Spark { x: number; y: number; ph: number; sp: number }
interface AquariumState {
  W: number; H: number; R: Random;
  fade: number; fadeAt: Float32Array;
  sandBase: number; sandTop: Int16Array; base: Float32Array; far: Float32Array;
  rays: Ray[]; ground: Uint32Array; front: Uint32Array;
  back: Blade[]; mid: MidPlant[]; tufts: Blade[]; anemones: Anemone[]; sources: Source[]; openings: [number, number][];
  minSand: number; add: Float32Array;
  fish: Fish[]; schools: School[]; farFish: FarFish[]; crabs: Crab[]; snails: Snail[]; bubbles: Bubble[]; dust: Dust[]; sparks: Spark[];
  light: Daylight;
}

function build(W: number, H: number, seed: number, card: boolean): AquariumState {
  const R = rng(seed);
  const S = { W, H, R } as AquariumState;
  const fade = card ? 0 : Math.round(H * 0.26);
  S.fade = fade;
  S.add = new Float32Array(W);
  S.fadeAt = new Float32Array(H);
  for (let y = 0; y < H; y++) {
    const u = card ? 1 : clamp((y + 0.5) / fade, 0, 1);
    S.fadeAt[y] = u * u * (3 - 2 * u);
  }
  const sandBase = H - Math.round(H * 0.16);
  S.sandBase = sandBase;
  const sa = R() * 6, sb = R() * 6, sc = R() * 6;
  S.sandTop = new Int16Array(W);
  for (let x = 0; x < W; x++) S.sandTop[x] = sandBase + Math.round(0.9 * Math.sin(x * 0.045 + sa) + 0.6 * Math.sin(x * 0.12 + sb) + 0.5 * Math.sin(x * 0.021 + sc));
  S.base = new Float32Array(H);
  for (let y = 0; y < H; y++) S.base[y] = S.fadeAt[y] * 6.2;

  S.far = new Float32Array(W * H).fill(-1);
  const hd = R() * 6, he = R() * 6;
  const hillTop = new Int16Array(W);
  for (let x = 0; x < W; x++) {
    const n = (0.5 + 0.5 * Math.sin(x * 0.017 + hd)) * (0.55 + 0.45 * Math.sin(x * 0.049 + he));
    hillTop[x] = Math.round(sandBase - H * 0.06 - H * 0.2 * n);
    for (let y = hillTop[x]; y < H; y++) S.far[y * W + x] = 4.6 - Math.min(1, (y - hillTop[x]) * 0.25);
  }
  const kelps = Math.round(W / 16);
  for (let i = 0; i < kelps; i++) {
    const x0 = Math.floor(R() * W);
    const h = Math.round(H * 0.25 + R() * (sandBase - fade - H * 0.25));
    const ph = R() * 6, wide = R() < 0.4;
    for (let k = 0; k < h; k++) {
      const x = Math.round(x0 + 1.6 * Math.sin(k * 0.17 + ph) * (k / h));
      const y = hillTop[clamp(x0, 0, W - 1)] - k + 2;
      if (y < fade || x < 0 || x >= W) continue;
      const lv = 4.1 + 0.4 * (k / h);
      S.far[y * W + x] = lv;
      if (wide && k < h - 2 && x + 1 < W) S.far[y * W + x + 1] = lv - 0.3;
      if (k > 3 && k % 4 === 0) {
        const side = (k / 4) % 2 ? 1 : -1;
        const lx = x + side * (wide && side > 0 ? 2 : 1);
        if (lx >= 0 && lx < W) S.far[(y - 1) * W + lx] = lv;
      }
    }
  }

  S.rays = [];
  const nRays = Math.max(3, Math.round(W / 60));
  for (let i = 0; i < nRays; i++) {
    S.rays.push({ x0: (i + R() * 0.8) * (W + H) / nRays - H * 0.5, w: 4 + R() * 12, s: 1.8 + R() * 2, slant: 0.42 + R() * 0.1, om: 0.12 + R() * 0.22, ph: R() * 6.28, dp: R() * 6.28 });
  }

  S.ground = new Uint32Array(W * H);
  S.front = new Uint32Array(W * H);
  for (let x = 0; x < W; x++) {
    for (let y = S.sandTop[x]; y < H; y++) {
      const d = y - S.sandTop[x];
      let c: number;
      if (d === 0) c = SAND[5];
      else if (d === 1) c = (x + y) & 1 && R() < 0.5 ? SAND[5] : SAND[4];
      else {
        const lv = clamp(4.2 - (d - 1) * 0.75, 0, 6);
        let i = clamp(Math.floor(lv) + ((lv % 1) > bay(x, y) ? 1 : 0), 0, 6);
        const r = R();
        if (r < 0.08) i = Math.max(0, i - 1); else if (r > 0.95) i = Math.min(6, i + 1);
        c = SAND[i];
      }
      if (d === 0 && R() < 0.05) c = SAND[6];
      S.ground[y * W + x] = c;
    }
  }
  const nPeb = Math.round(W / 10);
  for (let i = 0; i < nPeb; i++) {
    const x = Math.floor(R() * W), ramp = PEBBLES[Math.floor(R() * PEBBLES.length)];
    const y = S.sandTop[clamp(x, 0, W - 1)] + 1 + Math.floor(R() * (H - sandBase));
    const big = R() < 0.4;
    const g = big ? fromRows(['.lm.', 'lmmd', '.dd.'], { l: ramp[5], m: ramp[3], d: ramp[1] }) : R() < 0.5 ? fromRows(['lm', 'md'], { l: ramp[4], m: ramp[3], d: ramp[1] }) : fromRows(['lmd'], { l: ramp[4], m: ramp[3], d: ramp[1] });
    stamp(S.ground, W, H, g, x, y);
  }
  const shells = Math.max(1, Math.round(W / 160));
  for (let i = 0; i < shells; i++) {
    const x = Math.floor(R() * (W - 4));
    const g = fromRows(['.ab.', 'abcb', 'dddd'], hexes(AQUARIUM.shell));
    stamp(S.ground, W, H, g, x, S.sandTop[x] - 1);
  }

  S.back = []; S.mid = []; S.tufts = []; S.anemones = []; S.sources = []; S.openings = [];
  const waterH = sandBase - fade;
  const k = H / 40;
  const blade = (list: Blade[] | MidPlant[], x: number, h: number, ramp: number[], w: number, extra?: Partial<Blade>) => list.push(Object.assign<Blade, Partial<Blade> | undefined>({ type: 'blade', x, y: S.sandTop[clamp(Math.round(x), 0, W - 1)] + 1, h, ramp, w, lean: (R() - 0.5) * 0.25, amp: 0.8 + R() * 1.6, om: 0.7 + R() * 0.5, ph: R() * 6.28 }, extra));
  const stem = (x: number, h: number, ramp: number[]) => S.mid.push({ type: 'stem', x, y: S.sandTop[clamp(Math.round(x), 0, W - 1)] + 1, h, ramp, amp: 0.6 + R() * 1.2, om: 0.6 + R() * 0.4, ph: R() * 6.28, every: R() < 0.5 ? 2 : 3, flip: R() < 0.5 ? 1 : -1 });
  const rosette = (x: number) => {
    const n = 4 + Math.floor(R() * 3), leaves: Leaf[] = [];
    for (let i = 0; i < n; i++) {
      const a = (i / (n - 1) - 0.5) * 1.9 + (R() - 0.5) * 0.25;
      leaves.push({ a, curl: Math.sign(a) * (0.5 + R() * 0.5), len: Math.round(waterH * (0.4 + R() * 0.2) * (1 - Math.abs(a) * 0.3)) });
    }
    leaves.sort((p, q) => Math.abs(q.a) - Math.abs(p.a));
    S.mid.push({ type: 'rosette', x, y: S.sandTop[clamp(Math.round(x), 0, W - 1)] + 1, leaves, om: 0.6 + R() * 0.3, ph: R() * 6.28, red: R() < 0.15 });
  };
  const tuft = (x: number, layer?: Blade[]) => {
    const n = 3 + Math.floor(R() * 4), hmax = Math.max(3, Math.round((3 + R() * 4) * k));
    for (let i = 0; i < n; i++) {
      const off = i - (n - 1) / 2;
      (layer || S.tufts).push({ type: 'blade', x: x + off, y: S.sandTop[clamp(Math.round(x + off), 0, W - 1)] + 1, h: Math.max(2, Math.round(hmax * (1 - Math.abs(off) / n) + R())), ramp: [GREEN[3], GREEN[4], GREEN[6], GREEN[7]], w: 1, lean: off * 0.18, amp: 0.4 + R() * 0.4, om: 0.9 + R() * 0.4, ph: R() * 6.28 });
    }
  };

  let cx = 14 + R() * 26;
  let last = 0;
  while (cx < W - 6) {
    S.openings.push([last, cx - 16]);
    const kind = R();
    const nBack = 3 + Math.floor(R() * 5);
    for (let i = 0; i < nBack; i++) blade(S.back, cx - 14 + R() * 28, Math.round(waterH * (0.45 + R() * 0.35)), DEEP_GREEN, R() < 0.5 ? 2 : 1);
    const rw = Math.round((14 + R() * 16) * Math.sqrt(k)), rh = Math.round((6 + R() * 5) * k);
    const rx = Math.round(cx + (R() - 0.5) * 10);
    const ramp = R() < 0.6 ? SLATE : STONE;
    const rock = makeRock(R, rw, rh, ramp, R() < 0.6);
    stamp(S.ground, W, H, rock, rx - Math.floor(rock.w / 2), S.sandTop[clamp(rx, 0, W - 1)] - rock.h + 3);
    const rockTop = S.sandTop[clamp(rx, 0, W - 1)] - rock.h + 3;
    if (R() < 0.45) S.sources.push({ x: rx + Math.round((R() - 0.5) * rw * 0.4), y: rockTop + 1, next: R() * 2, burst: 0 });
    const nStem = 1 + Math.floor(R() * 3);
    for (let i = 0; i < nStem; i++) {
      const sx = cx + (R() < 0.5 ? -1 : 1) * (rw / 2 + 2 + R() * 8);
      stem(sx, Math.round(waterH * (0.35 + R() * 0.35)), R() < 0.25 ? RED_PLANT : GREEN);
    }
    if (R() < 0.55) rosette(cx + (R() < 0.5 ? -1 : 1) * (rw / 2 + 4 + R() * 10));
    if (R() < 0.5) for (let i = 0; i < 2 + Math.floor(R() * 3); i++) blade(S.mid, cx + (R() - 0.5) * 24, Math.round(waterH * (0.4 + R() * 0.3)), [GREEN[2], GREEN[3], GREEN[5], GREEN[6]], 2);
    if (kind < 0.2) {
      const coral = makeTubes(R, Math.round((6 + R() * 4) * k), R() < 0.5 ? SPONGE_PURPLE : R() < 0.5 ? CORAL_SUN : CORAL_RED);
      const x = Math.round(cx + (R() < 0.5 ? -1 : 1) * (rw / 2 + R() * 6));
      stamp(S.front, W, H, coral, x - Math.floor(coral.w / 2), S.sandTop[clamp(x, 0, W - 1)] - coral.h + 2);
    } else if (kind < 0.6) {
      const ax = Math.round(cx + (R() < 0.5 ? -1 : 1) * (rw / 2 + 3 + R() * 6));
      S.anemones.push({ x: ax, y: S.sandTop[clamp(ax, 0, W - 1)] + 1, w: 6 + Math.floor(R() * 3), h: Math.round((4 + R() * 2) * k), ph: R() * 6, orange: R() < 0.4 });
    } else if (kind < 0.8) {
      const brain = makeBrain(R, Math.round(7 + R() * 5), Math.round((3 + R() * 2) * k), BRAIN);
      const x = Math.round(cx + (R() < 0.5 ? -1 : 1) * (rw / 2 + R() * 4));
      stamp(S.front, W, H, brain, x - Math.floor(brain.w / 2), S.sandTop[clamp(x, 0, W - 1)] - brain.h + 2);
    }
    if (R() < 0.5) {
      const small = makeRock(R, Math.round(5 + R() * 5), Math.round((2 + R() * 3) * k), R() < 0.5 ? STONE : SLATE, false);
      const x = Math.round(cx + (R() - 0.5) * (rw + 10));
      stamp(S.front, W, H, small, x - Math.floor(small.w / 2), S.sandTop[clamp(x, 0, W - 1)] - small.h + 3);
    }
    for (let i = 0; i < 1 + Math.floor(R() * 3); i++) tuft(cx + (R() - 0.5) * (rw + 16));
    last = cx + rw / 2 + 12;
    cx += 60 + R() * 70;
  }
  S.openings.push([last, W]);
  for (const [a, b] of S.openings) {
    for (let x = a + 6; x < b - 6; x += 10 + R() * 22) if (R() < 0.55) tuft(x);
  }
  S.minSand = Infinity;
  for (let x = 0; x < W; x++) S.minSand = Math.min(S.minSand, S.sandTop[x]);

  S.fish = [];
  const scale = W / 720;
  const count = (n: number) => Math.max(n > 0.6 ? 1 : 0, Math.round(n * scale));
  const plan: [SpeciesName, number][] = [['angel', 2], ['clown', 1], ['tang', 1], ['gold', 1], ['yellow', 1.4], ['barb', 2]];
  for (const [name, n] of plan) for (let i = 0; i < count(n); i++) addFish(S, SPECIES[name]);
  if (S.anemones.length) {
    const homes = shuffle(S.anemones.slice(), R).slice(0, Math.max(1, Math.round(scale)));
    for (const a of homes) addFish(S, SPECIES.clown, a);
  }
  S.schools = [];
  for (let i = 0; i < Math.max(1, Math.round(scale)); i++) addSchool(S, 6 + Math.floor(R() * 3));
  S.farFish = [];
  for (let i = 0; i < Math.max(1, Math.round(1.5 * scale)); i++) {
    const n = 4 + Math.floor(R() * 5), gx = R() * W, gy = fade + 2 + R() * (waterH * 0.5), dir = R() < 0.5 ? -1 : 1, sp = 1.5 + R() * 1.5;
    for (let j = 0; j < n; j++) S.farFish.push({ x: gx + (R() - 0.5) * 30, y: gy + (R() - 0.5) * 6, dir, sp, ph: R() * 6, big: R() < 0.4 });
  }
  S.crabs = [];
  for (let i = 0; i < Math.max(1, Math.round(W / 560)); i++) {
    const o = S.openings[Math.floor(R() * S.openings.length)];
    S.crabs.push({ x: clamp(o[0] + R() * Math.max(1, o[1] - o[0]), 8, W - 8), dir: R() < 0.5 ? -1 : 1, walk: 0, pause: 1 + R() * 3, step: 0, snap: 0, fright: 0 });
  }
  S.snails = [];
  for (let i = 0; i < Math.max(1, Math.round(W / 420)); i++) S.snails.push({ x: 10 + R() * (W - 20), dir: R() < 0.5 ? -1 : 1, t: R() * 5 });
  S.bubbles = [];
  S.dust = [];
  for (let i = 0; i < Math.round(W / 24); i++) S.dust.push({ x: R() * W, y: fade + R() * (sandBase - fade), vx: (R() - 0.5) * 0.6, vy: 0.2 + R() * 0.4, ph: R() * 6 });
  S.sparks = [];
  for (let i = 0; i < Math.round(W / 12); i++) S.sparks.push({ x: R() * W, y: fade + 1 + R() * (sandBase - fade - 1), ph: R() * 6.28, sp: 0.4 + R() * 0.8 });
  S.light = daylight(13);
  return S;
}

function addFish(S: AquariumState, spec: Species, home?: Anemone): void {
  const R = S.R;
  if (spec.minRows && S.H < spec.minRows) spec = SPECIES.yellow;
  const frames = fishFrames(spec);
  const w = frames[1].w, h = frames[1].h;
  const yMin = S.fade + h / 2 + (S.fade ? -1 : 2), yMax = S.sandBase - 3 - h / 2;
  if (yMax < yMin) return;
  const f: Fish = { spec, frames, w, h, x: home ? home.x : R() * S.W, y: yMin + R() * (yMax - yMin), dir: R() < 0.5 ? -1 : 1, speed: spec.speed * (0.8 + R() * 0.4), turn: -1, from: 1, z: R() < 0.45 ? 0 : 1, tail: R() * 4, ph: R() * 6.28, ty: 0, tyT: 0, yMin, yMax, fright: 0, home };
  if (home) { f.z = 1; f.speed = 2.2; f.yMin = Math.max(yMin, home.y - home.h - 10); f.yMax = Math.min(yMax, home.y - home.h - h / 2); f.y = f.yMax; }
  f.ty = f.y;
  S.fish.push(f);
}

function addSchool(S: AquariumState, n: number): void {
  const R = S.R;
  const spec = SPECIES.neon;
  const frames = fishFrames(spec);
  const yMin = S.fade + 3, yMax = S.sandBase - 8;
  const lead: Lead = { x: R() * S.W, y: yMin + R() * (yMax - yMin), dir: R() < 0.5 ? -1 : 1, speed: spec.speed, ty: 0, tyT: 0, yMin, yMax, ph: R() * 6, fright: 0 };
  const members: Member[] = [];
  for (let i = 0; i < n; i++) members.push({ ox: -(i % 3) * 11 - R() * 5 - Math.floor(i / 3) * 6, oy: ((i % 3) - 1) * 5 + (R() - 0.5) * 2 + (Math.floor(i / 3) % 2 ? 2 : 0), x: lead.x, y: lead.y, vx: 0, face: lead.dir, turn: -1, from: lead.dir, tail: R() * 4, lag: 0.8 + R() * 0.8, frames, w: frames[1].w, h: frames[1].h, ph: R() * 6 });
  S.schools.push({ lead, members });
}

function startTurn(f: Fish): void { f.turn = 0; f.from = f.dir; f.dir = -f.dir; }

const FRIGHT_S = 2.2;
const DART = 42;
const away = (from: number, at: number): number => (from >= at ? 1 : -1);

function scare(S: AquariumState, x: number, y: number): void {
  const { W, R } = S;
  const reach = (from: number) => clamp(1 - Math.abs(from - x) / (W * 0.7), 0.4, 1);
  for (const f of S.fish) {
    if (f.home) { f.ty = f.yMax; f.tyT = 3; f.fright = FRIGHT_S * 0.6; continue; }
    const side = away(f.x, x);
    if (f.dir !== side) { if (f.turn < 0) startTurn(f); else f.dir = side; }
    f.fright = FRIGHT_S * reach(f.x);
    f.ty = clamp(f.y + away(f.y, y) * (3 + R() * 4), f.yMin, f.yMax);
    f.tyT = 2.5;
  }
  for (const sc of S.schools) {
    const l = sc.lead, side = away(l.x, x);
    l.dir = side;
    l.fright = FRIGHT_S * reach(l.x);
    l.ty = clamp(l.y + away(l.y, y) * 5, l.yMin, l.yMax);
    l.tyT = 2.5;
    for (const m of sc.members) { m.vx += away(m.x, x) * (10 + R() * 10); m.y += away(m.y, y) * R() * 2; }
  }
  for (const c of S.crabs) {
    if (Math.abs(c.x - x) > W * 0.3) continue;
    c.dir = away(c.x, x); c.pause = 0; c.walk = 1 + R(); c.snap = 0; c.fright = 1.2;
  }
  for (let i = 0; i < 18; i++) {
    const r = R();
    S.bubbles.push({ x: x + (R() - 0.5) * 10, y: y + R() * 4, size: r < 0.2 ? 0 : r < 0.45 ? 1 : r < 0.75 ? 2 : 3, vy: 6 + R() * 14, ph: R() * 6, amp: 0.5 + R() * 1.2 });
  }
}

function update(S: AquariumState, t: number, dt: number): void {
  const { W, R } = S;
  const act = S.light.activity, rest = 1 - act;
  for (const f of S.fish) {
    const panic = Math.min(1, f.fright);
    if (f.fright > 0) f.fright -= dt;
    const sp = f.speed * act * (0.6 + 0.4 * Math.sin(t * 0.21 + f.ph)) * (1 - panic) + (DART + f.speed * 2) * panic;
    if (f.turn >= 0) { f.turn += dt / (panic ? 0.18 : 0.55); if (f.turn >= 1) f.turn = -1; }
    f.x += f.dir * sp * (f.turn >= 0 ? 0.3 : 1) * dt;
    f.tail += dt * (1.6 + sp * 0.45);
    if (f.turn < 0 && panic && !f.home) {
      if (f.dir > 0 ? f.x > W + f.w : f.x < -f.w) startTurn(f);
    } else if (f.turn < 0) {
      if (f.home) {
        if ((f.dir > 0 && f.x > f.home.x + 9) || (f.dir < 0 && f.x < f.home.x - 9)) startTurn(f);
      } else {
        const out = f.dir > 0 ? f.x > W + f.w : f.x < -f.w;
        const edge = f.dir > 0 ? f.x > W - f.w : f.x < f.w;
        if (out || (edge && R() < dt * 0.6) || R() < dt / 28) startTurn(f);
      }
    }
    f.tyT -= dt;
    if (f.tyT <= 0) { f.ty = f.yMin + (rest * 0.6 + R() * (1 - rest * 0.6)) * (f.yMax - f.yMin); f.tyT = 4 + R() * 9; }
    f.y += clamp(f.ty - f.y, -1, 1) * 0.9 * (0.5 + 0.5 * act + 4 * panic) * dt;
  }
  for (const sc of S.schools) {
    const l = sc.lead;
    const panic = Math.min(1, l.fright);
    if (l.fright > 0) l.fright -= dt;
    l.x += l.dir * (l.speed * act * (0.75 + 0.25 * Math.sin(t * 0.3 + l.ph)) * (1 - panic) + DART * panic) * dt;
    const out = l.dir > 0 ? l.x > W + 14 : l.x < -14;
    if (out || (!panic && R() < dt / 22)) l.dir = -l.dir;
    l.tyT -= dt;
    if (l.tyT <= 0) { l.ty = l.yMin + R() * (l.yMax - l.yMin); l.tyT = 3 + R() * 6; }
    l.y += clamp(l.ty - l.y, -1, 1) * 2 * dt;
    for (const m of sc.members) {
      const tx = l.x + m.ox * l.dir, ty = l.y + m.oy + 0.8 * Math.sin(t * 0.9 + m.ph);
      const vx = clamp((tx - m.x) * m.lag, -11 - 30 * panic, 11 + 30 * panic);
      m.vx += (vx - m.vx) * Math.min(1, dt * 2.5);
      m.x += m.vx * dt;
      m.y += clamp((ty - m.y) * 1.2, -3, 3) * dt;
      m.tail += dt * (2.5 + Math.abs(m.vx) * 0.4);
      if (m.turn >= 0) { m.turn += dt / 0.4; if (m.turn >= 1) m.turn = -1; }
      else if (Math.abs(m.vx) > 1.2 && Math.sign(m.vx) !== m.face) { m.turn = 0; m.from = m.face; m.face = -m.face; }
    }
  }
  for (const f of S.farFish) {
    f.x += f.dir * f.sp * act * dt;
    if (f.x > W + 20) f.x = -20; if (f.x < -20) f.x = W + 20;
  }
  for (const c of S.crabs) {
    if (c.pause > 0) {
      c.pause -= dt * (1 + rest);
      if (c.snap > 0) c.snap -= dt;
      else if (R() < dt * 0.25) c.snap = 0.35;
      if (c.pause <= 0) { c.walk = 1 + R() * 2.5; if (R() < 0.5) c.dir = -c.dir; }
    } else {
      c.walk -= dt;
      if (c.fright > 0) c.fright -= dt;
      const rush = c.fright > 0 ? 3 : 1;
      c.x += c.dir * 4 * rush * dt;
      c.step += dt * 6 * rush;
      if (c.x < 8 || c.x > W - 8) { c.dir = -c.dir; c.x = clamp(c.x, 8, W - 8); }
      if (c.walk <= 0) c.pause = 2 + R() * 5;
    }
  }
  for (const s of S.snails) {
    s.t += dt;
    s.x += s.dir * 0.45 * dt;
    if (s.x < 6 || s.x > W - 6 || R() < dt / 90) s.dir = -s.dir;
  }
  for (const src of S.sources) {
    src.next -= dt;
    if (src.next <= 0) {
      const r = R();
      S.bubbles.push({ x: src.x + (R() - 0.5) * 2, y: src.y, size: r < 0.4 ? 0 : r < 0.75 ? 1 : r < 0.95 ? 2 : 3, vy: 7 + R() * 5, ph: R() * 6, amp: 0.4 + R() * 0.6 });
      if (src.burst > 0) { src.burst--; src.next = 0.18 + R() * 0.2; }
      else { src.next = 1.2 + R() * 3.5; if (R() < 0.3) src.burst = 2 + Math.floor(R() * 4); }
    }
  }
  for (const b of S.bubbles) { b.y -= b.vy * dt * (1 + b.size * 0.12); b.ph += dt * 3; }
  let kept = 0;
  for (const b of S.bubbles) if (b.y > 0) S.bubbles[kept++] = b;
  S.bubbles.length = kept;
  for (const d of S.dust) {
    d.x += (d.vx + 0.3 * Math.sin(t * 0.4 + d.ph)) * dt; d.y += d.vy * dt;
    if (d.y > S.sandBase) { d.y = S.fade; d.x = R() * W; }
    if (d.x < 0) d.x += W; if (d.x >= W) d.x -= W;
  }
  for (const p of S.sparks) {
    p.x += 0.3 * Math.sin(t * 0.2 + p.ph) * dt;
    p.y += 0.25 * Math.sin(t * 0.13 + p.ph * 2) * dt;
  }
}

const TAIL = [1, 2, 1, 0];

function render(S: AquariumState, buf: Uint32Array, t: number): void {
  const { W, H, fade, fadeAt } = S;
  const { add, light } = S;
  const WN = WATER.length - 1;
  for (let y = 0; y < H; y++) {
    add.fill(0);
    const fall = (1 - 0.8 * (y / H)) * fadeAt[y];
    for (const r of S.rays) {
      const inten = r.s * light.rays * (0.55 + 0.45 * Math.sin(t * r.om + r.ph)) * fall;
      const c = r.x0 + y * r.slant + 2.5 * Math.sin(t * 0.05 + r.dp);
      const half = r.w / 2;
      const a = Math.max(0, Math.floor(c - half - 2)), b = Math.min(W - 1, Math.ceil(c + half + 2));
      for (let x = a; x <= b; x++) {
        const d = Math.abs(x + 0.5 - c);
        const e = clamp((half + 2 - d) / 3, 0, 1);
        add[x] += inten * e * e;
      }
    }
    const row = y * W;
    for (let x = 0; x < W; x++) {
      const fl = S.far[row + x];
      const level = light.depth + (fl >= 0 ? fl + add[x] * 0.5 : S.base[y] + add[x]);
      let i = Math.floor(level);
      const q = (level - i - 0.38) / 0.24;
      if (q > bay(x, y)) i++;
      buf[row + x] = WATER[clamp(i, 0, WN)];
    }
  }
  const put: Put = (x, y, c) => {
    if (x < 0 || x >= W || y < 0 || y >= H) return;
    if (y < fade && bay(x, y) >= fadeAt[y]) return;
    buf[y * W + x] = c;
  };
  const blit = (g: Grid, cx: number, cy: number, sx: number) => {
    const aw = Math.abs(sx);
    const w2 = Math.max(1, Math.round(g.w * aw));
    const x0 = Math.round(cx - w2 / 2), y0 = Math.round(cy - g.h / 2);
    for (let dx = 0; dx < w2; dx++) {
      let src = Math.min(g.w - 1, Math.floor((dx + 0.5) / w2 * g.w));
      if (sx < 0) src = g.w - 1 - src;
      for (let y = 0; y < g.h; y++) {
        const v = g.c[y * g.w + src];
        if (v) put(x0 + dx, y0 + y, v);
      }
    }
  };
  const layer = (L: Uint32Array) => { for (let i = 0; i < L.length; i++) if (L[i]) buf[i] = L[i]; };

  for (const d of S.dust) {
    const tw = 0.5 + 0.5 * Math.sin(t * 0.8 + d.ph * 3);
    if (tw > 0.35) put(Math.floor(d.x), Math.floor(d.y), WATER[tw > 0.8 ? 11 : 9]);
  }
  const farC = WATER[4], farC2 = WATER[5];
  for (const f of S.farFish) {
    const x = Math.round(f.x), y = Math.round(f.y + 0.6 * Math.sin(t * 0.7 + f.ph));
    put(x, y, farC); put(x + f.dir, y, farC2);
    if (f.big) { put(x - f.dir, y, farC); put(x, y - 1, farC); }
    else put(x - f.dir, y - (Math.sin(t * 4 + f.ph) > 0 ? 1 : 0), farC);
  }
  for (const p of S.back) drawBlade(p, put, t);
  layer(S.ground);
  const drawFish = (f: Fish) => {
    const sx = f.turn >= 0 ? f.from * Math.cos(Math.PI * f.turn) : f.dir;
    const fr = f.frames[TAIL[Math.floor(f.tail) & 3]];
    blit(fr, f.x, Math.round(f.y + 0.45 * Math.sin(t * 1.1 + f.ph)), sx);
  };
  for (const f of S.fish) if (f.z === 0) drawFish(f);
  for (const p of S.mid) p.type === 'stem' ? drawStem(p, put, t) : p.type === 'rosette' ? drawRosette(p, put, t) : drawBlade(p, put, t);
  for (const sc of S.schools) for (const m of sc.members) {
    const sx = m.turn >= 0 ? m.from * Math.cos(Math.PI * m.turn) : m.face;
    blit(m.frames[TAIL[Math.floor(m.tail) & 3]], m.x, Math.round(m.y), sx);
  }
  for (const f of S.fish) if (f.z === 1) drawFish(f);
  layer(S.front);
  for (const a of S.anemones) drawAnemone(a, put, t);
  for (const p of S.tufts) drawBlade(p, put, t);
  for (const s of S.snails) {
    const g = SNAIL[Math.floor(s.t * 0.9) & 1];
    const x = Math.round(s.x);
    blit(g, x, S.sandTop[clamp(x, 0, W - 1)] - g.h / 2 + 1, s.dir);
  }
  for (const c of S.crabs) {
    const g = c.snap > 0 ? CRAB[2] : CRAB[c.pause > 0 ? 0 : Math.floor(c.step) & 1];
    const x = Math.round(c.x);
    blit(g, x, S.sandTop[clamp(x, 0, W - 1)] - g.h / 2 + 1, 1);
  }
  for (const b of S.bubbles) {
    const g = BUBBLES[b.size];
    blit(g, Math.round(b.x + b.amp * Math.sin(b.ph)), Math.round(b.y), 1);
  }
  shade(S, buf);
  const shown = Math.round(S.sparks.length * light.plankton);
  for (let i = 0; i < shown; i++) {
    const p = S.sparks[i];
    const tw = Math.sin(t * p.sp + p.ph);
    if (tw > 0.2) put(Math.floor(p.x), Math.floor(p.y), PLANKTON[tw > 0.85 ? 2 : tw > 0.55 ? 1 : 0]);
  }
}

function shade(S: AquariumState, buf: Uint32Array): void {
  const { W, H, light } = S;
  const [mr, mg, mb] = light.tint, [gr, gg, gb] = light.glow;
  for (let y = 0; y < H; y++) {
    const w = 1 - 0.7 * y / Math.max(1, H - 1);
    const ar = gr * w, ag = gg * w, ab = gb * w;
    const row = y * W;
    for (let x = 0; x < W; x++) {
      const v = buf[row + x];
      const r = Math.min(255, (v & 255) * mr + ar);
      const g = Math.min(255, ((v >> 8) & 255) * mg + ag);
      const b = Math.min(255, ((v >> 16) & 255) * mb + ab);
      buf[row + x] = ((255 << 24) | (b << 16) | (g << 8) | r) >>> 0;
    }
  }
}

function drawBlade(p: Blade, put: Put, t: number): number {
  let prev: number | null = null;
  const sw = Math.sin(t * p.om + p.ph);
  for (let k = 0; k < p.h; k++) {
    const s = k / p.h;
    const off = p.lean * s * s * p.h + p.amp * s ** 1.6 * Math.sin(t * p.om + p.ph - s * 2.2);
    const x = Math.round(p.x + off), y = p.y - k;
    const tip = k >= p.h - 2;
    const cL = tip ? p.ramp[3] : s < 0.3 ? p.ramp[1] : p.ramp[2];
    const cD = s < 0.3 ? p.ramp[0] : p.ramp[1];
    if (prev !== null && Math.abs(x - prev) > 1) {
      const st = x > prev ? 1 : -1;
      for (let xx: number = prev + st; xx !== x; xx += st) put(xx, y, cD);
    }
    if (p.w === 2 && s < 0.82) { put(x, y, cL); put(x + 1, y, cD); }
    else put(x, y, cL);
    prev = x;
  }
  return sw;
}

function drawStem(p: Stem, put: Put, t: number): void {
  const pts: number[] = [];
  for (let k = 0; k < p.h; k++) {
    const s = k / p.h;
    const off = p.amp * s ** 1.5 * Math.sin(t * p.om + p.ph - s * 2);
    pts.push(Math.round(p.x + off));
  }
  const r = p.ramp;
  const leafCols = r.length > 6 ? [r[4], r[5], r[6], r[7]] : [r[2], r[3], r[3], r[4]];
  const stemC = r.length > 6 ? r[2] : r[1];
  for (let k = 2; k < p.h - 1; k++) {
    if ((k + (p.flip > 0 ? 0 : 1)) % p.every) continue;
    const side = ((k / p.every) | 0) % 2 ? 1 : -1;
    const len = Math.max(2, Math.round(3.2 * Math.sin(Math.PI * (k / p.h) * 0.9 + 0.3)));
    const x = pts[k], y = p.y - k;
    for (let i = 1; i <= len; i++) {
      const lx = x + side * i, ly = y - Math.floor(i / 2);
      put(lx, ly, i === len ? leafCols[2] : leafCols[1]);
      if (i < len && i > 0) put(lx, ly + 1, leafCols[0]);
    }
  }
  for (let k = 0; k < p.h; k++) put(pts[k], p.y - k, k >= p.h - 1 ? leafCols[3] : stemC);
  const tx = pts[p.h - 1], ty = p.y - p.h;
  put(tx - 1, ty + 1, leafCols[1]); put(tx + 1, ty + 1, leafCols[1]); put(tx, ty, leafCols[3]);
}

function drawRosette(p: Rosette, put: Put, t: number): void {
  const sw = Math.sin(t * p.om + p.ph);
  const c = p.red ? RED_PLANT : null;
  const light = c ? c[3] : GREEN[6], mid = c ? c[2] : GREEN[5], dark = c ? c[1] : GREEN[3], tip = c ? c[4] : GREEN[7];
  for (const lf of p.leaves) {
    let x = p.x, y = p.y;
    for (let k = 0; k < lf.len; k++) {
      const s = k / lf.len;
      const th = lf.a * 0.45 + lf.curl * s * s * 1.1 + sw * 0.2 * s;
      x += Math.sin(th); y -= Math.cos(th);
      const X = Math.round(x), Y = Math.round(y);
      const wide = s > 0.15 && s < 0.8;
      if (wide) put(X + (lf.a < 0 ? -1 : 1), Y + 1, dark);
      put(X, Y, k >= lf.len - 1 ? tip : s < 0.15 ? dark : s > 0.55 ? light : mid);
    }
  }
}

const ANEM_PINK = pal(AQUARIUM.anemPink);
const ANEM_ORANGE = pal(AQUARIUM.anemOrange);
function drawAnemone(a: Anemone, put: Put, t: number): void {
  const r = a.orange ? ANEM_ORANGE : ANEM_PINK;
  const x0 = a.x - Math.floor(a.w / 2);
  for (let i = 0; i < a.w; i++) {
    const e = i === 0 || i === a.w - 1;
    put(x0 + i, a.y, r[0]);
    put(x0 + i, a.y - 1, e ? r[0] : r[1]);
    if (!e) put(x0 + i, a.y - 2, i < a.w / 2 ? r[2] : r[1]);
  }
  for (let i = 0; i < a.w + 2; i++) {
    const bx = x0 - 1 + i;
    const spread = (i - (a.w + 1) / 2) * 0.25;
    const h = a.h - (i === 0 || i === a.w + 1 ? 1 : 0) - (i % 2);
    for (let k = 0; k < h; k++) {
      const s = (k + 1) / h;
      const x = Math.round(bx + spread * k + 1.1 * s * Math.sin(t * 1.1 + a.ph + i * 0.45));
      put(x, a.y - 3 - k, k === h - 1 ? r[4] : k > h / 2 ? r[3] : r[2]);
    }
  }
}

const PIXEL_SIZE = 2;

export interface AquariumScene {
  setWidth(cssWidth: number): boolean;
  frame(t: number, dt: number): void;
  setLight(light: Daylight): void;
  poke(x: number, y: number): void;
}

export function createAquarium(canvas: HTMLCanvasElement, rows: number, seed: number): AquariumScene {
  const context = canvas.getContext('2d', { alpha: false })!;
  let width = 0;
  let image: ImageData | null = null;
  let pixels: Uint32Array;
  let state: AquariumState | null = null;
  let light = daylight(13);
  return {
    setWidth(cssWidth) {
      const next = Math.ceil(cssWidth / PIXEL_SIZE);
      if (next === width) return image !== null;
      width = next;
      if (!width) { image = null; return false; }
      canvas.width = width;
      canvas.height = rows;
      canvas.style.width = `${width * PIXEL_SIZE}px`;
      canvas.style.height = `${rows * PIXEL_SIZE}px`;
      image = context.createImageData(width, rows);
      pixels = new Uint32Array(image.data.buffer);
      state = build(width, rows, seed, true);
      state.light = light;
      for (let i = 0; i < 60; i++) update(state, i / 30, 1 / 30);
      return true;
    },
    frame(t, dt) {
      if (!image || !state) return;
      update(state, t, dt);
      render(state, pixels, t);
      context.putImageData(image, 0, 0);
    },
    setLight(next) {
      light = next;
      if (state) state.light = next;
    },
    poke(x, y) {
      if (state) scare(state, x / PIXEL_SIZE, y / PIXEL_SIZE);
    }
  };
}
