import { type BannerScene, clamp, Dice, Grid, hash, type Moment, mix, wrap } from './grid.ts';

const ROWS = 19, BASE = 14, SPAN = 62, CAR = 46, CARS = 3, NOSE = 24, CRUISE = 48, HURRY = 120;

type Season = 'spring' | 'summer' | 'autumn' | 'winter';
type Tones = readonly [number, number, number];
interface SeasonLook { leaf: Tones; pine: Tones; grass: Tones; flake: number | null; hill: number }
const SEASONS: Record<Season, SeasonLook> = {
  spring: { leaf: [0xd77bba, 0xf4a6cf, 0xffd3e6], pine: [0x37946e, 0x4fae72, 0x99e550], grass: [0x37946e, 0x6abe30, 0x99e550], flake: 0xffc2dd, hill: 0x4b8f74 },
  summer: { leaf: [0x37946e, 0x6abe30, 0x99e550], pine: [0x2b6b52, 0x37946e, 0x6abe30], grass: [0x37946e, 0x6abe30, 0x99e550], flake: null, hill: 0x3f7f6c },
  autumn: { leaf: [0xac3232, 0xdf7126, 0xfbb236], pine: [0x4b692f, 0x6b8a3a, 0xa8a83e], grass: [0x8f7a3b, 0xb99a45, 0xdcc25c], flake: 0xf0883a, hill: 0x8a6a4a },
  winter: { leaf: [0x9badb7, 0xcbdbfc, 0xffffff], pine: [0x3f6f73, 0x7fa3ad, 0xffffff], grass: [0xa9bfd4, 0xcbdbfc, 0xffffff], flake: 0xffffff, hill: 0x8fa9bd },
};
export const seasonOf = (month: number): Season => (month >= 3 && month <= 5 ? 'spring' : month >= 6 && month <= 8 ? 'summer' : month >= 9 && month <= 11 ? 'autumn' : 'winter');

type Land = 'fields' | 'forest' | 'town' | 'mountain' | 'sea' | 'city';
const LANDS: readonly (readonly [Land, number])[] = [['fields', 1500], ['forest', 1300], ['town', 1700], ['mountain', 1500], ['sea', 1500], ['city', 1500]];
const TOTAL = 9000, STATION = 3700, TUNNEL = 5650, BRIDGE = [4920, 5260] as const;

const landAt = (place: number): Land => {
  let left = wrap(place, TOTAL);
  for (const [name, long] of LANDS) { if (left < long) return name; left -= long; }
  return 'fields';
};

const SKIES: readonly (readonly [number, number, number])[] = [
  [0, 0x12142e, 0x222a55], [4.5, 0x1b1c42, 0x3f3f74], [6, 0x5b6ee1, 0xf0a07a], [8, 0x4fb7e0, 0xa9e4ee], [12, 0x5fcde4, 0x9fe3ee],
  [16.5, 0x5fb8e4, 0xcfe6e0], [18.3, 0x76428a, 0xf28a4b], [19.6, 0x2b2857, 0xa04d78], [21, 0x141633, 0x2a3060], [24.01, 0x12142e, 0x222a55],
];
const HUES = [0xd95763, 0x5b6ee1, 0xfbb236, 0x37946e, 0x76428a, 0xe8dcc8], HAIR = [0x222034, 0x663931, 0x8f563b, 0x595652];
const GOODS: readonly (readonly [number, number])[] = [[2, 0xd95763], [4, 0x6abe30], [6, 0xfbb236], [8, 0x5b6ee1], [10, 0xd95763], [22, 0xfbb236], [24, 0xd95763], [27, 0x6abe30], [29, 0x5b6ee1]];

interface Light { x: number; y: number; w: number; h: number; color: number; alpha: number }
interface Person { at: number; wait: number; hair: number; coat: number; bag: boolean; gone: boolean }
interface Bird { x: number; y: number; speed: number; up: number; beat: number }
interface Flake { x: number; y: number; fall: number; beat: number }
interface Note { x: number; y: number; left: number }

const roller = (seed: number) => { let at = Math.imul(seed, 31) + 7; return () => hash(at++); };
type Roll = () => number;

export class TrainScene implements BannerScene {
  readonly pixel = 2;
  readonly grid = new Grid(0, ROWS);
  far = 260;
  private readonly behind = new Grid(0, ROWS);
  private readonly before = new Grid(0, ROWS);
  private pen = this.grid;
  private readonly dice: Dice;
  private width = 0;
  private clock = 0;
  private hour = 12;
  private season: Season = 'spring';
  private speed = CRUISE;
  private boost = 0;
  private stop = 0;
  private served = -1;
  private trip = 0;
  private lights: Light[] = [];
  private people: Person[] = [];
  private birds: Bird[] = [];
  private flakes: Flake[] = [];
  private notes: Note[] = [];

  constructor(seed: number) {
    this.dice = new Dice(seed);
    this.crowd();
  }

  resize(width: number) {
    this.width = width;
    for (const grid of [this.grid, this.behind, this.before]) grid.resize(width);
    this.flakes = [];
  }

  setMoment({ hour, month }: Moment) { this.hour = hour; this.season = seasonOf(month); }

  setLight() {}

  press() {
    if (this.stop > 0) return;
    this.boost = 2.6;
    const x = this.front() - 12;
    for (let at = 0; at < 3; at++) this.notes.push({ x: x + at * 6, y: 4 - (at % 2) * 2, left: 1 + at * 0.25 });
    for (const bird of this.birds) { bird.up = this.dice.span(5, 11); bird.speed = 34; }
  }

