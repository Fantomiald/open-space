// The updates of the mobile app (Open Space mobile), served to the phone over the Expo Updates protocol v1: its
// JavaScript changes without a new App Store build. They are published into OFFICE_DIR/mobile-updates by the app's
// own publish script on this computer, already signed with a key the server never holds; the server only serves them,
// and the app checks each manifest against the certificate it was built with. The folder:
//   runtimes/<runtime version>/latest.json   {"id"}: the update a phone of that native build gets
//   updates/<id>/manifest.json, signature.txt  the manifest exactly as signed, and its RSA-SHA256 signature
//   assets/<sha-256 hex>                       the bundle and the pictures and fonts it uses
import { randomUUID } from 'node:crypto';
import { lstatSync, readFileSync } from 'node:fs';
import path from 'node:path';

export const mobileUpdatesFolder = (dataDir: string) => path.join(dataDir, 'mobile-updates');

/** The key id the app's certificate is configured with (app.json updates.codeSigningMetadata). */
const KEY_ID = 'main';
const SEGMENT = /^[\w.-]{1,128}$/;
const SHA256_HEX = /^[0-9a-f]{64}$/;
const PROTOCOL_HEADERS = { 'expo-protocol-version': '1', 'expo-sfv-version': '0', 'cache-control': 'private, max-age=0' };

export interface StoredUpdate { id: string; body: string; signature: string }

const safe = (value: string) => SEGMENT.test(value) && value !== '.' && value !== '..';

/** Whether a path is a file of the folder itself: a session writes there, and a link could lead to Atrium's own keys. */
const isPlainFile = (file: string) => lstatSync(file, { throwIfNoEntry: false })?.isFile() === true;

function readText(file: string): string | null {
  try { return isPlainFile(file) ? readFileSync(file, 'utf8') : null; } catch { return null; }
}

/** The update published last for a native build (its runtime version), or null. */
export function latestUpdate(dir: string, runtimeVersion: string): StoredUpdate | null {
  if (!safe(runtimeVersion)) return null;
  let id: unknown;
  try { id = (JSON.parse(readText(path.join(dir, 'runtimes', runtimeVersion, 'latest.json')) ?? 'null') as { id?: unknown } | null)?.id; } catch { return null; }
  if (typeof id !== 'string' || !safe(id)) return null;
  const body = readText(path.join(dir, 'updates', id, 'manifest.json'));
  const signature = readText(path.join(dir, 'updates', id, 'signature.txt'))?.trim();
  return body && signature ? { id, body, signature } : null;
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

/** The file of an asset published under its SHA-256, or null. */
export function assetFile(dir: string, hex: string): string | null {
  if (!SHA256_HEX.test(hex)) return null;
  const file = path.join(dir, 'assets', hex);
  return isPlainFile(file) ? file : null;
}
