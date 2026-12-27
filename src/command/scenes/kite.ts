import { type BannerScene, Dice, Grid, hash, wrap } from './grid.ts';

const ROWS = 38, GROUND = 35, RIDER = 40, LEAP = 118, PULL = 384, CROUCH = 0.5;
const INKS = { dark: { back: 0x0f1013, ink: 0xd6d7dc, soft: 0x4a4c55 }, light: { back: 0xffffff, ink: 0x535353, soft: 0xb4b4b4 } };

const RIDE = ['.....###.....', '.....####....', '.....###.....', '...####......', '..#######.##.', '..####.####..', '..####.......', '..######.....', '...###.##....', '...##...##...', '..##....##...', '#..........##', '.###########.'];
const AIR = ['.....###.....', '.....####....', '.....###..##.', '...########..', '..#######....', '..####.......', '..#######....', '...##..###...', '..##....##...', '..##...##..##', '...#######...', '####.........'];
const LOW = ['......###....', '...#..####...', '..#######.##.', '..########...', '..###.####...', '#..........##', '.###########.'];
const HURT = ['..........#..', '#........##..', '.##..#..##...', '..##.####....', '...######.##.', '.############', '###.#####.##.'];
const KITE = ['........##...', '......####.#.', '....#####.##.', '...#####.###.', '..#####.####.', '.#####.####..', '#####.####...', '.###.###.....', '....##.......'];
const SMALL = ['....#....', '...###...', '..#####..', '...###...', '..#####..', '.#######.', '..#####..', '#########', '....#....', '....#....'];
const TALL = ['.....#.....', '....###....', '...#####...', '....###....', '...#####...', '..#######..', '...#####...', '..#######..', '.#########.', '...#####...', '.#########.', '###########', '.....#.....', '.....#.....'];
const ROCK = ['.....###......', '...######.....', '..#########...', '.############.', '##############'];
const PEAK = ['............##..............', '..........##..##............', '........##......##...##.....', '......##..........###..##...', '....##..............#....##.', '..##......................##'];
const BIRD = [
  ['..........#.....', '.........##.....', '........###.##..', '.......####.###.', '......##########', '.###########....', '...########.....', '....######......'],
  ['................', '............##..', '............###.', '......##########', '.###########....', '...########.....', '....#######.....', '........###.....', '.........##.....', '..........#.....'],
];
const GLYPHS: Record<string, string> = { 0: '111101101101111', 1: '010110010010111', 2: '111001111100111', 3: '111001111001111', 4: '101101111001001', 5: '111100111001111', 6: '111100111101111', 7: '111001001001001', 8: '111101111101111', 9: '111101111001111', A: '111101111101101', C: '111100100100111', E: '111100111100111', G: '111100101101111', H: '101101111101101', I: '111010010010111', K: '101101110101101', L: '100100100100111', M: '101111111101101', O: '111101101101111', P: '111101111100100', R: '110101110101101', S: '111100111001111', T: '111010010010010', U: '101101101101111', V: '101101101101010', Y: '101101010010010' };

const beside = (...things: string[][]) => {
  const high = Math.max(...things.map((thing) => thing.length));
  return Array.from({ length: high }, (_, y) => things.map((thing) => thing[y - high + thing.length] ?? '.'.repeat(thing[0]!.length)).join(''));
};
const HURDLES = [SMALL, ROCK, TALL, beside(SMALL, SMALL), beside(SMALL, TALL)];

interface Thing { x: number; y: number; own: number; hurdle: number }
interface Spray { x: number; y: number; across: number; down: number; left: number }
export type KiteState = 'ready' | 'run' | 'paused' | 'over';

const long = (words: string) => (words.length * 4 - 1) * 2;

