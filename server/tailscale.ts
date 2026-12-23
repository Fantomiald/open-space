// The phone's access (Preferences.phoneAccess): `tailscale serve` gives this computer an https address on the user's
// tailnet (https://<computer>.<tailnet>.ts.net, a real certificate) and hands its requests to the bridge on 127.0.0.1,
// keeping that name as the Host. Https makes the page a secure context on the phone (copy buttons, notifications), and
// the bridge never listens beyond the loopback. Only the user's own Tailscale devices reach that address.
import { execFile } from 'node:child_process';
import { existsSync } from 'node:fs';
import path from 'node:path';
import { PHONE_MODS_PORT } from '../shared/mods.ts';

/** The CLI of the Mac app (App Store or standalone), else Homebrew's or the open-source package's, else the Windows installer's. */
const CANDIDATES = process.platform === 'win32'
  ? [path.win32.join(process.env.ProgramFiles ?? 'C:/Program Files', 'Tailscale', 'tailscale.exe')]
  : ['/Applications/Tailscale.app/Contents/MacOS/Tailscale', '/opt/homebrew/bin/tailscale', '/usr/local/bin/tailscale', '/usr/bin/tailscale'];
const TIMEOUT_MS = 15_000;

/** OFFICE_TAILSCALE names another program to run in its place, as CLAUDE_BIN does: the computer's own is then never run. */
export const findTailscale = (env: NodeJS.ProcessEnv = process.env): string | null =>
  (env.OFFICE_TAILSCALE ? [env.OFFICE_TAILSCALE] : CANDIDATES).find((file) => existsSync(file)) ?? null;

/** This computer's name on the tailnet, from `tailscale status --json`; null when Tailscale is stopped or signed out. */
export function tailscaleName(status: unknown): string | null {
  if (typeof status !== 'object' || status === null) return null;
  const { BackendState, Self } = status as { BackendState?: unknown; Self?: { DNSName?: unknown } };
  if (BackendState !== 'Running' || typeof Self?.DNSName !== 'string') return null;
  const name = Self.DNSName.replace(/\.$/, '').toLowerCase();
  return /^[a-z0-9-]+(\.[a-z0-9-]+)+$/.test(name) ? name : null;
}

/** The login of this computer's owner on the tailnet (Self.UserID in User), lowercased; null when Tailscale does not say. */
export function tailscaleOwner(status: unknown): string | null {
  if (typeof status !== 'object' || status === null) return null;
  const { Self, User } = status as { Self?: { UserID?: unknown }; User?: Record<string, { LoginName?: unknown }> };
  const login = User?.[String(Self?.UserID)]?.LoginName;
  return typeof login === 'string' && login.trim() ? login.trim().toLowerCase() : null;
}

// the Mac app's binary only acts as the CLI when it sees a terminal (TERM): launched from the Dock, Open Space has none
const run = (cli: string, args: string[]) => new Promise<string>((resolve, reject) => {
  execFile(cli, args, { timeout: TIMEOUT_MS, env: { ...process.env, TERM: process.env.TERM || 'dumb' } }, (error, stdout, stderr) => (error ? reject(new Error(stderr.trim() || error.message)) : resolve(stdout)));
});

export async function readTailscale(cli: string): Promise<{ name: string | null; owner: string | null }> {
  try {
    const status: unknown = JSON.parse(await run(cli, ['status', '--json']));
    return { name: tailscaleName(status), owner: tailscaleOwner(status) };
  } catch {
    return { name: null, owner: null };
  }
}

/**
 * Whether `tailscale serve status --json` (its ServeConfig) still hands https://<name> (port 443) to the bridge on this
 * port: someone may have run `tailscale serve reset`, or another program may have put its own server there.
 */
export function servesBridge(config: unknown, name: string, port: number, httpsPort = 443): boolean {
  if (typeof config !== 'object' || config === null) return false;
  const web = (config as { Web?: Record<string, { Handlers?: Record<string, { Proxy?: unknown }> }> }).Web;
  const proxy = web?.[`${name}:${httpsPort}`]?.Handlers?.['/']?.Proxy;
  if (typeof proxy !== 'string') return false;
  const target = /^(?:https?:\/\/)?(?:127\.0\.0\.1|localhost):(\d+)\/?$/.exec(proxy.trim());
  return target !== null && Number(target[1]) === port;
}

/** What `tailscale serve status --json` says; null when Tailscale did not say (its CLI failed). */
async function serveConfig(cli: string): Promise<unknown> {
  try {
    // nothing served: an empty config, or no output at all
    const out = (await run(cli, ['serve', 'status', '--json'])).trim();
    return out ? JSON.parse(out) : {};
  } catch {
    return null;
  }
}

/** Whether the bridge is still what https://<name> serves; null when Tailscale did not say (its CLI failed). */
export async function bridgeServed(cli: string, name: string, port: number): Promise<boolean | null> {
  const config = await serveConfig(cli);
  return config === null ? null : servesBridge(config, name, port);
}

/** Serves the bridge on https://<name> (port 443). It fails while HTTPS certificates are off in the tailnet's DNS settings. */
export const serveBridge = (cli: string, port: number) => run(cli, ['serve', '--bg', '--https=443', `http://127.0.0.1:${port}`]);

/** The mods on https://<name>:8443: each under its own name on the Mac (<mod>.localhost), which the phone cannot reach. */
export const serveMods = (cli: string, modsPort: number) => run(cli, ['serve', '--bg', `--https=${PHONE_MODS_PORT}`, `http://127.0.0.1:${modsPort}`]);

/**
 * Switches off what is served under `name`: 443 and the mods port, each only if it still points at our own ports (another
 * program may hold it now). Returns the https ports left alone; nothing is switched off when Tailscale does not say.
 */
export async function stopServing(cli: string, name: string, port: number, modsPort: number): Promise<number[]> {
  const config = await serveConfig(cli);
  if (config === null) return [443, PHONE_MODS_PORT];
  const left: number[] = [];
  if (servesBridge(config, name, port)) await run(cli, ['serve', '--https=443', 'off']);
  else left.push(443);
  if (servesBridge(config, name, modsPort, PHONE_MODS_PORT)) await run(cli, ['serve', `--https=${PHONE_MODS_PORT}`, 'off']);
  else left.push(PHONE_MODS_PORT);
  return left;
}