  frame(step: number) {
    this.clock += step;
    if (step > 0) this.advance(step);
    const { hour } = this, dark = this.night();
    const dusk = hour > 16.8 && hour < 19.5 ? 1 - Math.abs(hour - 18.2) / 1.4 : hour > 5 && hour < 7.5 ? 1 - Math.abs(hour - 6.2) / 1.3 : 0;
    const front = this.front();
    this.sky(dark);
    this.pen = this.behind;
    this.behind.clear();
    this.lights = [];
    this.country(dark);
    this.track(dark);
    this.train(front, dark);
    this.shade(this.behind, dusk, dark);
    this.pen = this.grid;
    for (const { x, y, beat } of this.birds) {
      const flap = Math.floor(this.clock * 6 + beat) % 2;
      this.dot(x, y, 1, 1, 0x222034); this.dot(x - 1, y - flap, 1, 1, 0x222034); this.dot(x + 1, y - flap, 1, 1, 0x222034);
    }
    this.grid.lay(this.behind);
    this.shine();
    this.lights = [];
    this.pen = this.before;
    this.before.clear();
    this.scenery(dark);
    this.shade(this.before, dusk, dark);
    this.grid.lay(this.before);
    this.pen = this.grid;
    this.shine();
    const { flake } = SEASONS[this.season];
    if (flake !== null) for (const one of this.flakes) this.dot(one.x + Math.sin(this.clock * 2 + one.beat) * 1.5, one.y, 1, 1, flake);
    if (this.boost > 0.4) for (let at = 0; at < 9; at++) this.dot(wrap(hash(at) * this.width - this.clock * 420, this.width), 2 + Math.floor(hash(at + 20) * 13), 9, 1, 0xffffff, 0.35);
    for (const { x, y, left } of this.notes) {
      const alpha = Math.min(1, left * 2);
      this.dot(x, y, 2, 2, 0xffffff, alpha); this.dot(x + 1, y - 3, 1, 3, 0xffffff, alpha); this.dot(x + 2, y - 3, 2, 1, 0xffffff, alpha);
    }
  }

  private dot(x: number, y: number, w: number, h: number, color: number, alpha = 1) { this.pen.fill(x, y, w, h, color, alpha); }
  private glow(x: number, y: number, w: number, h: number, color: number, alpha = 1) { this.lights.push({ x: Math.round(x), y: Math.round(y), w, h, color, alpha }); }
  private shine() { for (const { x, y, w, h, color, alpha } of this.lights) this.dot(x, y, w, h, color, alpha); }
  private shade(grid: Grid, dusk: number, dark: number) { grid.wash(0xff6e3c, dusk * 0.2); grid.wash(0x101442, dark * 0.6); }
  private night() { const { hour } = this; return hour < 5 || hour > 20.5 ? 1 : hour < 7.5 ? 1 - (hour - 5) / 2.5 : hour > 17.5 ? (hour - 17.5) / 3 : 0; }
  private front() { return Math.round(this.width * 0.56 + Math.sin(this.clock * 0.11) * Math.min(40, this.width * 0.05)); }
  private nearest(place: number) { const move = Math.round(this.far); return place + Math.round((move + this.width / 2 - place) / TOTAL) * TOTAL - move; }

  private crowd() {
    this.people = Array.from({ length: 9 }, () => {
      const at = Math.round(this.dice.span(-90, 85)), wait = this.dice.span(0.9, 2), hair = this.dice.pick(HAIR), coat = this.dice.pick(HUES);
      return { at, wait, hair, coat, bag: this.dice.next() < 0.3, gone: false };
    });
  }

  private board(step: number) {
    for (const one of this.people) {
      if (this.stop <= one.wait || one.gone) continue;
      let door = Number.POSITIVE_INFINITY;
      for (let car = 0; car < CARS; car++) for (const at of [(CARS * CAR) / 2 - car * (CAR + 1) - CAR + 4, (CARS * CAR) / 2 - car * (CAR + 1) - 5]) if (Math.abs(at - one.at) < Math.abs(door - one.at)) door = at;
      const walks = Math.abs(door - one.at) > 0.6;
      one.at += clamp(door - one.at, -14 * step, 14 * step);
      if (!walks && this.stop < 4.3) one.gone = true;
    }
  }

