import { constants } from 'node:fs';
import { open, realpath } from 'node:fs/promises';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import type { ImageType, ImageUpload } from '../../shared/protocol.ts';
import { asJson, asString } from '../json.ts';

/** The largest picture Atrium takes from an agent, as OpenCode caps its own inputs. */
export const PICTURE_MAX_BYTES = 20 * 1024 * 1024;

/** The most pictures one run keeps (each call is one image for Codex and OpenCode): the rest is dropped. */
export const PICTURE_MAX_COUNT = 8;

/** How long a picture an agent announced may take to land on disk (OpenCode saves it from a background job). */
export const PICTURE_WAIT_MS = 5 * 60_000;

const PICTURE_EXTENSIONS = ['.png', '.jpg', '.jpeg', '.webp', '.gif'] as const;

/** The picture types the thread shows (attachments.ts IMAGE_EXTENSIONS, not imported: it would close a cycle through session-log.ts). */
const PICTURE_TYPES: readonly string[] = ['image/png', 'image/jpeg', 'image/gif', 'image/webp'] satisfies readonly ImageType[];

/**
 * Where a picture an agent made is: its bytes (an ACP image block, codex-acp's `rawOutput.result`), a file it saved,
 * or the stem of a file it is still saving, whose extension follows the picture's format (OpenCode's background job).
 */
export type PictureRef = { data: ImageUpload } | { file: string } | { stem: string };

/** The type of a picture by its first bytes; null when it is none the thread shows. */
export function pictureType(head: Uint8Array): ImageType | null {
  const bytes = Buffer.from(head.buffer, head.byteOffset, head.byteLength);
  if (bytes.subarray(0, 8).equals(Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]))) return 'image/png';
  if (bytes.subarray(0, 3).equals(Buffer.from([0xff, 0xd8, 0xff]))) return 'image/jpeg';
  if (bytes.subarray(0, 4).toString('latin1') === 'GIF8') return 'image/gif';
  if (bytes.subarray(0, 4).toString('latin1') === 'RIFF' && bytes.subarray(8, 12).toString('latin1') === 'WEBP') return 'image/webp';
  return null;
}

/** A picture's size in pixels from its header (PNG, JPEG, GIF, WebP); empty when it cannot be read. */
export function pictureSize(bytes: Buffer): { width?: number; height?: number } {
  const type = pictureType(bytes.subarray(0, 16));
  if (type === 'image/png' && bytes.length >= 24) return { width: bytes.readUInt32BE(16), height: bytes.readUInt32BE(20) };
  if (type === 'image/gif' && bytes.length >= 10) return { width: bytes.readUInt16LE(6), height: bytes.readUInt16LE(8) };
  if (type === 'image/webp') return webpSize(bytes);
  if (type === 'image/jpeg') return jpegSize(bytes);
  return {};
}

function webpSize(bytes: Buffer): { width?: number; height?: number } {
  const chunk = bytes.subarray(12, 16).toString('latin1');
  if (chunk === 'VP8X' && bytes.length >= 30) return { width: 1 + bytes.readUIntLE(24, 3), height: 1 + bytes.readUIntLE(27, 3) };
  if (chunk === 'VP8 ' && bytes.length >= 30) return { width: bytes.readUInt16LE(26) & 0x3fff, height: bytes.readUInt16LE(28) & 0x3fff };
  if (chunk === 'VP8L' && bytes.length >= 25) {
    const bits = bytes.readUInt32LE(21);
    return { width: (bits & 0x3fff) + 1, height: ((bits >> 14) & 0x3fff) + 1 };
  }
  return {};
}

const JPEG_FRAMES = new Set([0xc0, 0xc1, 0xc2, 0xc3, 0xc5, 0xc6, 0xc7, 0xc9, 0xca, 0xcb, 0xcd, 0xce, 0xcf]);

function jpegSize(bytes: Buffer): { width?: number; height?: number } {
  for (let at = 2; at + 9 < bytes.length; ) {
    if (bytes[at] !== 0xff) return {};
    const marker = bytes[at + 1];
    if (JPEG_FRAMES.has(marker)) return { width: bytes.readUInt16BE(at + 7), height: bytes.readUInt16BE(at + 5) };
    at += 2 + bytes.readUInt16BE(at + 2);
  }
  return {};
}

