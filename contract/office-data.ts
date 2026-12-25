// contract/office, a data folder of today: what the tests that open it share.
import { createECDH, generateKeyPairSync } from 'node:crypto';
import { readdirSync } from 'node:fs';
import net from 'node:net';
import path from 'node:path';
import type { TestContext } from 'node:test';

export const TEMPLATE = path.join(import.meta.dirname, 'office');

export const UNIT = { d: 86_400_000, h: 3_600_000, m: 60_000 };

/** A file of contract/office with its blanks filled: the folders of this run, dates near now, keys made for the run. */
export function filled(text: string, folders: Record<string, string>) {
  const now = Date.now();
  const pair = () => generateKeyPairSync('ec', { namedCurve: 'P-256' });
  const point = createECDH('prime256v1');
  point.generateKeys();
  const { x, y } = pair().publicKey.export({ format: 'jwk' });
  const privateKey = () => JSON.stringify(pair().privateKey.export({ format: 'jwk' }));
  return text
    .replace(/"\{\{(ago|in|hourAgo|minuteAgo) (\d+)([dhm])\}\}"/g, (_, kind: string, count: string, unit: 'd' | 'h' | 'm') => {
      const at = now + (kind === 'in' ? 1 : -1) * Number(count) * UNIT[unit];
      if (kind === 'hourAgo') return String(Math.floor(at / UNIT.h) * UNIT.h);
      return String(kind === 'minuteAgo' ? Math.floor(at / UNIT.m) : at);
    })
    .replaceAll('"{{devicePublicKey}}"', JSON.stringify({ kty: 'EC', crv: 'P-256', x, y }))
    .replaceAll('"{{machinePrivateKey}}"', privateKey)
    .replaceAll('"{{vapid}}"', privateKey)
    .replaceAll('{{pushPublicKey}}', point.getPublicKey('base64url'))
    .replaceAll('{{month}}', new Date(now).toISOString().slice(0, 7))
    // a blank and what follows it make a path of the system; all are inside a JSON string, where Windows' \ is escaped
    .replace(/\{\{(\w+)\}\}((?:\/[\w-]+)*)/g, (blank, name: string, under: string) => {
      if (!(name in folders)) return blank;
      return JSON.stringify(under ? path.join(folders[name], under) : folders[name]).slice(1, -1);
    });
}

/** Every file under `folder`, by its path from there, with `/` between names. */
export function filesUnder(folder: string, from = ''): string[] {
  return readdirSync(path.join(folder, from), { withFileTypes: true })
    .flatMap((entry) => (entry.isDirectory() ? filesUnder(folder, `${from}${entry.name}/`) : [`${from}${entry.name}`]))
    .sort();
}

// The bots of the folder make the server call Telegram: every call that leaves goes to this proxy instead, which refuses
// it. Node honours these variables from 22.21 and 24: an older one would reach the network, so these tests are left out.
const [major, minor] = process.versions.node.split('.').map(Number);
export const NO_PROXY_SUPPORT = !(major >= 24 || (major === 22 && minor >= 21));

export async function deadProxy(t: TestContext) {
  const asked = new Set<string>();
  const proxy = net.createServer((socket) => {
    socket.on('error', () => {});
    socket.once('data', (data) => {
      asked.add(String(data).split(' ')[1]);
      socket.end('HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n');
    });
  });
  await new Promise<void>((resolve) => proxy.listen(0, '127.0.0.1', resolve));
  t.after(() => void proxy.close());
  const url = `http://127.0.0.1:${(proxy.address() as net.AddressInfo).port}`;
  return { asked, env: { NODE_USE_ENV_PROXY: '1', HTTP_PROXY: url, HTTPS_PROXY: url, NO_PROXY: '127.0.0.1,localhost' } };
}