  private advance(step: number) {
    this.boost = Math.max(0, this.boost - step);
    const middle = this.front() - NOSE - (CARS * CAR) / 2, lap = Math.floor((this.far + middle - STATION + 400) / TOTAL), gap = STATION + lap * TOTAL - (this.far + middle);
    let want = this.boost > 0 ? HURRY : CRUISE;
    if (this.stop > 0) {
      this.stop += step; want = 0;
      this.board(step);
      if (this.stop > 5.2) { this.stop = 0; this.served = lap; this.trip++; }
    } else if (this.served !== lap && gap > 0 && gap < 210) {
      want = Math.max(3, Math.sqrt(26 * gap));
      if (gap < 0.8) this.stop = 0.01;
      this.speed = Math.min(this.speed, want);
      want = Math.min(want, CRUISE);
    } else if (this.served === lap && gap < -350) { this.served = -1 - lap; this.crowd(); }
    this.speed += clamp(want - this.speed, -40 * step, 15 * step * (this.boost > 0 ? 5 : 1));
    if (this.stop > 0) this.speed = 0;
    this.far += this.speed * step;
    const { flake } = SEASONS[this.season];
    if (flake === null) this.flakes = [];
    else if (this.flakes.length < this.width / (this.season === 'winter' ? 9 : 22)) this.flakes.push({ x: this.dice.next() * (this.width + 80), y: -1, fall: this.dice.span(3, 8), beat: this.dice.next() * 6 });
    for (const one of this.flakes) { one.y += one.fall * step; one.x -= (this.speed * 0.5 + 3) * step; if (one.x < -2) one.x += this.width + 6; }
    this.flakes = this.flakes.filter((one) => one.y < ROWS);
    if (this.dice.next() < step * 0.09 && this.night() < 0.5 && this.birds.length < 8) {
      const y = this.dice.span(1, 4);
      for (let at = 0; at < 4; at++) this.birds.push({ x: -6 - at * 6, y: y + (at % 2) * 2, speed: this.dice.span(13, 16), up: 0, beat: at });
    }
    for (const bird of this.birds) { bird.x += bird.speed * step; bird.y -= bird.up * step; }
    this.birds = this.birds.filter((bird) => bird.x < this.width + 10 && bird.y > -4);
    for (const note of this.notes) { note.left -= step; note.x -= 10 * step; note.y -= 5 * step; }
    this.notes = this.notes.filter((note) => note.left > 0);
  }

  private sky(dark: number) {
    this.pen = this.grid;
    const { hour, width, clock } = this;
    const next = SKIES.findIndex(([at]) => at > hour), [from, highFrom, lowFrom] = SKIES[next - 1]!, [to, highTo, lowTo] = SKIES[next]!;
    const share = (hour - from) / (to - from), high = mix(highFrom, highTo, share), low = mix(lowFrom, lowTo, share);
    for (let y = 0; y < ROWS; y++) this.dot(0, y, width, 1, mix(high, low, clamp(Math.floor(y / 2) / 6, 0, 1)));
    if (dark > 0.5) for (let at = 0; at < width / 9; at++) {
      const beat = Math.sin(clock * 1.2 + at * 2.3);
      if (beat > -0.6) this.dot(hash(at * 3) * width, hash(at * 7 + 1) * 9, 1, 1, beat > 0.5 ? 0xffffff : 0x8f9bd0);
    }
    const sun = (hour - 5.5) / 13, moon = wrap(hour - 18.5, 24) / 12;
    if (sun > 0 && sun < 1) this.disc(width * (0.1 + sun * 0.8), 11 - Math.sin(sun * Math.PI) * 9, sun < 0.12 || sun > 0.86 ? 0xffb15c : 0xfff2a8);
    if (moon > 0 && moon < 1) {
      const x = width * (0.1 + moon * 0.8), y = 10 - Math.sin(moon * Math.PI) * 7;
      this.disc(x, y, 0xf8f0d0);
      this.dot(x, y - 1, 2, 2, 0xddd0a8);
    }
    const [bright, shadow] = dark > 0.6 ? [0x3a4274, 0x2f3664] : hour > 17 || hour < 7 ? [0xffd7c2, 0xd99ab0] : [0xffffff, 0xcbdbfc];
    const drift = clock * 1.4 + this.far * 0.02;
    for (let at = 0; at < width / 95 + 1; at++) {
      const x = wrap(at * 95 + hash(at) * 50 - drift, width + 60) - 30, y = 1 + Math.floor(hash(at + 50) * 5), long = 10 + Math.floor(hash(at + 90) * 10);
      this.dot(x + 3, y, long - 5, 1, bright); this.dot(x, y + 1, long, 2, bright); this.dot(x + 1, y + 3, long - 3, 1, shadow); this.dot(x + long - 4, y + 2, 4, 1, shadow);
    }
  }

  private disc(x: number, y: number, color: number) { for (const [at, half] of [1, 2, 3, 3, 3, 2, 1].entries()) this.dot(x - half, y + at - 3, half * 2 + 1, 1, color); }

  private each(layer: number, gap: number, seed: number, paint: (x: number, roll: Roll, land: Land) => void) {
    const move = Math.round(this.far * layer);
    for (let at = Math.floor(move / gap) - 2; at * gap - move < this.width + gap; at++) paint(at * gap - move, roller(at * 97 + seed), landAt((at * gap) / layer));
  }

