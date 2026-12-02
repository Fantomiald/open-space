import { execFile } from 'node:child_process';
import { accessSync, constants } from 'node:fs';
import { mkdtemp, rm, writeFile } from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { promisify } from 'node:util';

const run = promisify(execFile);
const CONVERT_MS = 60_000;
const TRANSCRIBE_MS = 180_000;
const EXTRA_FOLDERS = ['/opt/homebrew/bin', '/usr/local/bin'];

export const VOICE_TOOLS = ['ffmpeg', 'yap'] as const;
export type VoiceTool = (typeof VOICE_TOOLS)[number];

export class VoiceUnavailable extends Error {
  readonly missing: VoiceTool[];
  constructor(missing: VoiceTool[]) {
    super(`missing: ${missing.join(', ')}`);
    this.missing = missing;
  }
}

const executable = (file: string) => {
  try {
    accessSync(file, constants.X_OK);
    return true;
  } catch {
    return false;
  }
};

export function findBinary(name: string, searchPath = process.env.PATH ?? ''): string | null {
  const folders = [...searchPath.split(path.delimiter).filter(Boolean), ...EXTRA_FOLDERS];
  return folders.map((folder) => path.join(folder, name)).find(executable) ?? null;
}

export type Transcriber = (bytes: Buffer, locale: string) => Promise<string>;

export function createTranscriber(find: (name: string) => string | null = (name) => findBinary(name)): Transcriber {
  return async (bytes, locale) => {
    const ffmpeg = find('ffmpeg');
    const yap = find('yap');
    const missing = VOICE_TOOLS.filter((tool) => !(tool === 'ffmpeg' ? ffmpeg : yap));
    if (!ffmpeg || !yap) throw new VoiceUnavailable(missing);
    const folder = await mkdtemp(path.join(os.tmpdir(), 'open-space-voice-'));
    try {
      const ogg = path.join(folder, 'voice.ogg');
      const wav = path.join(folder, 'voice.wav');
      await writeFile(ogg, bytes, { mode: 0o600 });
      await run(ffmpeg, ['-hide_banner', '-loglevel', 'error', '-y', '-i', ogg, '-ac', '1', '-ar', '16000', wav], { timeout: CONVERT_MS });
      const { stdout } = await run(yap, ['transcribe', '--locale', locale, wav], { timeout: TRANSCRIBE_MS, maxBuffer: 4 * 1024 * 1024 });
      return stdout.replace(/\s+/g, ' ').trim();
    } finally {
      await rm(folder, { recursive: true, force: true });
    }
  };
}
