// A QR code (ISO/IEC 18004) for the pairing link of Settings > Devices, drawn without any package: byte mode, error
// correction level M (15 % of the code can be lost), versions 1 to 10 (up to 213 bytes, the link needs about 120).
// The steps follow the standard: the data bits, Reed-Solomon codewords per block, interleaved, laid out in the
// zigzag around the function patterns, then the mask with the lowest penalty and its format bits.

/** The largest version drawn here, and the data codewords at level M of each (ISO/IEC 18004 table 9). */
export const MAX_QR_VERSION = 10;
/** error correction codewords per block, and blocks, at level M, by version (index 0 unused) */
const EC_PER_BLOCK = [0, 10, 16, 26, 18, 24, 16, 18, 22, 22, 26];
const BLOCKS = [0, 1, 1, 1, 2, 2, 4, 4, 4, 5, 5];
/** the format bits of level M (L is 01, M 00, Q 11, H 10) */
const LEVEL_M = 0b00;

/** The modules of a version that carry data or error correction: all but the function patterns and format/version bits. */
function rawModules(version: number): number {
  let result = (16 * version + 128) * version + 64;
  if (version >= 2) {
    const align = Math.floor(version / 7) + 2;
    result -= (25 * align - 10) * align - 55;
    if (version >= 7) result -= 36;
  }
  return result;
}

const dataCodewords = (version: number) => Math.floor(rawModules(version) / 8) - EC_PER_BLOCK[version]! * BLOCKS[version]!;

/** Multiplication in GF(2^8) modulo x^8 + x^4 + x^3 + x^2 + 1. */
function multiply(x: number, y: number): number {
  let z = 0;
  for (let i = 7; i >= 0; i--) {
    z = (z << 1) ^ ((z >>> 7) * 0x11d);
    z ^= ((y >>> i) & 1) * x;
  }
  return z;
}

/** The generator polynomial of `degree` error correction codewords, highest coefficient left out. */
function generator(degree: number): number[] {
  const result = new Array<number>(degree).fill(0);
  result[degree - 1] = 1;
  let root = 1;
  for (let i = 0; i < degree; i++) {
    for (let j = 0; j < result.length; j++) {
      result[j] = multiply(result[j]!, root);
      if (j + 1 < result.length) result[j]! ^= result[j + 1]!;
    }
    root = multiply(root, 0x02);
  }
  return result;
}

function remainder(data: readonly number[], divisor: readonly number[]): number[] {
  const result = divisor.map(() => 0);
  for (const byte of data) {
    const factor = byte ^ result.shift()!;
    result.push(0);
    divisor.forEach((coefficient, i) => { result[i]! ^= multiply(coefficient, factor); });
  }
  return result;
}

/** The data split in blocks, each followed by its error correction, then interleaved column by column. */
function withErrorCorrection(data: readonly number[], version: number): number[] {
  const blocks = BLOCKS[version]!, ecLength = EC_PER_BLOCK[version]!;
  const raw = Math.floor(rawModules(version) / 8);
  const shortBlocks = blocks - (raw % blocks);
  const shortLength = Math.floor(raw / blocks);
  const divisor = generator(ecLength);
  const filled: number[][] = [];
  for (let i = 0, at = 0; i < blocks; i++) {
    const part = data.slice(at, at + shortLength - ecLength + (i < shortBlocks ? 0 : 1));
    at += part.length;
    const ec = remainder(part, divisor);
    // a short block gets a placeholder where the long ones have one more data codeword, skipped below
    if (i < shortBlocks) part.push(0);
    filled.push([...part, ...ec]);
  }
  const result: number[] = [];
  for (let i = 0; i < filled[0]!.length; i++) {
    filled.forEach((block, j) => { if (i !== shortLength - ecLength || j >= shortBlocks) result.push(block[i]!); });
  }
  return result;
}

/** The codewords of `bytes` in byte mode at the smallest version that holds them; null past MAX_QR_VERSION. */
function encodeData(bytes: Uint8Array): { version: number; codewords: number[] } | null {
  for (let version = 1; version <= MAX_QR_VERSION; version++) {
    const capacity = dataCodewords(version) * 8;
    const countBits = version < 10 ? 8 : 16;
    if (4 + countBits + bytes.length * 8 > capacity) continue;
    const bits: number[] = [];
    const append = (value: number, length: number) => { for (let i = length - 1; i >= 0; i--) bits.push((value >>> i) & 1); };
    append(0b0100, 4);
    append(bytes.length, countBits);
    for (const byte of bytes) append(byte, 8);
    append(0, Math.min(4, capacity - bits.length));
    append(0, (8 - (bits.length % 8)) % 8);
    for (let pad = 0xec; bits.length < capacity; pad ^= 0xec ^ 0x11) append(pad, 8);
    const codewords: number[] = [];
    for (let i = 0; i < bits.length; i += 8) codewords.push(bits.slice(i, i + 8).reduce((byte, bit) => (byte << 1) | bit, 0));
    return { version, codewords };
  }
  return null;
}