  private country(dark: number) {
    const { width, clock, season } = this, lit = dark > 0.35, look = SEASONS[season];
    this.each(0.035, 330, 3, (x) => this.fuji(x + 150));
    const ridge = Math.round(this.far * 0.11);
    for (let x = 0; x < width; x++) {
      const at = x + ridge, peak = landAt(at / 0.11) === 'mountain' ? 1 : 0;
      const high = Math.round(3.5 + Math.sin(at * 0.043) * 1.6 + Math.sin(at * 0.017 + 2) * 1.8 + peak * (2.5 + Math.abs(((at * 0.09) % 2) - 1) * 4));
      this.dot(x, BASE - high, 1, high, look.hill);
      this.dot(x, BASE - high, 1, 1, season === 'winter' || (peak && high > 8) ? 0xffffff : 0x5fa583);
    }
    const near = Math.round(this.far * 0.25);
    for (let x = 0; x < width + 3; x += 3) {
      const at = Math.floor((x + near) / 3), land = landAt((at * 3) / 0.25), left = at * 3 - near;
      if (land === 'sea' || land === 'city') continue;
      const high = 2 + Math.floor(hash(at) * 2) + (land === 'forest' ? 3 : 0);
      this.dot(left, BASE - high, 3, high, look.pine[0]);
      if (hash(at + 9) > 0.5) this.dot(left, BASE - high, 2, 1, look.pine[1]);
    }
    const move = Math.round(this.far * 0.5);
    for (let x = 0; x < width + 2; x += 2) {
      const at = Math.floor((x + move) / 2), land = landAt(at * 4), left = at * 2 - move;
      if (land === 'sea') {
        this.dot(left, BASE - 5, 2, 5, 0x3f8fd0); this.dot(left, BASE - 5, 2, 1, 0x8fd3ee);
        for (let row = 1; row < 5; row++) if (hash(at * 5 + row * 31 + Math.floor(clock * 1.5 + row) * 7) > 0.86) this.dot(left, BASE - 5 + row, 2, 1, 0xcbf0fa);
      } else if (land === 'fields') {
        this.dot(left, BASE - 3, 2, 3, season === 'spring' ? 0x6fb7cf : look.grass[1]);
        if (at % 3) this.dot(left, BASE - 2, 1, 2, look.grass[season === 'spring' ? 2 : 0]);
        if (at % 38 < 2) this.dot(left, BASE - 3, 2, 3, look.grass[0]);
      } else if (land === 'city' || land === 'town') {
        this.dot(left, BASE - 2, 2, 2, 0x7d8794);
        if (at % 6 < 3) this.dot(left, BASE - 1, 2, 1, 0xcbd3da);
      } else this.dot(left, BASE - 2, 2, 2, look.grass[1]);
    }
    this.each(0.375, 24, 11, (x, roll, land) => { if (land === 'city') this.tower(x + Math.floor(roll() * 6), roll, lit); });
    this.each(0.5, 46, 23, (x, roll, land) => this.place(x, roll, land, lit));
  }

  private place(x: number, roll: Roll, land: Land, lit: boolean) {
    const { leaf, pine } = SEASONS[this.season], kind = roll(), base = BASE - 1;
    if (land === 'town') {
      if (kind < 0.3) this.shop(x, base, lit);
      else if (kind < 0.75) { this.house(x, base, roll, lit); if (roll() < 0.5) this.tree(x + 26, base, 3, leaf); }
      else { this.machines(x + 6, base, lit); this.tree(x + 24, base, 3, leaf); }
    } else if (land === 'fields') {
      if (kind < 0.2) this.house(x, base - 1, roll, lit);
      else if (kind < 0.32) this.gate(x, base - 1);
      else if (kind < 0.55) { this.tree(x, base - 1, 3, leaf); this.tree(x + 10, base - 1, 2, leaf); }
      else if (kind < 0.68) { this.dot(x + 4, base - 7, 1, 6, 0x8f563b); this.dot(x + 1, base - 6, 7, 1, 0xd9a066); this.dot(x + 3, base - 9, 3, 2, 0xfbb236); this.dot(x + 2, base - 6, 5, 2, 0x5b6ee1); }
    } else if (land === 'forest') {
      this.pine(x, base, 9 + Math.floor(roll() * 3), pine); this.pine(x + 13, base, 7, pine); this.tree(x + 27, base, 3 + (roll() < 0.4 ? 1 : 0), leaf);
      if (kind < 0.14) this.gate(x + 32, base);
    } else if (land === 'mountain') {
      if (kind < 0.2) this.pagoda(x, base, lit);
      else { this.pine(x, base, 6 + Math.floor(roll() * 4), pine); if (roll() < 0.5) this.tree(x + 17, base, 3, leaf); }
    } else if (land === 'sea') this.offshore(x, base, kind, lit);
    else if (kind < 0.3) this.shop(x, base, lit);
  }

  private offshore(x: number, base: number, kind: number, lit: boolean) {
    const bob = Math.sin(this.clock * 1.6 + kind * 90) > 0 ? 1 : 0;
    if (kind < 0.3) {
      this.dot(x, base - 4 + bob, 11, 2, 0xac3232); this.dot(x + 1, base - 2 + bob, 9, 1, 0x663931); this.dot(x + 5, base - 10 + bob, 1, 6, 0x8f563b);
      for (let at = 0; at < 5; at++) this.dot(x + 6, base - 10 + at + bob, 1 + at, 1, 0xffffff);
      if (lit) this.glow(x + 5, base - 11 + bob, 1, 1, 0xffd97a);
    } else if (kind < 0.38) {
      this.dot(x - 3, base - 2, 13, 2, 0x847e87); this.dot(x + 1, base - 11, 4, 9, 0xffffff); this.dot(x + 1, base - 9, 4, 2, 0xd23c3c); this.dot(x + 1, base - 5, 4, 2, 0xd23c3c); this.dot(x + 1, base - 13, 4, 2, 0x3a4460);
      if (lit) this.glow(x + 2, base - 13, 2, 2, 0xffe08a);
      if (lit && Math.sin(this.clock * 1.5) > 0) this.glow(x + 5, base - 13, 16, 1, 0xfff6c0, 0.35);
    }
  }

  private fuji(x: number) {
    for (let y = 0; y < 13; y++) {
      const half = Math.round(4 + y * 1.9 + y * y * 0.2), top = BASE - 13 + y;
      this.dot(x - half, top, half * 2, 1, y < 5 + (y % 2) ? 0xffffff : 0x6f86b8);
      if (y < 6) this.dot(x + half * 0.2, top, half * 0.8, 1, 0xcbdbfc); else this.dot(x + half * 0.3, top, half * 0.7, 1, 0x5f74a6);
      if (y >= 5 && y < 8) for (let at = -2; at < 3; at++) if (hash(at * 9 + y) > 0.4) this.dot(x + at * 5, top, 2, 1, 0xffffff);
    }
  }