/** A picture in base64, typed by its bytes rather than by what the agent says of it; null when it is none. */
export function pictureOfBase64(data: string): ImageUpload | null {
  if (Math.floor((data.length * 3) / 4) > PICTURE_MAX_BYTES) return null;
  const mediaType = data ? pictureType(Buffer.from(data.slice(0, 16), 'base64')) : null;
  return mediaType ? { mediaType, data } : null;
}

/** What a finished tool call says of itself, as the pictures are looked for in it. */
export interface PictureCall { kind?: string | null; title?: string | null; content?: readonly unknown[] | null; rawOutput?: unknown }

/** What codex-acp 2.16.1 titles a call of Codex's image_gen, of kind `other`. */
const CODEX_IMAGE_TITLE = 'Image generation';

/**
 * The picture codex-acp 2.16.1 gives back for an image generation, as relevé on 2026-12-21: an ACP image block or
 * `rawOutput.result` in base64, else `rawOutput.savedPath` and a resource link when Codex kept only a file. Any other
 * call (a file looked at, a screenshot of an MCP tool) gives none.
 */
export function codexPictures(call: PictureCall): PictureRef[] {
  if (call.kind !== 'other' || call.title !== CODEX_IMAGE_TITLE) return [];
  const found: PictureRef[] = [];
  for (const each of call.content ?? []) {
    const block = asJson(asJson(each).content);
    if (block.type === 'image' && PICTURE_TYPES.includes(asString(block.mimeType))) {
      const data = pictureOfBase64(asString(block.data));
      if (data) found.push({ data });
    }
  }
  const raw = asJson(call.rawOutput);
  const fromResult = pictureOfBase64(asString(raw.result));
  if (!found.length && fromResult) found.push({ data: fromResult });
  if (found.length) return found;
  const saved = asString(raw.savedPath) || (call.content ?? []).map((each) => asJson(asJson(each).content)).filter((block) => block.type === 'resource_link').map((block) => filePath(asString(block.uri))).find(isPicturePath);
  return saved && path.isAbsolute(saved) ? [{ file: saved }] : [];
}

/**
 * The picture OpenCode 2.6.6's generate_image will save: it starts a background job and names the file's stem in its
 * output ("It will be saved as <stem> with the extension of its real format").
 */
export function openCodePictures(_call: PictureCall, output: string): PictureRef[] {
  const stem = /It will be saved as ([^\r\n]+?) with the extension of its real format/.exec(output)?.[1];
  return stem && path.isAbsolute(stem) ? [{ stem }] : [];
}

