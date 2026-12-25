import { createHash } from 'node:crypto';
import { createReadStream, createWriteStream, existsSync, statSync } from 'node:fs';
import { mkdir, rename, rm } from 'node:fs/promises';
import path from 'node:path';
import { Readable, Transform } from 'node:stream';
import { pipeline } from 'node:stream/promises';
import { setTimeout as sleep } from 'node:timers/promises';
import type { DictationProblem } from '../shared/dictation.ts';

const REVISION = '4b0343cafa24552cee726dedd0c36d7aaf97d87d';
const SOURCE = `https://huggingface.co/csukuangfj/sherpa-onnx-nemo-parakeet-tdt-0.6b-ultra-int8/resolve/${REVISION}`;
const STALLED_MS = 60_000;
const ATTEMPTS = 3;
const RETRY_MS = 1500;
const DISK_CODES = new Set(['ENOSPC', 'EACCES', 'EPERM', 'EROFS', 'EDQUOT']);

export interface ModelFile { name: string; size: number; sha256: string }

const MODEL_FILES: readonly ModelFile[] = [
  { name: 'tokens.txt', size: 93_939, sha256: 'd58544679ea4bc6ac563d1f545eb7d474bd6cfa467f0a6e2c1dc1c7d37e3c35d' },
  { name: 'joiner.int8.onnx', size: 6_355_277, sha256: '8a71aaccfdba3d451775507a889afd2257d2e754463fd81095a8c8f290f924c2' },
  { name: 'decoder.int8.onnx', size: 11_845_274, sha256: '1fab98fe6c12aded87d2da66272cc9e148d0a0044ce3850a12fe56302ec4a922' },
  { name: 'encoder.int8.onnx', size: 653_312_951, sha256: '11c856ea0e80397aeff33bdb14ff80e7adf67d331da1797626a9c57b16aa1250' },
];

export class ModelProblem extends Error {
  readonly kind: DictationProblem;
  constructor(kind: DictationProblem, message: string) {
    super(message);
    this.kind = kind;
  }
}

const sizeOf = (file: string) => (existsSync(file) ? statSync(file).size : 0);
const isDiskError = (error: unknown) => DISK_CODES.has((error as NodeJS.ErrnoException | undefined)?.code ?? '');

function failOnDisk(error: unknown): never {
  throw new ModelProblem('disk', (error as Error).message);
}

async function sha256Of(file: string): Promise<string> {
  const hash = createHash('sha256');
  for await (const chunk of createReadStream(file)) hash.update(chunk);
  return hash.digest('hex');
}

export class ModelStore {
  readonly folder: string;
  readonly total: number;
  private readonly files: readonly ModelFile[];
  private readonly source: string;
  private readonly retryMs: number;

  constructor(folder: string, files = MODEL_FILES, source = SOURCE, retryMs = RETRY_MS) {
    this.retryMs = retryMs;
    this.folder = folder;
    this.files = files;
    this.source = source;
    this.total = files.reduce((sum, { size }) => sum + size, 0);
  }

  get ready(): boolean {
    return this.files.every((file) => this.has(file));
  }

  async install(onProgress: (received: number) => void, signal: AbortSignal): Promise<void> {
    await mkdir(this.folder, { recursive: true, mode: 0o700 }).catch(failOnDisk);
    let before = 0;
    for (const file of this.files) {
      if (!this.has(file)) await this.obtain(file, signal, (received) => onProgress(before + received));
      before += file.size;
      onProgress(before);
    }
  }

  private has({ name, size }: ModelFile): boolean {
    return sizeOf(path.join(this.folder, name)) === size;
  }

  private async obtain(file: ModelFile, signal: AbortSignal, onProgress: (received: number) => void): Promise<void> {
    const target = path.join(this.folder, file.name);
    const partial = `${target}.part`;
    if (sizeOf(partial) > file.size) await rm(partial, { force: true });
    if (sizeOf(partial) < file.size) await this.persist(file, partial, signal, onProgress);
    if (await sha256Of(partial) !== file.sha256) {
      await rm(partial, { force: true });
      throw new ModelProblem('damaged', `${file.name} is not the expected file`);
    }
    await rename(partial, target).catch(failOnDisk);
  }

  private async persist(file: ModelFile, partial: string, signal: AbortSignal, onProgress: (received: number) => void): Promise<void> {
    for (let attempt = 1; ; attempt++) {
      try {
        await this.download(file, partial, signal, onProgress);
        return;
      } catch (error) {
        if (signal.aborted || attempt === ATTEMPTS || !(error instanceof ModelProblem) || error.kind !== 'network') throw error;
        await sleep(this.retryMs * attempt, undefined, { signal });
      }
    }
  }

  private async download(file: ModelFile, partial: string, signal: AbortSignal, onProgress: (received: number) => void): Promise<void> {
    const kept = sizeOf(partial);
    const stalled = new AbortController();
    const either = AbortSignal.any([signal, stalled.signal]);
    let timer = setTimeout(() => stalled.abort(), STALLED_MS);
    let failure: unknown;
    try {
      const response = await fetch(`${this.source}/${file.name}`, { headers: kept ? { Range: `bytes=${kept}-` } : {}, signal: either });
      if (!response.ok || !response.body) throw new Error(`${file.name}: ${response.status}`);
      const resumed = kept > 0 && response.status === 206;
      let received = resumed ? kept : 0;
      onProgress(received);
      const counter = new Transform({
        transform(chunk: Buffer, _encoding, done) {
          clearTimeout(timer);
          timer = setTimeout(() => stalled.abort(), STALLED_MS);
          received += chunk.length;
          if (received > file.size) { done(new ModelProblem('damaged', `${file.name} is longer than expected`)); return; }
          onProgress(received);
          done(null, chunk);
        },
      });
      await pipeline(Readable.fromWeb(response.body as Parameters<typeof Readable.fromWeb>[0]), counter, createWriteStream(partial, { flags: resumed ? 'a' : 'w', mode: 0o600 }), { signal: either });
    } catch (error) {
      failure = error;
    } finally {
      clearTimeout(timer);
    }
    if (failure instanceof ModelProblem) { await rm(partial, { force: true }); throw failure; }
    if (isDiskError(failure)) failOnDisk(failure);
    if (failure || sizeOf(partial) !== file.size) throw new ModelProblem('network', `${file.name} could not be downloaded. ${failure instanceof Error ? `${failure.message} ${String(failure.cause ?? '')}` : ''}`.trim());
  }
}