  private tree(x: number, base: number, size: number, [low, middle, high]: Tones) {
    this.dot(x - 1, base - 3, 2, 3, 0x663931);
    for (let dy = -size; dy <= size; dy++) {
      const half = Math.round(Math.sqrt(size * size + 1 - dy * dy)), top = base - 3 - size + dy;
      this.dot(x - half, top, half * 2, 1, dy > size * 0.45 ? low : middle);
      if (dy < -size * 0.3) this.dot(x - half + 1, top, Math.max(1, half - 1), 1, high);
    }
  }

  private pine(x: number, base: number, tall: number, [low, middle, high]: Tones) {
    this.dot(x - 1, base - 2, 2, 2, 0x663931);
    for (let y = 0; y < tall; y++) {
      const half = 1 + Math.floor((y % 4) * 0.8 + y * 0.28), top = base - 2 - tall + y;
      this.dot(x - half, top, half * 2, 1, y % 4 === 3 ? low : middle);
      this.dot(x - half, top, Math.max(1, half - 1), 1, y % 4 < 2 ? high : middle);
    }
  }

  private shop(x: number, base: number, lit: boolean) {
    this.dot(x, base - 10, 34, 10, 0xffffff); this.dot(x, base - 9, 34, 2, 0x3f6fd8);
    for (const [at, wide] of [[9, 1], [11, 2], [14, 1], [16, 2], [19, 1], [21, 2]] as const) this.dot(x + at, base - 9, wide, wide > 1 ? 1 : 2, 0xffffff);
    const inside = lit ? 0xfff3bf : 0xa9dbe6;
    this.dot(x + 1, base - 6, 13, 6, inside); this.dot(x + 21, base - 6, 12, 6, inside); this.dot(x + 15, base - 6, 5, 6, lit ? 0xffe89a : 0x8cc7d8); this.dot(x + 17, base - 6, 1, 6, 0xffffff);
    for (const [at, color] of GOODS) this.dot(x + at, base - 3, 1, 2, color);
    this.dot(x, base - 1, 34, 1, 0x9badb7);
    this.dot(x + 38, base - 13, 1, 13, 0x9badb7); this.dot(x + 36, base - 15, 5, 4, 0x3f6fd8); this.dot(x + 37, base - 14, 3, 2, 0xffffff);
    if (!lit) return;
    this.glow(x + 1, base - 6, 13, 5, 0xfff3bf, 0.95); this.glow(x + 15, base - 6, 5, 5, 0xffe89a, 0.95); this.glow(x + 21, base - 6, 12, 5, 0xfff3bf, 0.95);
    for (const [at, color] of GOODS) this.glow(x + at, base - 3, 1, 2, color);
    this.glow(x, base - 9, 34, 2, 0x5d8cf0); this.glow(x + 9, base - 9, 14, 1, 0xffffff);
    this.glow(x + 36, base - 15, 5, 4, 0x6f9bff); this.glow(x + 37, base - 14, 3, 2, 0xffffff); this.glow(x - 3, base - 1, 40, 2, 0xfff0b4, 0.25);
  }

  private house(x: number, base: number, roll: Roll, lit: boolean) {
    const wide = 13 + Math.floor(roll() * 6), wall = [0xeec39a, 0xe8dcc8, 0xcbdbfc, 0xd9a066][Math.floor(roll() * 4)]!, tiles = [0x8f3b3b, 0x3f3f74, 0x45606b, 0x663931][Math.floor(roll() * 4)]!;
    const snow = this.season === 'winter';
    this.dot(x, base - 6, wide, 6, wall);
    for (let row = 0; row < 4; row++) this.dot(x - 2 + row, base - 6 - row, wide + 4 - row * 2, 1, snow ? 0xffffff : row === 3 ? 0xb06a58 : tiles);
    this.dot(x + 2, base - 4, 3, 2, 0x306082); this.dot(x + wide - 5, base - 5, 3, 5, 0x663931);
    if (lit) this.glow(x + 2, base - 4, 3, 2, 0xffd97a);
  }

  private machines(x: number, base: number, lit: boolean) {
    for (const [left, color, bright] of [[x, 0xd95763, 0xff7f8a], [x + 4, 0x5b6ee1, 0x7f93ff]] as const) {
      this.dot(left, base - 5, 3, 5, color); this.dot(left + 1, base - 4, 2, 2, 0xffffff);
      if (lit) { this.glow(left, base - 5, 3, 4, bright); this.glow(left + 1, base - 4, 2, 2, 0xffffff); }
    }
  }

  private gate(x: number, base: number) {
    this.dot(x - 1, base - 11, 16, 1, 0x3a1c24); this.dot(x, base - 10, 14, 1, 0xd23c3c); this.dot(x + 1, base - 7, 12, 1, 0xd23c3c);
    this.dot(x + 2, base - 10, 2, 10, 0xd23c3c); this.dot(x + 10, base - 10, 2, 10, 0xac3232); this.dot(x + 6, base - 9, 2, 2, 0xfbb236);
  }

