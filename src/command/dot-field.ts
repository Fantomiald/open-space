export interface DotFieldColors { rest: string; glow: string; crest: string }

export interface DotField {
  resize(width: number, height: number, density: number): boolean;
  setColors(colors: DotFieldColors): void;
  frame(seconds: number, energy: number): void;
  reveal(seconds: number, energy: number, picture: CanvasImageSource, progress: number): void;
}

const SPACING = 14;
const SMALLEST = 0.75;
const LARGEST = 3;
const COVERING = SPACING * 1.45;
const LEVELS = 14;
const SPREAD = 0.55;
const FULL_TURN = Math.PI * 2;

const NEAREST = 4;
const FADE = 0.3;
const HALO_LARGEST = 4;
const FAINTEST = 0.03;

const clamp = (value: number) => Math.min(1, Math.max(0, value));
const smooth = (value: number) => value * value * (3 - 2 * value);
const between = (from: number, to: number, at: number) => from + (to - from) * at;

function hill(x: number, y: number, centerX: number, centerY: number, width: number): number {
  const distance = ((x - centerX) ** 2 + (y - centerY) ** 2) / (width * width);
  return distance > 4 ? 0 : Math.exp(-distance);
}

const grain = (row: number, column: number) => { const mixed = Math.sin(row * 12.9898 + column * 78.233) * 43758.5453; return mixed - Math.floor(mixed); };

const fromSquare = (x: number, y: number, half: number) => Math.hypot(Math.max(0, Math.abs(x) - half), Math.max(0, Math.abs(y) - half));

export function haloLight({ x, y, reach, half, time, row, column }: { x: number; y: number; reach: number; half: number; time: number; row: number; column: number }): number {
  const near = fromSquare(x, y, half), far = Math.hypot(x, y);
  const open = smooth(clamp((near - NEAREST) / NEAREST));
  const fade = smooth(clamp((1 - far / reach) / FADE)) * between(1, 0.45, clamp(near / (reach - half)));
  const away = between(near, far - half, clamp(near / (SPACING * 3)));
  const wave = 0.5 + 0.5 * Math.sin(away * 0.075 - time * 1.5 + 0.9 * Math.sin(Math.atan2(y, x) * 2 + time * 0.35));
  return open * fade * (0.4 + 0.6 * wave) * between(0.6, 1, grain(row, column));
}