export class KiteScene implements BannerScene {
  readonly pixel = 1;
  readonly grid = new Grid(0, ROWS);
  state: KiteState = 'ready';
  best: number;
  private readonly dice: Dice;
  private inks = INKS.dark;
  private width = 0;
  private clock = 0;
  private height = 0;
  private speed = 0;
  private far = 0;
  private next = 0;
  private crouch = 0;
  private ended = 0;
  private things: Thing[] = [];
  private spray: Spray[] = [];
  private peaks: number[] = [230, 520, 860, 1190];
  private readonly flakes: { x: number; y: number; fall: number }[];

  constructor(seed: number, best = 0) {
    this.dice = new Dice(seed);
    this.best = best;
    this.flakes = Array.from({ length: 46 }, () => ({ x: this.dice.next(), y: this.dice.next() * GROUND, fall: this.dice.span(4, 9) }));
  }

  get score() { return Math.floor(this.far / 22); }
  resize(width: number) { this.width = width; this.grid.resize(width); }
  setMoment() {}
  setLight(light: boolean) { this.inks = light ? INKS.light : INKS.dark; }
  press() { this.jump(); }
  pause() { this.crouch = 0; if (this.state === 'run') this.state = 'paused'; }

  jump() {
    if (this.state === 'paused') { this.state = 'run'; return; }
    if (this.state === 'over' && this.clock - this.ended < 0.35) return;
    if (this.state !== 'run') { this.far = 0; this.height = 0; this.next = 260; this.things = []; this.state = 'run'; this.speed = LEAP; this.crouch = 0; return; }
    if (this.height === 0) { this.speed = LEAP; this.crouch = 0; }
  }

  duck() { if (this.state === 'run') this.crouch = CROUCH; }

  frame(step: number) {
    this.clock += step;
    if (this.state === 'run' && step > 0) this.play(step);
    this.draw(step);
  }

  private play(step: number) {
    const { dice } = this, pace = Math.min(500, 250 + this.far * 0.009);
    this.far += pace * step;
    this.crouch = Math.max(0, this.crouch - step);
    if (this.height > 0 || this.speed > 0) {
      this.speed -= step * PULL * (this.crouch > 0 ? 2.6 : 1);
      this.height = Math.max(0, this.height + this.speed * step);
      if (this.height === 0) this.speed = 0;
    }
    if (this.far > this.next) {
      const { score } = this;
      if (score > 300 && dice.next() < 0.22) this.things.push({ hurdle: -1, x: this.width, y: dice.next() < 0.5 ? GROUND - 19 : GROUND - 11, own: dice.span(10, 40) });
      else { const hurdle = Math.floor(dice.next() * (score < 80 ? 2 : score < 220 ? 4 : 5)); this.things.push({ hurdle, x: this.width, y: GROUND - HURDLES[hurdle]!.length, own: 0 }); }
      this.next = this.far + pace * dice.span(0.85, 1.9);
    }
    const low = this.crouch > 0 && this.height === 0, top = low ? GROUND - 7 : GROUND - 13 - this.height, bottom = low ? GROUND - 1 : GROUND - 2 - this.height;
    for (const thing of this.things) {
      thing.x -= (pace + thing.own) * step;
      const right = thing.hurdle < 0 ? thing.x + 14 : thing.x + HURDLES[thing.hurdle]![0]!.length - 2, foot = thing.hurdle < 0 ? thing.y + 7 : GROUND;
      if (RIDER + 2 < right && RIDER + 11 > thing.x + 2 && top < foot && bottom > thing.y + 2) { this.state = 'over'; this.ended = this.clock; this.best = Math.max(this.best, this.score); }
    }
    this.things = this.things.filter((thing) => thing.x > -40);
    this.peaks = this.peaks.map((x) => { const moved = x - pace * 0.12 * step; return moved < -40 ? Math.max(this.width, 1190) + dice.span(0, 260) : moved; });
    if (this.height === 0) for (let at = 0; at < 2; at++) this.spray.push({ x: RIDER + 1, y: GROUND - 2, across: -dice.span(30, 110), down: -dice.span(8, 46), left: dice.span(0.15, 0.4) });
  }