  private pagoda(x: number, base: number, lit: boolean) {
    for (let floor = 0; floor < 3; floor++) {
      const wide = 15 - floor * 3, left = x + floor * 1.5, y = base - 4 - floor * 4;
      this.dot(left + 2, y, wide - 4, 4, 0xe8dcc8); this.dot(left + 2, y, 1, 4, 0xac3232); this.dot(left + wide - 3, y, 1, 4, 0xac3232);
      this.dot(left - 1, y - 1, wide + 2, 1, this.season === 'winter' ? 0xffffff : 0x3f3f74);
      if (lit) this.glow(left + wide / 2 - 1, y + 1, 2, 2, 0xffc861);
    }
    this.dot(x + 7, base - 16, 1, 3, 0xfbb236);
  }

  private tower(x: number, roll: Roll, lit: boolean) {
    const base = BASE - 1, wide = 9 + Math.floor(roll() * 8), high = 7 + Math.floor(roll() * 7), wall = [0x5f6f86, 0x76809c, 0x847e87, 0x4f6a86][Math.floor(roll() * 4)]!;
    this.dot(x, base - high, wide, high, wall); this.dot(x, base - high, 1, high, 0x9badb7); this.dot(x, base - high, wide, 1, 0x9badb7);
    for (let y = 2; y < high - 1; y += 2) for (let at = 2; at < wide - 1; at += 2) {
      const on = roll() < 0.55, warm = roll() < 0.8;
      this.dot(x + at, base - high + y, 1, 1, 0xcbdbfc);
      if (lit && on) this.glow(x + at, base - high + y, 1, 1, warm ? 0xffd97a : 0x9fd8ff);
    }
    if (roll() >= 0.3) return;
    const color = [0xff5f9e, 0x5fe0ff, 0xffcf4a][Math.floor(roll() * 3)]!;
    this.dot(x + wide, base - high + 2, 2, 5, color);
    if (lit && Math.sin(this.clock * 3 + roll() * 6) > -0.8) this.glow(x + wide, base - high + 2, 2, 5, color);
  }

  private track(dark: number) {
    const { width, clock, season } = this, move = Math.round(this.far), { grass } = SEASONS[season], lit = dark > 0.35;
    for (let at = Math.floor(move / SPAN); at * SPAN - move < width + SPAN; at++) {
      const x = at * SPAN - move;
      this.dot(x, 1, 1, BASE - 1, 0x8f563b); this.dot(x - 3, 2, 7, 1, 0x8f563b);
      for (let along = 0; along < SPAN; along++) this.dot(x + along, 2 + Math.round(Math.sin((along / SPAN) * Math.PI) * 1.4), 1, 1, dark > 0.5 ? 0x3f4a7a : 0x7f93a8);
    }
    for (let x = 0; x < width; x++) {
      const at = x + move, place = wrap(at, TOTAL), stone = hash(at);
      this.dot(x, BASE, 1, 1, at % 3 ? 0x9badb7 : 0x7c8c99);
      if (place > BRIDGE[0] && place < BRIDGE[1]) {
        const beam = at % 24;
        this.dot(x, BASE + 1, 1, 1, 0xac3232); this.dot(x, BASE + 2, 1, 3, beam < 3 ? 0x8a2a2a : 0x3f8fd0);
        if (beam >= 3 && hash(at + Math.floor(clock * 3) * 13) > 0.85) this.dot(x, BASE + 2 + (at % 3), 1, 1, 0xcbf0fa);
        if (beam === 3 || beam === 23) this.dot(x, BASE + 2, 1, 1, 0xac3232);
        continue;
      }
      const blade = hash(at * 3 + 5);
      this.dot(x, BASE + 1, 1, 1, stone < 0.16 ? 0xd9a066 : stone < 0.5 ? 0x8f563b : 0x663931);
      this.dot(x, BASE + 2, 1, 3, grass[0]);
      this.dot(x, BASE + 2 + (blade < 0.35 ? 0 : blade < 0.7 ? 1 : 2), 1, blade < 0.5 ? 2 : 1, blade < 0.6 ? grass[2] : grass[1]);
      if (blade > 0.5 && blade < 0.56) this.dot(x, BASE + 2, 1, 1, 0x663931);
      if (season !== 'winter' && blade > 0.965) this.dot(x, BASE + 3, 1, 1, [0xffffff, 0xfbb236, 0xd77bba][at % 3]!);
    }
    const station = this.nearest(STATION);
    if (station < -160 || station > width + 160) return;
    this.dot(station - 95, 1, 190, 1, 0x5b6ee1); this.dot(station - 95, 2, 190, 1, 0xcbdbfc);
    for (let at = -90; at <= 90; at += 36) this.dot(station + at, 3, 1, 11, 0x847e87);
    if (lit) for (let at = -72; at <= 72; at += 36) this.glow(station + at - 2, 3, 5, 1, 0xfff3bf);
  }