/** Whether mask `mask` flips the module at column x, row y. */
function masked(mask: number, x: number, y: number): boolean {
  switch (mask) {
    case 0: return (x + y) % 2 === 0;
    case 1: return y % 2 === 0;
    case 2: return x % 3 === 0;
    case 3: return (x + y) % 3 === 0;
    case 4: return (Math.floor(x / 3) + Math.floor(y / 2)) % 2 === 0;
    case 5: return ((x * y) % 2) + ((x * y) % 3) === 0;
    case 6: return (((x * y) % 2) + ((x * y) % 3)) % 2 === 0;
    default: return (((x + y) % 2) + ((x * y) % 3)) % 2 === 0;
  }
}

class Grid {
  readonly size: number;
  readonly dark: boolean[][];
  readonly reserved: boolean[][];

  constructor(version: number) {
    this.size = version * 4 + 17;
    this.dark = Array.from({ length: this.size }, () => new Array<boolean>(this.size).fill(false));
    this.reserved = Array.from({ length: this.size }, () => new Array<boolean>(this.size).fill(false));
    for (let i = 0; i < this.size; i++) {
      this.fixed(6, i, i % 2 === 0);
      this.fixed(i, 6, i % 2 === 0);
    }
    for (const [x, y] of [[3, 3], [this.size - 4, 3], [3, this.size - 4]] as const) {
      for (let dy = -4; dy <= 4; dy++) {
        for (let dx = -4; dx <= 4; dx++) {
          const distance = Math.max(Math.abs(dx), Math.abs(dy));
          if (x + dx >= 0 && x + dx < this.size && y + dy >= 0 && y + dy < this.size) this.fixed(x + dx, y + dy, distance !== 2 && distance !== 4);
        }
      }
    }
    const centres = alignmentCentres(version, this.size);
    for (const [i, x] of centres.entries()) {
      for (const [j, y] of centres.entries()) {
        // none over the three finder patterns
        if ((i === 0 && j === 0) || (i === 0 && j === centres.length - 1) || (i === centres.length - 1 && j === 0)) continue;
        for (let dy = -2; dy <= 2; dy++) for (let dx = -2; dx <= 2; dx++) this.fixed(x + dx, y + dy, Math.max(Math.abs(dx), Math.abs(dy)) !== 1);
      }
    }
    this.format(0);
    if (version >= 7) {
      let rest = version;
      for (let i = 0; i < 12; i++) rest = (rest << 1) ^ ((rest >>> 11) * 0x1f25);
      const bits = (version << 12) | rest;
      for (let i = 0; i < 18; i++) {
        const a = this.size - 11 + (i % 3), b = Math.floor(i / 3), on = ((bits >>> i) & 1) === 1;
        this.fixed(a, b, on);
        this.fixed(b, a, on);
      }
    }
  }

  fixed(x: number, y: number, on: boolean) {
    this.dark[y]![x] = on;
    this.reserved[y]![x] = true;
  }

  /** The 15 format bits (level and mask, BCH-protected), in both copies, and the dark module. */
  format(mask: number) {
    const data = (LEVEL_M << 3) | mask;
    let rest = data;
    for (let i = 0; i < 10; i++) rest = (rest << 1) ^ ((rest >>> 9) * 0x537);
    const bits = ((data << 10) | rest) ^ 0x5412;
    const bit = (i: number) => ((bits >>> i) & 1) === 1;
    for (let i = 0; i <= 5; i++) this.fixed(8, i, bit(i));
    this.fixed(8, 7, bit(6));
    this.fixed(8, 8, bit(7));
    this.fixed(7, 8, bit(8));
    for (let i = 9; i < 15; i++) this.fixed(14 - i, 8, bit(i));
    for (let i = 0; i < 8; i++) this.fixed(this.size - 1 - i, 8, bit(i));
    for (let i = 8; i < 15; i++) this.fixed(8, this.size - 15 + i, bit(i));
    this.fixed(8, this.size - 8, true);
  }

