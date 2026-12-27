export const PIXEL_ROWS = 38;

export interface Moment { hour: number; month: number }

export interface BannerScene {
  resize(width: number): void;
  setMoment(moment: Moment): void;
  setLight(light: boolean): void;
  frame(step: number): void;
  press(x: number, y: number): void;
  readonly grid: Grid;
  readonly pixel: number;
}

export class Dice {
  private state: number;
  constructor(seed: number) { this.state = seed >>> 0; }
  next(): number {
    this.state = (Math.imul(this.state, 1664525) + 1013904223) >>> 0;
    return this.state / 4294967296;
  }
  span(low: number, high: number): number { return low + this.next() * (high - low); }
  pick<T>(list: readonly T[]): T { return list[Math.floor(this.next() * list.length)]!; }
}

export const hash = (value: number): number => {
  let mixed = (Math.imul(value | 0, 374761393) + 668265263) | 0;
  mixed = Math.imul(mixed ^ (mixed >>> 13), 1274126177);
  return ((mixed ^ (mixed >>> 16)) >>> 0) / 4294967296;
};

export const clamp = (value: number, low: number, high: number): number => Math.max(low, Math.min(high, value));
export const wrap = (value: number, size: number): number => ((value % size) + size) % size;

export const mix = (from: number, to: number, share: number): number => {
  const part = (shift: number) => {
    const start = (from >> shift) & 255;
    return Math.round(start + (((to >> shift) & 255) - start) * share) << shift;
  };
  return part(16) | part(8) | part(0);
};

export class Grid {
  width: number;
  readonly height: number;
  data: Uint8ClampedArray<ArrayBuffer>;

  constructor(width: number, height: number) {
    this.width = width;
    this.height = height;
    this.data = new Uint8ClampedArray(width * height * 4);
  }

  resize(width: number) {
    this.width = width;
    this.data = new Uint8ClampedArray(width * this.height * 4);
  }

  clear() { this.data.fill(0); }

  fill(left: number, top: number, width: number, height: number, color: number, alpha = 1) {
    const x = Math.round(left), y = Math.round(top);
    const right = Math.min(this.width, x + Math.trunc(width)), bottom = Math.min(this.height, y + Math.trunc(height));
    const red = color >> 16, green = (color >> 8) & 255, blue = color & 255;
    for (let row = Math.max(0, y); row < bottom; row++) for (let column = Math.max(0, x); column < right; column++) {
      const at = (row * this.width + column) * 4;
      if (alpha >= 1) { this.data[at] = red; this.data[at + 1] = green; this.data[at + 2] = blue; this.data[at + 3] = 255; continue; }
      if (!this.data[at + 3]) continue;
      this.data[at] = Math.floor(this.data[at]! + (red - this.data[at]!) * alpha + 0.5);
      this.data[at + 1] = Math.floor(this.data[at + 1]! + (green - this.data[at + 1]!) * alpha + 0.5);
      this.data[at + 2] = Math.floor(this.data[at + 2]! + (blue - this.data[at + 2]!) * alpha + 0.5);
    }
  }

  wash(color: number, alpha: number) { if (alpha > 0) this.fill(0, 0, this.width, this.height, color, Math.min(alpha, 0.999)); }

  lay(over: Grid) {
    for (let at = 0; at < this.data.length; at += 4) if (over.data[at + 3]) {
      this.data[at] = over.data[at]!; this.data[at + 1] = over.data[at + 1]!; this.data[at + 2] = over.data[at + 2]!; this.data[at + 3] = 255;
    }
  }

  stamp(rows: readonly string[], left: number, top: number, color: number) {
    const x = Math.round(left), y = Math.round(top);
    rows.forEach((row, dy) => { for (let dx = 0; dx < row.length; dx++) if (row[dx] === '#') this.fill(x + dx, y + dy, 1, 1, color); });
  }
}