  private train(front: number, dark: number) {
    const tail = front - NOSE - CARS * (CAR + 1), lit = dark > 0.3, open = this.stop > 0.8 && this.stop < 4.4, y = 4;
    this.lights = this.lights.flatMap((light) => {
      const right = light.x + light.w;
      if (light.y + light.h <= y || right <= tail || light.x >= front - 5) return [light];
      const parts: Light[] = [];
      if (light.x < tail) parts.push({ ...light, w: tail - light.x });
      if (right > front) parts.push({ ...light, x: front, w: right - front });
      return parts;
    });
    for (let car = CARS - 1; car >= 0; car--) {
      const right = front - NOSE - car * (CAR + 1), x = right - CAR;
      this.dot(x, y, CAR, 1, 0xffffff); this.dot(x, y + 1, CAR, 5, 0xe4ecff); this.dot(x, y + 6, CAR, 1, 0xcbdbfc); this.dot(x, y + 7, CAR, 1, 0x847e87); this.dot(x + 1, y + 8, CAR - 2, 2, 0x222034);
      this.dot(right, y + 1, 1, 7, 0x696a6a);
      this.dot(x + 9, y + 1, 28, 1, 0x5b8bff); this.dot(x + 9, y + 5, 28, 1, 0xd95763); this.dot(x + 9, y + 2, 28, 3, 0x306082);
      for (let seat = 0; seat < 7; seat++) {
        const at = x + 10 + seat * 4, rider = hash(car * 17 + seat * 5 + this.trip * 3), hair = rider > 0.75 ? 0x663931 : 0x222034;
        this.dot(at, y + 2, 3, 3, 0x5fe0b4); this.dot(at + 1, y + 2, 1, 1, 0xffffff);
        if (lit) this.glow(at, y + 2, 3, 3, 0xffe28f);
        if (rider <= 0.45) continue;
        if (lit) { this.glow(at + 1, y + 3, 1, 1, hair); this.glow(at, y + 4, 3, 1, 0x5a4a6a); } else { this.dot(at + 1, y + 3, 1, 1, hair); this.dot(at, y + 4, 3, 1, 0x3f6f8a); }
      }
      for (const door of [x + 3, x + CAR - 7]) {
        this.dot(door, y + 2, 4, 5, open ? 0x222034 : 0xffffff);
        if (!open) this.dot(door + 1, y + 2, 2, 3, 0x5b8bff); else if (lit) this.glow(door, y + 2, 4, 5, 0xfff3bf);
      }
      for (const wheel of [x + 6, x + 11, x + CAR - 13, x + CAR - 8]) { this.dot(wheel, y + 8, 3, 2, 0x595652); this.dot(wheel + (Math.floor(this.far / 2) % 2), y + 8, 1, 1, 0x9badb7); }
      if (car === 1) { this.dot(x + 18, 3, 9, 1, 0x847e87); this.dot(x + 20, 2, 1, 2, 0x696a6a); this.dot(x + 23, 2, 1, 2, 0x696a6a); }
    }
    const x = front - NOSE;
    for (const [row, long] of [9, 13, 16, 18, 20, 22, 23, 24].entries()) this.dot(x, y + row, long, 1, row === 7 ? 0x847e87 : row === 6 ? 0xcbdbfc : 0xffffff);
    this.dot(x, y + 1, 6, 5, 0xe4ecff); this.dot(x + 1, y + 2, 4, 3, 0x5fe0b4); this.dot(x + 2, y + 2, 1, 1, 0xffffff);
    if (lit) this.glow(x + 1, y + 2, 4, 3, 0xffe28f);
    for (const [row, [at, wide]] of ([[8, 3], [9, 4], [11, 4], [13, 4]] as const).entries()) {
      this.dot(x + at, y + row, wide, 1, 0x222034); this.dot(x + at + wide - 2, y + row, 1, 1, 0x306082);
      if (row % 2) this.dot(x + at + 1, y + row, 1, 1, 0xcbdbfc);
    }
    this.dot(x, y + 5, 21, 1, 0x5b8bff); this.dot(x + 2, y + 8, 20, 1, 0x222034); this.dot(x + 3, y + 9, 16, 1, 0x222034); this.dot(x + 7, y + 8, 3, 2, 0x595652); this.dot(x + 13, y + 8, 3, 2, 0x595652);
    this.dot(x + 21, y + 5, 1, 1, 0xfff2a8);
    if (!lit) return;
    this.glow(x + 21, y + 5, 2, 1, 0xffffff);
    for (let at = 0; at < 5; at++) this.glow(x + 23 + at * 9, y + 5 - Math.floor(at / 2), 9, 2 + at, 0xfff4be, 0.34 - at * 0.065);
  }

  private scenery(dark: number) {
    const { width, clock } = this, { leaf, pine } = SEASONS[this.season], lit = dark > 0.35, station = this.nearest(STATION), hole = this.nearest(TUNNEL);
    if (station > -170 && station < width + 170) this.platform(station);
    if (hole > -220 && hole < width + 220) this.tunnel(hole);
    const close = Math.round(this.far * 1.5), gap = 58, base = ROWS + 1;
    for (let at = Math.floor(close / gap) - 1; at * gap - close < width + 40; at++) {
      const roll = roller(at * 53 + 5), x = Math.round(at * gap + roll() * 26 - close), kind = roll(), spot = wrap((at * gap) / 1.5, TOTAL), land = landAt(spot);
      if (Math.abs(spot - STATION) < 190 || Math.abs(spot - TUNNEL) < 190 || (spot > BRIDGE[0] - 60 && spot < BRIDGE[1] + 60)) continue;
      if (land === 'forest') { if (kind < 0.55) this.pine(x, base, 15, pine); else if (kind < 0.8) this.tree(x, base + 1, 5, leaf); else this.bush(x); }
      else if (land === 'mountain') { if (kind < 0.3) this.pine(x, base, 13, pine); else if (kind < 0.7) this.bush(x); else this.rock(x); }
      else if (land === 'fields') { if (kind < 0.22) this.tree(x, base + 1, 5, leaf); else if (kind < 0.75) this.bush(x); }
      else if (land === 'town') { if (kind < 0.14) this.crossing(x, Math.floor(clock * 3) % 2 === 1); else if (kind < 0.34) this.tree(x, base + 1, 5, leaf); else if (kind < 0.7) this.bush(x); }
      else if (land === 'sea') { if (kind < 0.25) this.palm(x); else if (kind < 0.6) this.bush(x); }
      else if (kind < 0.3) this.lamp(x, lit);
      else if (kind < 0.55) this.bush(x);
    }
  }

