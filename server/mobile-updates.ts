// The updates of the mobile app (Open Space mobile), served to the phone over the Expo Updates protocol v1: its
// JavaScript changes without a new App Store build. They are published into OFFICE_DIR/mobile-updates by the app's
// own publish script on this computer, already signed with a key the server never holds; the server only serves them,
// and the app checks each manifest against the certificate it was built with. The folder:
//   runtimes/<runtime version>/latest.json   {"id"}: the update a phone of that native build gets
//   updates/<id>/manifest.json, signature.txt  the manifest exactly as signed, and its RSA-SHA256 signature
//   assets/<sha-256 hex>                       the bundle and the pictures and fonts it uses
// Any session may write in that folder, and what is served needs no cookie: a file goes out only when its own bytes
// prove it belongs to an update, so a link to one of Atrium's keys, hard or symbolic, gives nothing.
import { createHash, randomUUID } from 'node:crypto';
import { constants } from 'node:fs';
import { open, realpath, type FileHandle } from 'node:fs/promises';
import path from 'node:path';

export const mobileUpdatesFolder = (dataDir: string) => path.join(dataDir, 'mobile-updates');

/** The key id the app's certificate is configured with (app.json updates.codeSigningMetadata). */
const KEY_ID = 'main';
const SEGMENT = /^[\w.-]{1,128}$/;
const SHA256_HEX = /^[0-9a-f]{64}$/;
const PROTOCOL_HEADERS = { 'expo-protocol-version': '1', 'expo-sfv-version': '0', 'cache-control': 'private, max-age=0' };

/** Base64 of an RSA signature, for a key of 2048, 3072 or 4096 bits. */
const SIGNATURE = /^(?:[A-Za-z0-9+/]{342}==|[A-Za-z0-9+/]{512}|[A-Za-z0-9+/]{683}=)$/;
const MAX_TEXT_BYTES = { latest: 4096, manifest: 1024 * 1024, signature: 4096 };
export const MAX_ASSET_BYTES = 64 * 1024 * 1024;
const CHUNK_BYTES = 256 * 1024;

export interface StoredUpdate { id: string; body: string; signature: string }

const safe = (value: string) => SEGMENT.test(value) && value !== '.' && value !== '..';

const sha256 = (bytes: Buffer) => createHash('sha256').update(bytes).digest();

/**
 * Opens a plain file of the folder, at most `maxBytes` long, to be read through that descriptor alone. Null when the
 * folder, or anything on the way to the file, is a link. Never waits on a named pipe.
 */
async function openPlainFile(dir: string, segments: string[], maxBytes: number): Promise<{ handle: FileHandle; size: number } | null> {
  let handle: FileHandle | undefined;
  try {
    const file = path.join(await realpath(path.dirname(dir)), path.basename(dir), ...segments);
    if (await realpath(file) !== file) return null;
    handle = await open(file, constants.O_RDONLY | (constants.O_NOFOLLOW ?? 0) | (constants.O_NONBLOCK ?? 0));
    const stats = await handle.stat();
    if (stats.isFile() && stats.size <= maxBytes && await realpath(file) === file) return { handle, size: stats.size };
    await handle.close();
    return null;
  } catch {
    await handle?.close();
    return null;
  }
}

/** The bytes at a position, fewer when the file ends before. */
async function readAt(handle: FileHandle, position: number, length: number): Promise<Buffer> {
  const bytes = Buffer.alloc(length);
  let filled = 0;
  while (filled < length) {
    const { bytesRead } = await handle.read(bytes, filled, length - filled, position + filled);
    if (bytesRead === 0) break;
    filled += bytesRead;
  }
  return bytes.subarray(0, filled);
}

async function readText(dir: string, segments: string[], maxBytes: number): Promise<string | null> {
  const opened = await openPlainFile(dir, segments, maxBytes);
  if (!opened) return null;
  try { return (await readAt(opened.handle, 0, opened.size)).toString('utf8'); } catch { return null; } finally { await opened.handle.close(); }
}

