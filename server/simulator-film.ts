// The film of a simulator's screen, made by simctl: an MP4 of the device upright, turned for the player when the device was.
import { spawn } from 'node:child_process';
import { open } from 'node:fs/promises';

const START_MS = 15_000;
const KILL_MS = 10_000;
/** the largest header of a film read in memory: a film of ten minutes has a few hundred kilobytes */
const MAX_HEADER = 32 * 1024 * 1024;

export interface Film {
  /** once the first picture is in it; rejects when it does not start */
  started: Promise<void>;
  /** once simctl is over, asked or not: whether the file is whole */
  ended: Promise<boolean>;
  /** asks for its end, once however many times it is called */
  stop(): void;
}

export function filmScreen(udid: string, file: string, display: string | null = null): Film {
  const child = spawn('/usr/bin/xcrun', ['simctl', 'io', udid, 'recordVideo', '--codec=h264', '--force', ...(display ? [`--display=${display}`] : []), file], { stdio: ['ignore', 'ignore', 'pipe'] });
  let said = '', killing: NodeJS.Timeout | undefined;
  const ended = new Promise<boolean>((resolve) => { child.once('error', () => resolve(false)); child.once('close', (code) => { clearTimeout(killing); resolve(code === 0); }); });
  const started = new Promise<void>((resolve, reject) => {
    const late = setTimeout(() => { child.kill('SIGKILL'); reject(new Error('simctl recordVideo did not start')); }, START_MS);
    child.stderr.setEncoding('utf8').on('data', (text: string) => {
      said = (said + text).slice(-2000);
      if (said.includes('Recording started')) { clearTimeout(late); resolve(); }
    });
    void ended.then(() => { clearTimeout(late); reject(new Error(said.trim() || 'simctl recordVideo')); });
  });
  started.catch(() => {});
  return {
    started, ended,
    stop: () => {
      if (killing) return;
      killing = setTimeout(() => child.kill('SIGKILL'), KILL_MS);
      child.kill('SIGINT');
    },
  };
}

/**
 * Turns the header of an MP4 a quarter clockwise by its track's matrix alone, which every player follows: no picture is
 * made again. The bytes are changed in place; false when they hold no video track of a known form.
 */
export function turnFilm(header: Buffer): boolean {
  for (let at = header.indexOf('tkhd'); at >= 0; at = header.indexOf('tkhd', at + 4)) {
    const long = header[at + 4] === 1, matrix = at + 4 + (long ? 52 : 40);
    if (matrix + 44 > header.length) return false;
    const height = header.readUInt32BE(matrix + 40);
    if (!height || header.readInt32BE(matrix) !== 0x10000) continue;
    [0, 0x10000, 0, -0x10000, 0, 0, height | 0, 0, 0x40000000].forEach((value, index) => { header.writeInt32BE(value, matrix + index * 4); });
    return true;
  }
  return false;
}

/** The same on a file, whose header (moov) alone is read, wherever it is among its pictures. */
export async function turnFile(file: string): Promise<boolean> {
  const film = await open(file, 'r+');
  try {
    const { size } = await film.stat();
    const start = Buffer.alloc(16);
    for (let at = 0; at + 8 <= size;) {
      const { bytesRead } = await film.read(start, 0, 16, at);
      const short = start.readUInt32BE(0), length = short === 1 && bytesRead === 16 ? Number(start.readBigUInt64BE(8)) : short || size - at;
      if (length < 8) return false;
      if (start.toString('latin1', 4, 8) === 'moov') {
        if (length > MAX_HEADER) return false;
        const header = Buffer.alloc(length);
        await film.read(header, 0, length, at);
        if (!turnFilm(header)) return false;
        await film.write(header, 0, length, at);
        return true;
      }
      at += length;
    }
    return false;
  } finally {
    await film.close();
  }
}