  private platform(x: number) {
    this.dot(x - 100, BASE, 200, 1, 0xfbe26a); this.dot(x - 100, BASE + 1, 200, 1, 0xcbd3da); this.dot(x - 100, BASE + 2, 200, 3, 0x847e87);
    for (let at = -96; at < 100; at += 8) this.dot(x + at, BASE + 2, 1, 3, 0x696a6a);
    for (const at of [x - 60, x + 20]) {
      this.dot(at, BASE - 5, 1, 5, 0x595652); this.dot(at + 14, BASE - 5, 1, 5, 0x595652); this.dot(at - 1, BASE - 8, 17, 3, 0xffffff); this.dot(at - 1, BASE - 5, 17, 1, 0x6abe30);
      this.dot(at + 4, BASE - 7, 1, 1, 0x222034); this.dot(at + 6, BASE - 7, 3, 1, 0x222034); this.dot(at + 10, BASE - 7, 1, 1, 0x222034);
    }
    for (const { at, hair, coat, bag, gone, wait } of this.people) {
      if (gone) continue;
      const left = Math.round(x + at), pace = this.stop > wait ? Math.floor(this.clock * 8) % 2 : 0;
      this.dot(left, BASE - 5, 2, 1, hair); this.dot(left, BASE - 4, 2, 1, 0xeec39a); this.dot(left - (bag ? 1 : 0), BASE - 3, bag ? 3 : 2, 2, coat);
      this.dot(left, BASE - 1, 1, 1, 0x222034); this.dot(left + 1, BASE - 1 - pace, 1, 1, 0x222034);
    }
  }

  private tunnel(x: number) {
    const { pine, grass } = SEASONS[this.season];
    for (let at = -130; at <= 130; at++) {
      const edge = 130 - Math.abs(at), top = Math.max(0, Math.round(17 - edge * 0.62 + Math.sin(at * 0.4) * 0.8));
      for (let y = edge < 26 ? top : 0; y < ROWS; y++) {
        if (edge > 20 && edge < 26 && y >= 3 && y <= BASE) continue;
        const crest = edge < 26 ? y < top + 2 : y < 2 && edge < 40;
        this.dot(x + at, y, 1, 1, crest ? grass[2] : hash(at * 7 + y * 13) > 0.8 ? pine[1] : hash(at * 11 + y * 5) > 0.93 ? 0x847e87 : pine[0]);
      }
    }
    for (const left of [x - 105, x + 102]) { this.dot(left, 2, 4, BASE - 1, 0x9badb7); this.dot(left, 2, 4, 1, 0xcbdbfc); }
  }

  private bush(x: number) {
    const [low, middle, high] = SEASONS[this.season].grass;
    this.dot(x - 6, 16, 13, 3, low); this.dot(x - 4, 15, 9, 1, middle); this.dot(x - 5, 16, 6, 1, high); this.dot(x - 3, 15, 4, 1, high); this.dot(x + 2, 17, 3, 1, middle);
    if (this.season === 'spring') { this.dot(x - 2, 16, 1, 1, 0xffffff); this.dot(x + 3, 16, 1, 1, 0xf4a6cf); }
  }

  private rock(x: number) { this.dot(x - 5, 16, 11, 3, 0x696a6a); this.dot(x - 3, 15, 6, 1, 0x847e87); this.dot(x - 4, 16, 5, 1, 0x9badb7); }

  private palm(x: number) {
    this.dot(x, 5, 2, 14, 0x8f563b);
    for (const side of [-1, 1]) for (let at = 0; at < 6; at++) this.dot(x + side * at + (side < 0 ? 0 : 1), 4 + Math.floor(at * at * 0.11), 1, 2, at % 2 ? 0x37946e : 0x6abe30);
    this.dot(x, 6, 1, 1, 0xd9a066);
  }

  private lamp(x: number, lit: boolean) {
    this.dot(x, 4, 1, 15, 0x595652); this.dot(x - 3, 4, 4, 1, 0x595652); this.dot(x - 4, 5, 3, 1, 0xfff3bf);
    if (lit) { this.glow(x - 4, 5, 3, 1, 0xfff3bf); this.glow(x - 7, 6, 9, 9, 0xffecaa, 0.13); }
  }

  private crossing(x: number, first: boolean) {
    this.dot(x, 5, 1, 14, 0x222034); this.dot(x, 9, 1, 2, 0xfbf236); this.dot(x, 13, 1, 2, 0xfbf236); this.dot(x - 2, 4, 2, 1, 0xfbf236); this.dot(x + 1, 4, 2, 1, 0xfbf236); this.dot(x - 1, 5, 1, 1, 0xfbf236);
    this.dot(x - 3, 7, 2, 2, first ? 0xff4b4b : 0x5a1f2a); this.dot(x + 2, 7, 2, 2, first ? 0x5a1f2a : 0xff4b4b);
    for (let at = 0; at < 22; at++) this.dot(x + 3 + at, 14, 1, 1, Math.floor(at / 4) % 2 ? 0x222034 : 0xfbf236);
    this.glow(first ? x - 3 : x + 2, 7, 2, 2, 0xff5b5b);
  }
}
