// The server of a React Native app's code (Metro, started by Expo or React Native): found when the user already runs one,
// started otherwise, asked to reload the app. One of the user's is used as it is and never stopped.
import http from 'node:http';
import { existsSync, realpathSync } from 'node:fs';
import net from 'node:net';
import path from 'node:path';
import { WebSocket } from 'ws';
import type { IosApp } from './ios-apps.ts';

export const FIRST_PORT = 8081;
/** the ports looked at: Expo and React Native take the next one when theirs is used */
const PORTS = 10;
const ANSWER_MS = 1500;

export const real = (folder: string) => { try { return realpathSync(folder); } catch { return path.resolve(folder); } };

/** Whose code a port serves: a folder, '' for a Metro that does not say, null for anything else. Asked on a connection of its own: one kept from a Metro since closed would hide the next one on its port. */
export function metroAt(port: number): Promise<string | null> {
  return new Promise((resolve) => {
    const request = http.get({ host: '127.0.0.1', port, path: '/status', agent: false }, (answer) => {
      let text = '';
      answer.setEncoding('utf8').on('data', (chunk: string) => { text += chunk; if (text.length > 1000) request.destroy(); });
      answer.on('close', () => resolve(null));
      answer.on('end', () => {
        const root = answer.headers['x-react-native-project-root'];
        let folder = typeof root === 'string' ? root : '';
        try { folder = decodeURI(folder); } catch { /* as it is */ }
        resolve(text.includes('packager-status:running') ? folder : null);
      });
    });
    const late = setTimeout(() => request.destroy(), ANSWER_MS);
    request.on('error', () => resolve(null));
    request.on('close', () => { clearTimeout(late); resolve(null); });
  });
}

/** The port that already serves this app's code, or null. */
export async function runningMetro(root: string, first = FIRST_PORT): Promise<number | null> {
  const wanted = real(root);
  const found = await Promise.all(Array.from({ length: PORTS }, async (_, at) => {
    const served = await metroAt(first + at);
    return served !== null && served !== '' && real(served) === wanted ? first + at : null;
  }));
  return found.find((port) => port !== null) ?? null;
}

const isFreeOn = (port: number, host?: string) => new Promise<boolean>((resolve) => {
  const probe = net.createServer().once('error', () => resolve(false)).listen({ port, host }, () => probe.close(() => resolve(true)));
});
/** Both are asked: macOS lets one program listen everywhere on a port another holds for this computer only. */
const isFree = async (port: number) => await isFreeOn(port, '127.0.0.1') && await isFreeOn(port);

/** A port nobody listens on, nor is about to (`taken`). */
export async function freePort(taken: ReadonlySet<number> = new Set(), first = FIRST_PORT): Promise<number> {
  for (let port = first; port < first + 100; port++) if (!taken.has(port) && await isFree(port)) return port;
  throw new Error('no free port for Metro');
}

/** A program of the app's own packages, looked for up to the top of its repository (a monorepo keeps them there). */
export function packageBin(root: string, name: string): string | null {
  for (let folder = path.resolve(root); ; folder = path.dirname(folder)) {
    const file = path.join(folder, 'node_modules', '.bin', process.platform === 'win32' ? `${name}.cmd` : name);
    if (existsSync(file)) return file;
    if (path.dirname(folder) === folder || existsSync(path.join(folder, '.git'))) return null;
  }
}

/** How to run such a program: Windows runs a .cmd by its shell only, given its path from the app's folder, which holds no space. */
export function binCommand(root: string, bin: string, args: string[], platform = process.platform): [string, string[]] {
  return platform === 'win32' ? ['cmd.exe', ['/d', '/c', path.relative(root, bin), ...args]] : [bin, args];
}

/** The command that serves an app's code on a port, to this computer only (both listen to the whole network otherwise), or null when its packages are not installed. */
export function metroCommand(app: Pick<IosApp, 'kind' | 'root'>, port: number): [string, string[]] | null {
  const bin = packageBin(app.root, app.kind === 'expo' ? 'expo' : 'react-native');
  return bin ? binCommand(app.root, bin, ['start', '--port', String(port), '--host', app.kind === 'expo' ? 'localhost' : '127.0.0.1']) : null;
}

/** Asks every app a Metro serves to read its code again. */
export function reloadApps(port: number): Promise<boolean> {
  return new Promise((resolve) => {
    const socket = new WebSocket(`ws://127.0.0.1:${port}/message`, { handshakeTimeout: ANSWER_MS });
    socket.once('open', () => socket.send(JSON.stringify({ version: 2, method: 'reload' }), (error) => { socket.close(); resolve(!error); }));
    socket.once('error', () => resolve(false));
  });
}