  /** The codewords, most significant bit first, up and down two columns at a time from the right (skipping column 6). */
  place(codewords: readonly number[]) {
    let i = 0;
    for (let right = this.size - 1; right >= 1; right -= 2) {
      if (right === 6) right = 5;
      for (let step = 0; step < this.size; step++) {
        for (let j = 0; j < 2; j++) {
          const x = right - j;
          const y = ((right + 1) & 2) === 0 ? this.size - 1 - step : step;
          if (this.reserved[y]![x] || i >= codewords.length * 8) continue;
          this.dark[y]![x] = ((codewords[i >>> 3]! >>> (7 - (i & 7))) & 1) === 1;
          i++;
        }
      }
    }
  }

  applyMask(mask: number) {
    for (let y = 0; y < this.size; y++) for (let x = 0; x < this.size; x++) if (!this.reserved[y]![x] && masked(mask, x, y)) this.dark[y]![x] = !this.dark[y]![x];
  }

  /** The standard's penalty: runs of 5 or more, 2×2 blocks, finder-like patterns, and dark modules away from half. */
  penalty(): number {
    let result = 0;
    const lines = (column: boolean) => {
      for (let a = 0; a < this.size; a++) {
        let colour = false, run = 0;
        const history = [0, 0, 0, 0, 0, 0, 0];
        for (let b = 0; b < this.size; b++) {
          const on = column ? this.dark[b]![a]! : this.dark[a]![b]!;
          if (on === colour) {
            run++;
            if (run === 5) result += 3;
            else if (run > 5) result++;
            continue;
          }
          this.addRun(run, history);
          if (!colour) result += this.finderLike(history) * 40;
          colour = on;
          run = 1;
        }
        if (colour) { this.addRun(run, history); run = 0; }
        this.addRun(run + this.size, history);
        result += this.finderLike(history) * 40;
      }
    };
    lines(false);
    lines(true);
    let dark = 0;
    for (let y = 0; y < this.size; y++) {
      for (let x = 0; x < this.size; x++) {
        const on = this.dark[y]![x]!;
        if (on) dark++;
        if (x < this.size - 1 && y < this.size - 1 && on === this.dark[y]![x + 1] && on === this.dark[y + 1]![x] && on === this.dark[y + 1]![x + 1]) result += 3;
      }
    }
    const total = this.size * this.size;
    return result + (Math.ceil(Math.abs(dark * 20 - total * 10) / total) - 1) * 10;
  }

  private addRun(length: number, history: number[]) {
    // the light border around the code counts in the first run
    history.pop();
    history.unshift(history[0] === 0 ? length + this.size : length);
  }

  /** 1:1:3:1:1 dark-light runs with 4 light modules on one side: how many such patterns end here. */
  private finderLike(history: readonly number[]): number {
    const n = history[1]!;
    const core = n > 0 && history[2] === n && history[3] === n * 3 && history[4] === n && history[5] === n;
    return (core && history[0]! >= n * 4 && history[6]! >= n ? 1 : 0) + (core && history[6]! >= n * 4 && history[0]! >= n ? 1 : 0);
  }
}

/** The rows and columns of the alignment patterns' centres. */
function alignmentCentres(version: number, size: number): number[] {
  if (version === 1) return [];
  const count = Math.floor(version / 7) + 2;
  const step = Math.ceil((version * 4 + 4) / (count * 2 - 2)) * 2;
  const result = [6];
  for (let at = size - 7; result.length < count; at -= step) result.splice(1, 0, at);
  return result;
}

/** The QR code of `text` (UTF-8), row by row, true for a dark module, without the quiet zone; null when too long. */
export function encodeQr(text: string): boolean[][] | null {
  const encoded = encodeData(new TextEncoder().encode(text));
  if (!encoded) return null;
  const grid = new Grid(encoded.version);
  grid.place(withErrorCorrection(encoded.codewords, encoded.version));
  let best = 0, lowest = Number.POSITIVE_INFINITY;
  for (let mask = 0; mask < 8; mask++) {
    grid.applyMask(mask);
    grid.format(mask);
    const penalty = grid.penalty();
    if (penalty < lowest) { lowest = penalty; best = mask; }
    grid.applyMask(mask);
  }
  grid.applyMask(best);
  grid.format(best);
  return grid.dark;
}