  private draw(step: number) {
    const { grid, inks, width, clock, state } = this, over = state === 'over';
    grid.fill(0, 0, width, ROWS, inks.back);
    for (const x of this.peaks) grid.stamp(PEAK, x, GROUND - 7, inks.soft);
    for (const flake of this.flakes) {
      if (!over) { flake.y = (flake.y + flake.fall * step) % GROUND; flake.x = (flake.x - (state === 'run' ? 0.05 : 0.006) * step + 1) % 1; }
      grid.fill(flake.x * width, flake.y, 1, 1, inks.soft);
    }
    grid.fill(0, GROUND - 1, width, 1, inks.ink);
    for (let at = 0; at < 260; at++) grid.fill(wrap(hash(at) * 2400 - this.far, 2400), GROUND + Math.floor(hash(at + 300) * 2), 1 + Math.floor(hash(at + 600) * 4), 1, inks.soft);
    for (const { hurdle, x, y } of this.things) grid.stamp(hurdle < 0 ? BIRD[Math.floor(clock * 6) % 2]! : HURDLES[hurdle]!, x, y, inks.ink);
    this.rider(step, over);
    this.words(over);
  }

  private rider(step: number, over: boolean) {
    const { grid, inks, clock } = this, pose = over ? HURT : this.height > 0 ? AIR : this.crouch > 0 ? LOW : RIDE, top = GROUND - 2 - pose.length - this.height + (over ? 1 : 0);
    for (const bit of this.spray) { bit.left -= step; bit.x += bit.across * step; bit.y = Math.min(GROUND - 2, bit.y + bit.down * step); bit.down += 150 * step; }
    this.spray = this.spray.filter((bit) => bit.left > 0);
    for (const { x, y } of this.spray) grid.fill(x, y, 1, 1, inks.ink);
    const kiteX = over ? RIDER + 24 : RIDER + 31 + Math.sin(clock * 1.7) * 2, kiteY = over ? GROUND - 9 : 2 + Math.sin(clock * 2.3) * 1.5;
    if (!over) {
      const fromY = top + (pose === RIDE ? 4 : 2);
      for (let at = 1; at < 24; at++) grid.fill(RIDER + 12 + ((kiteX - RIDER - 8) * at) / 24, fromY + ((kiteY + 8 - fromY) * at) / 24, 1, 1, inks.soft);
    }
    grid.stamp(KITE, kiteX, kiteY, inks.ink);
    grid.stamp(pose, RIDER, top, inks.ink);
  }

  private words(over: boolean) {
    const { grid, inks, width, state, score } = this, digits = String(score).padStart(5, '0');
    const flash = state === 'run' && score >= 100 && score % 100 < 12 && Math.floor(this.clock * 6) % 2 === 1;
    const roomy = width > 500;
    if (!flash && roomy) this.write(digits, width - 12 - long(digits), 5, inks.ink);
    const best = `HI ${String(this.best).padStart(5, '0')}`;
    if (this.best && roomy) this.write(best, width - 26 - long(digits) - long(best), 5, inks.soft);
    if (state === 'run') return;
    const said = over ? 'G A M E  O V E R' : state === 'paused' ? 'SPACE TO RESUME' : 'CLICK TO PLAY', x = Math.round((width - long(said)) / 2);
    grid.fill(x - 8, 7, long(said) + 16, 18, inks.back);
    this.write(said, x, 11, inks.ink);
  }

  private write(words: string, x: number, y: number, color: number) {
    for (let at = 0; at < words.length; at++) {
      const bits = GLYPHS[words[at]!];
      if (bits) for (let bit = 0; bit < 15; bit++) if (bits[bit] === '1') this.grid.fill(x + (at * 4 + (bit % 3)) * 2, y + Math.floor(bit / 3) * 2, 2, 2, color);
    }
  }
}

