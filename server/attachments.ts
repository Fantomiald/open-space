// Images the user sends with a message (pasted or dropped screenshots), and the files a session's Claude sends the user
// (its SendUserFile tool): stored once in OFFICE_DIR/attachments, named by their content, so the thread can show them
// again even once the original changed. Served under /attachments/ to paired browsers only (http.ts).
import { createHash, randomUUID } from 'node:crypto';
import { createReadStream, createWriteStream, existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { mkdir, readdir, readFile, rename, rm, stat } from 'node:fs/promises';
import path from 'node:path';
import { createInterface } from 'node:readline';
import { pipeline } from 'node:stream/promises';
import type { ImageType, ImageUpload } from '../shared/protocol.ts';
import { switchedOffFolder } from './session-log.ts';

export const IMAGE_EXTENSIONS: Readonly<Record<ImageType, string>> = { 'image/png': 'png', 'image/jpeg': 'jpg', 'image/gif': 'gif', 'image/webp': 'webp' };
/** A stored file's name: its SHA-256 and its extension (a file without one gets "bin"). */
export const ATTACHMENT_NAME = /^[0-9a-f]{64}\.[a-z0-9]{1,8}$/;
/** Shown in the page as pictures (an SVG under a sandbox, see http.ts); anything else but a page is only offered for download. */
export const SHOWN_EXTENSIONS: ReadonlySet<string> = new Set([...Object.values(IMAGE_EXTENSIONS), 'svg']);
/** A file a session sends is kept up to this size (a video is often tens of MB); a bigger one is only named in the thread. */
const MAX_SENT_BYTES = 200 * 1024 * 1024;
/** Played in the page, from the thread (anything the browser cannot play is still offered for download). */
export const VIDEO_EXTENSIONS: ReadonlySet<string> = new Set(['mp4', 'm4v', 'webm', 'mov']);

export const attachmentsFolder = (dataDir: string) => path.join(dataDir, 'attachments');

/** Writes an image (once: the same picture sent twice is the same file) and returns its name. */
export function saveAttachment(folder: string, image: ImageUpload): string {
  const bytes = Buffer.from(image.data, 'base64');
  const name = `${createHash('sha256').update(bytes).digest('hex')}.${IMAGE_EXTENSIONS[image.mediaType]}`;
  const file = path.join(folder, name);
  if (!existsSync(file)) {
    mkdirSync(folder, { recursive: true, mode: 0o700 });
    writeFileSync(file, bytes, { mode: 0o600 });
  }
  return name;
}

export function keptImage(folder: string, name: string): ImageUpload | null {
  const type = Object.entries(IMAGE_EXTENSIONS).find(([, extension]) => name.endsWith(`.${extension}`))?.[0];
  if (!type || !ATTACHMENT_NAME.test(name)) return null;
  try { return { mediaType: type as ImageType, data: readFileSync(path.join(folder, name)).toString('base64') }; } catch { return null; }
}

/** Keeps a copy of a file a session sent; returns its stored name, or null when it cannot be read or is too big. */
export async function copyAttachment(folder: string, source: string): Promise<string | null> {
  try {
    const info = await stat(source);
    if (!info.isFile() || info.size > MAX_SENT_BYTES) return null;
    const extension = path.extname(source).slice(1).toLowerCase();
    return await storeCopy(folder, source, /^[a-z0-9]{1,8}$/.test(extension) ? (extension === 'jpeg' ? 'jpg' : extension === 'htm' ? 'html' : extension) : 'bin');
  } catch {
    return null;
  }
}

async function storeCopy(folder: string, source: string, extension: string): Promise<string> {
  await mkdir(folder, { recursive: true, mode: 0o700 });
  const copy = path.join(folder, `.copy-${randomUUID()}`);
  try {
    const hash = createHash('sha256');
    await pipeline(createReadStream(source), async function* (chunks: AsyncIterable<Buffer>) {
      for await (const chunk of chunks) {
        hash.update(chunk);
        yield chunk;
      }
    }, createWriteStream(copy, { mode: 0o600 }));
    const name = `${hash.digest('hex')}.${extension}`;
    const file = path.join(folder, name);
    if (!existsSync(file)) await rename(copy, file);
    return name;
  } finally {
    await rm(copy, { force: true });
  }
}

function store(folder: string, bytes: Buffer, extension: string): string {
  const name = `${createHash('sha256').update(bytes).digest('hex')}.${extension}`;
  const file = path.join(folder, name);
  if (!existsSync(file)) {
    mkdirSync(folder, { recursive: true, mode: 0o700 });
    writeFileSync(file, bytes, { mode: 0o600 });
  }
  return name;
}

/**
 * A published page with the files it loads (its own files and uploaded assets, by the path the page names them with,
 * "_blob/<id>" for an asset), all stored. Served under /pages/<bundle>/ (http.ts).
 */
export interface PageBundle { page: string; files: Record<string, string> }

/** Stores a page's files and the bundle naming them; returns the bundle's stored name, or null when no file could be read. */
export async function bundlePage(folder: string, page: string, sources: Readonly<Record<string, string>>): Promise<string | null> {
  const files: Record<string, string> = {};
  for (const [published, source] of Object.entries(sources)) {
    const stored = await copyAttachment(folder, source);
    if (stored) files[published] = stored;
  }
  if (!Object.keys(files).length) return null;
  return store(folder, Buffer.from(JSON.stringify({ page, files } satisfies PageBundle)), BUNDLE_EXTENSION);
}

export async function readBundle(folder: string, hash: string): Promise<PageBundle | null> {
  try {
    const bundle = JSON.parse(await readFile(path.join(folder, `${hash}.${BUNDLE_EXTENSION}`), 'utf8')) as PageBundle;
    return typeof bundle.page === 'string' && bundle.files && typeof bundle.files === 'object' ? bundle : null;
  } catch {
    return null;
  }
}

const BUNDLE_EXTENSION = 'bundle';

/** A file stored this recently is kept even when no log names it yet: its message may be on its way. */
export const SWEEP_GRACE_MS = 60 * 60 * 1000;

export const ATTACHMENT_PATTERN = /[0-9a-f]{64}\.[a-z0-9]{1,8}/g;

/**
 * Everything the session logs hold that matches each of `patterns` (global). The logs are read as text: a stored name is
 * distinctive enough to be found wherever an event holds it.
 */
export async function namedInLogs(logsDir: string, patterns: readonly RegExp[], beside: readonly string[] = []): Promise<Set<string>[]> {
  const named = patterns.map(() => new Set<string>());
  const readLog = async (file: string) => {
    for await (const line of createInterface({ input: createReadStream(file, { encoding: 'utf8' }), crlfDelay: Infinity })) {
      for (const [index, pattern] of patterns.entries()) for (const [name] of line.matchAll(pattern)) named[index].add(name);
    }
  };
  const readKept = (file: string) => readLog(file).catch((error: NodeJS.ErrnoException) => { if (error.code !== 'ENOENT') throw error; });
  for (const folder of [logsDir, switchedOffFolder(logsDir)]) {
    for (const log of (await readdir(folder).catch(() => [] as string[])).filter((name) => name.endsWith('.jsonl'))) {
      await readKept(path.join(folder, log));
    }
  }
  for (const file of beside) await readKept(file);
  return named;
}

/** Removes the stored files no session log names any more (their sessions were forgotten), nor `shown`; returns how many. */
export async function sweepAttachments(folder: string, named: ReadonlySet<string>, now = Date.now(), shown: ReadonlySet<string> = new Set()): Promise<number> {
  const stored = (await readdir(folder).catch(() => [] as string[])).filter((name) => ATTACHMENT_NAME.test(name));
  if (!stored.length) return 0;
  const kept = new Set([...named, ...shown]);
  // a page's files are named by its bundle only
  for (const bundle of [...kept].filter((name) => name.endsWith(`.${BUNDLE_EXTENSION}`))) {
    for (const [name] of (await readFile(path.join(folder, bundle), 'utf8').catch(() => '')).matchAll(ATTACHMENT_PATTERN)) kept.add(name);
  }
  let removed = 0;
  for (const name of stored.filter((candidate) => !kept.has(candidate))) {
    const file = path.join(folder, name);
    if (now - (await stat(file)).mtimeMs < SWEEP_GRACE_MS) continue;
    await rm(file, { force: true });
    removed++;
  }
  return removed;
}