function parseObject(text: string | null): Record<string, unknown> | null {
  try {
    const value: unknown = JSON.parse(text ?? 'null');
    return typeof value === 'object' ? value as Record<string, unknown> | null : null;
  } catch { return null; }
}

/** The update published last for a native build (its runtime version), or null when there is none or its files are not those of an update. */
export async function latestUpdate(dir: string, runtimeVersion: string): Promise<StoredUpdate | null> {
  if (!safe(runtimeVersion)) return null;
  const id = parseObject(await readText(dir, ['runtimes', runtimeVersion, 'latest.json'], MAX_TEXT_BYTES.latest))?.id;
  if (typeof id !== 'string' || !safe(id)) return null;
  const body = await readText(dir, ['updates', id, 'manifest.json'], MAX_TEXT_BYTES.manifest);
  const manifest = parseObject(body);
  if (!body || manifest?.id !== id || manifest.runtimeVersion !== runtimeVersion) return null;
  const signature = (await readText(dir, ['updates', id, 'signature.txt'], MAX_TEXT_BYTES.signature))?.trim();
  return signature && SIGNATURE.test(signature) ? { id, body, signature } : null;
}

export interface Answer { status: number; headers: Record<string, string>; body: string }

/** The manifest as one part of a multipart answer, signed when the app asks; 204 when it runs it already, or none is published. */
export function manifestAnswer(update: StoredUpdate | null, request: { expectSignature: boolean; currentUpdateId: string | null }): Answer {
  if (!update || update.id === request.currentUpdateId) return { status: 204, headers: { ...PROTOCOL_HEADERS }, body: '' };
  const boundary = `expo-${randomUUID()}`;
  const partHeaders = [
    'content-type: application/json; charset=utf-8',
    'content-disposition: form-data; name="manifest"',
    ...(request.expectSignature ? [`expo-signature: sig="${update.signature}", keyid="${KEY_ID}"`] : []),
  ];
  return {
    status: 200,
    headers: { ...PROTOCOL_HEADERS, 'content-type': `multipart/mixed; boundary=${boundary}` },
    body: `--${boundary}\r\n${partHeaders.join('\r\n')}\r\n\r\n${update.body}\r\n--${boundary}--\r\n`,
  };
}

/** An asset whose bytes were checked; the caller closes it, read or not. */
export interface StoredAsset { size: number; chunks: () => AsyncGenerator<Buffer>; close: () => Promise<void> }

/**
 * The asset published under its SHA-256, or null when the bytes there have another one. They are read twice, a chunk at
 * a time: `chunks` throws rather than give bytes that changed since the check.
 */
export async function openAsset(dir: string, hex: string): Promise<StoredAsset | null> {
  if (!SHA256_HEX.test(hex)) return null;
  const opened = await openPlainFile(dir, ['assets', hex], MAX_ASSET_BYTES);
  if (!opened) return null;
  const { handle, size } = opened;
  const chunkAt = (position: number) => readAt(handle, position, Math.min(CHUNK_BYTES, size - position));
  const whole = createHash('sha256');
  const checked: Buffer[] = [];
  try {
    for (let position = 0; position < size; position += CHUNK_BYTES) {
      const chunk = await chunkAt(position);
      whole.update(chunk);
      checked.push(sha256(chunk));
    }
  } catch {
    await handle.close();
    return null;
  }
  if (whole.digest('hex') !== hex) {
    await handle.close();
    return null;
  }
  async function* chunks() {
    for (const [index, digest] of checked.entries()) {
      const chunk = await chunkAt(index * CHUNK_BYTES);
      if (!sha256(chunk).equals(digest)) throw new Error('The asset changed while it was served.');
      yield chunk;
    }
  }
  return { size, chunks, close: () => handle.close() };
}