export function createDotField(canvas: HTMLCanvasElement, seed: number, halo?: { around: number }): DotField {
  const context = canvas.getContext('2d')!;
  const offset = (seed % 97) * 1.7;
  const buckets: number[][] = Array.from({ length: LEVELS }, () => []);
  let width = 0;
  let height = 0;
  let density = 1;
  let columns = 0;
  let rows = 0;
  let palette: { color: string; alpha: number }[] = [];

  const sort = (seconds: number, energy: number, progress: number) => {
    for (const bucket of buckets) bucket.length = 0;
    const time = seconds + offset;
    const wide = width / height;
    const reach = Math.max(1, Math.sqrt(wide));
    const left = (width - (columns - 1) * SPACING) / 2;
    const top = (height - (rows - 1) * SPACING) / 2;
    const firstX = (0.5 + 0.32 * Math.sin(time * 0.53)) * wide;
    const firstY = 0.52 + 0.24 * Math.cos(time * 0.41);
    const secondX = (0.5 + 0.34 * Math.sin(time * 0.43 + 3.6)) * wide;
    const secondY = 0.5 + 0.28 * Math.sin(time * 0.49 + 0.6);
    const thirdX = (0.5 + 0.26 * Math.sin(time * 0.29 + 4.1)) * wide;
    const thirdY = 0.46 + 0.32 * Math.cos(time * 0.61 + 2.4);
    for (let row = 0; row < rows; row++) {
      const pointY = top + row * SPACING;
      const y = pointY / height;
      for (let column = 0; column < columns; column++) {
        const pointX = left + column * SPACING;
        const x = (pointX / width) * wide;
        const first = hill(x, y, firstX, firstY, 0.23 * reach);
        const second = 0.92 * hill(x, y, secondX, secondY, 0.19 * reach);
        const third = 0.78 * hill(x, y, thirdX, thirdY, 0.16 * reach);
        const light = 0.8 * Math.max(first, second, third) + 0.2 * (first + second + third);
        const ripple = 0.1 * Math.sin((x + y) * 7 - time * 1.7);
        const edge = smooth(clamp(Math.min(pointX, width - pointX, pointY, height - pointY) / (SPACING * 3.2)));
        const lit = smooth(clamp((light * (1 + ripple) - 0.04) * energy * between(0.25, 1, edge)));
        let radius = between(SMALLEST, LARGEST, lit);
        if (progress > 0) {
          const away = Math.hypot(x / wide - 0.5, y - 0.5) / 0.7072;
          radius = between(radius, COVERING, smooth(clamp(progress * (1 + SPREAD) - away * SPREAD)) ** 1.6);
        }
        buckets[Math.min(LEVELS - 1, Math.floor(lit * LEVELS))].push(pointX, pointY, radius);
      }
    }
  };

  const sortHalo = (seconds: number, energy: number) => {
    for (const bucket of buckets) bucket.length = 0;
    const around = { reach: Math.min(width, height) / 2, half: halo!.around / 2, time: seconds + offset };
    for (let row = 0; row < rows; row++) {
      const y = (row - (rows - 1) / 2) * SPACING;
      for (let column = 0; column < columns; column++) {
        const x = (column - (columns - 1) / 2) * SPACING;
        const lit = haloLight({ x, y, row, column, ...around }) * energy;
        if (lit < FAINTEST) continue;
        buckets[Math.min(LEVELS - 1, Math.floor(lit * LEVELS))].push(width / 2 + x, height / 2 + y, between(0.4, HALO_LARGEST, lit));
      }
    }
  };

  const paint = (fill: number) => {
    context.setTransform(density, 0, 0, density, 0, 0);
    context.clearRect(0, 0, width, height);
    for (let level = 0; level < LEVELS; level++) {
      const bucket = buckets[level];
      if (!bucket.length) continue;
      context.beginPath();
      for (let at = 0; at < bucket.length; at += 3) {
        context.moveTo(bucket[at] + bucket[at + 2], bucket[at + 1]);
        context.arc(bucket[at], bucket[at + 1], bucket[at + 2], 0, FULL_TURN);
      }
      context.globalAlpha = between(palette[level].alpha, 1, fill);
      context.fillStyle = palette[level].color;
      context.fill('nonzero');
    }
    context.globalAlpha = 1;
  };

  return {
    resize(nextWidth, nextHeight, nextDensity) {
      if (nextWidth < SPACING || nextHeight < SPACING) return false;
      if (nextWidth === width && nextHeight === height && nextDensity === density) return true;
      width = nextWidth;
      height = nextHeight;
      density = nextDensity;
      columns = Math.floor(width / SPACING);
      rows = Math.floor(height / SPACING);
      canvas.width = Math.round(width * density);
      canvas.height = Math.round(height * density);
      return true;
    },
    setColors({ rest, glow, crest }) {
      palette = Array.from({ length: LEVELS }, (_, level) => {
        const at = level / (LEVELS - 1);
        const color = at < 0.3 ? `color-mix(in srgb, ${glow} ${Math.round((at / 0.3) * 100)}%, ${rest})` : `color-mix(in srgb, ${crest} ${Math.round(clamp((at - 0.6) / 0.4) * 45)}%, ${glow})`;
        return { color, alpha: between(0.2, 1, at ** 0.8) };
      });
    },
    frame(seconds, energy) {
      if (!width || !palette.length) return;
      if (halo) sortHalo(seconds, energy);
      else sort(seconds, energy, 0);
      paint(0);
    },
    reveal(seconds, energy, picture, progress) {
      if (!width || !palette.length) return;
      sort(seconds, energy, progress);
      paint(clamp(progress * 2.2));
      context.globalCompositeOperation = 'source-atop';
      context.globalAlpha = smooth(clamp(progress * 2.6));
      context.drawImage(picture, 0, 0, width, height);
      context.globalAlpha = 1;
      context.globalCompositeOperation = 'source-over';
    },
  };
}