/** A file:// URI as the path it names; any other text as it is. */
function filePath(uri: string): string {
  if (!/^file:\/\//i.test(uri)) return uri;
  try {
    return fileURLToPath(uri);
  } catch {
    return '';
  }
}

const isPicturePath = (file: string | undefined): file is string => !!file && PICTURE_EXTENSIONS.includes(path.extname(file).toLowerCase() as (typeof PICTURE_EXTENSIONS)[number]);

/**
 * The absolute paths of pictures an agent wrote in its words, bare or as file:// links (Antigravity's image-generator
 * answers with one). A path with spaces is only found under one of `folders`. Never a network path nor a web address.
 */
export function textPictures(text: string, folders: readonly string[] = []): PictureRef[] {
  const plain = text.replace(/file:\/\/\/?(?=[A-Za-z]:)|file:\/\/(?=\/)/gi, ' ');
  const paths = plain.match(/(?<![\w.~/\\%])(?:\/(?![\\/])|[A-Za-z]:[\\/])[^\s"'`<>()\]]+?\.(?:png|jpe?g|webp|gif)\b/gi) ?? [];
  const spaced = folders.flatMap((folder) => [...plain.matchAll(underFolder(folder))].map((match) => match[1]));
  return [...new Set([...paths, ...spaced].map(decodedPath))].map((file) => ({ file }));
}

/** Matches, at each place a text names `folder` (with either slash), the picture path that starts there, spaces included. */
function underFolder(folder: string): RegExp {
  const start = folder.split(/[\\/]/).map((part) => part.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')).join('[\\\\/]');
  return new RegExp(`(?=(${start}[\\\\/][^\\r\\n"'\`<>]*?\\.(?:png|jpe?g|webp|gif)\\b))`, 'gi');
}

function decodedPath(file: string): string {
  try {
    return decodeURIComponent(file);
  } catch {
    return file;
  }
}

/** Whether a path names another computer (`//host/share`, `\\host\share`) or a device (`\\?\`): only looking at it reaches the network on Windows. */
const isNetworkPath = (file: string) => /^[\\/]{2}/.test(file);

/** Whether `file` lies inside `folder`, as both are written. */
const inside = (folder: string, file: string) => {
  const relative = path.relative(folder, file);
  return relative !== '' && !relative.startsWith('..') && !path.isAbsolute(relative);
};

/**
 * Reads a picture file an agent named, only from one of its own picture folders, only a file of at most PICTURE_MAX_BYTES
 * whose bytes are a picture the thread shows: an agent cannot have Atrium read anything else. The path must be in a
 * folder as written before the disk is touched, and still be once its links are resolved.
 */
export async function readPicture(file: string, folders: readonly string[]): Promise<ImageUpload | null> {
  if (isNetworkPath(file)) return null;
  try {
    const roots = (await Promise.all(folders.map((folder) => realpath(folder).catch(() => null)))).filter((root) => root !== null);
    if (![...folders, ...roots].some((folder) => inside(folder, file))) return null;
    const real = await realpath(file);
    if (!roots.some((root) => inside(root, real))) return null;
    const bytes = await readOpened(real);
    if (!bytes || (await realpath(file)) !== real) return null;
    const mediaType = pictureType(bytes.subarray(0, 16));
    return mediaType ? { mediaType, data: bytes.toString('base64') } : null;
  } catch {
    return null;
  }
}

/** A regular file of at most PICTURE_MAX_BYTES, opened without following a link nor waiting on a pipe, and measured on what was opened. */
async function readOpened(file: string): Promise<Buffer | null> {
  const handle = await open(file, constants.O_RDONLY | (constants.O_NOFOLLOW ?? 0) | (constants.O_NONBLOCK ?? 0));
  try {
    const stats = await handle.stat();
    if (!stats.isFile() || stats.size > PICTURE_MAX_BYTES) return null;
    return await handle.readFile();
  } finally {
    await handle.close();
  }
}

/** The file a stem became, once its background job saved it, read as `readPicture` does; null once `timeoutMs` passed. */
export async function waitForPicture(stem: string, folders: readonly string[], timeoutMs = PICTURE_WAIT_MS, everyMs = 1000, stopped: () => boolean = () => false): Promise<ImageUpload | null> {
  const until = Date.now() + timeoutMs;
  for (;;) {
    for (const extension of PICTURE_EXTENSIONS) {
      const picture = await readPicture(`${stem}${extension}`, folders);
      if (picture) return picture;
    }
    if (Date.now() >= until || stopped()) return null;
    await new Promise((resolve) => setTimeout(resolve, everyMs));
  }
}

/** Each picture a run named, read or waited for; the same picture named twice is kept once. */
export async function resolvePictures(refs: readonly PictureRef[], folders: readonly string[], options: { timeoutMs?: number; everyMs?: number; stopped?: () => boolean } = {}): Promise<ImageUpload[]> {
  const pictures: ImageUpload[] = [];
  for (const ref of refs) {
    if (pictures.length >= PICTURE_MAX_COUNT) break;
    const picture = 'data' in ref ? ref.data : 'file' in ref ? await readPicture(ref.file, folders) : await waitForPicture(ref.stem, folders, options.timeoutMs, options.everyMs, options.stopped);
    if (picture && !pictures.some((each) => each.data === picture.data)) pictures.push(picture);
  }
  return pictures;
}
