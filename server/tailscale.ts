// The phone's access (Preferences.phoneAccess): `tailscale serve` gives this computer an https address on the user's
// tailnet (https://<computer>.<tailnet>.ts.net, a real certificate) and hands its requests to the bridge on 127.0.0.1,
// keeping that name as the Host. Https makes the page a secure context on the phone (copy buttons, notifications), and
// the bridge never listens beyond the loopback. Only the user's own Tailscale devices reach that address.
import { execFile } from 'node:child_process';
import { existsSync } from 'node:fs';
import { PHONE_MODS_PORT } from '../shared/mods.ts';

/** The CLI of the Mac app (App Store or standalone), else Homebrew's or the open-source package's, else the Windows installer's. */
const CANDIDATES = ['/Applications/Tailscale.app/Contents/MacOS/Tailscale', '/opt/homebrew/bin/tailscale', '/usr/local/bin/tailscale', '/usr/bin/tailscale', 'C:\\Program Files\\Tailscale\\tailscale.exe'];
const TIMEOUT_MS = 15_000;

export const findTailscale = (): string | null => CANDIDATES.find((file) => existsSync(file)) ?? null;

/** This computer's name on the tailnet, from `tailscale status --json`; null when Tailscale is stopped or signed out. */
export function tailscaleName(status: unknown): string | null {
  if (typeof status !== 'object' || status === null) return null;
  const { BackendState, Self } = status as { BackendState?: unknown; Self?: { DNSName?: unknown } };
  if (BackendState !== 'Running' || typeof Self?.DNSName !== 'string') return null;
  const name = Self.DNSName.replace(/\.$/, '').toLowerCase();
  return /^[a-z0-9-]+(\.[a-z0-9-]+)+$/.test(name) ? name : null;
}

// the Mac app's binary only acts as the CLI when it sees a terminal (TERM): launched from the Dock, Open Space has none
export const runTailscale = (cli: string, args: string[]) => new Promise<string>((resolve, reject) => {
  execFile(cli, args, { timeout: TIMEOUT_MS, windowsHide: true, env: { ...process.env, TERM: process.env.TERM || 'dumb' } }, (error, stdout, stderr) => (error ? reject(new Error(stderr.trim() || error.message)) : resolve(stdout)));
});

/** `tailscale status --json`, parsed; null when the CLI does not answer with JSON. */
export async function readTailscaleStatus(cli: string): Promise<unknown> {
  try {
    return JSON.parse(await runTailscale(cli, ['status', '--json']));
  } catch {
    return null;
  }
}

export const readTailscaleName = async (cli: string): Promise<string | null> => tailscaleName(await readTailscaleStatus(cli));

export interface TailnetPeer { dnsName: string; ips: string[]; online: boolean }

/** The other devices of the tailnet, from `tailscale status --json` (`Peer`); none while Tailscale is stopped or signed out. */
export function tailnetPeers(status: unknown): TailnetPeer[] {
  if (typeof status !== 'object' || status === null) return [];
  const { BackendState, Peer } = status as { BackendState?: unknown; Peer?: unknown };
  if (BackendState !== 'Running' || typeof Peer !== 'object' || Peer === null) return [];
  return Object.values(Peer).flatMap((peer: { DNSName?: unknown; TailscaleIPs?: unknown; Online?: unknown }) => {
    if (typeof peer !== 'object' || peer === null) return [];
    const ips = Array.isArray(peer.TailscaleIPs) ? peer.TailscaleIPs.filter((ip): ip is string => typeof ip === 'string') : [];
    const dnsName = typeof peer.DNSName === 'string' ? peer.DNSName.replace(/\.$/, '').toLowerCase() : '';
    return [{ dnsName, ips, online: peer.Online === true }];
  });
}

/** Serves the bridge on https://<name> (port 443). It fails while HTTPS certificates are off in the tailnet's DNS settings. */
export const serveBridge = (cli: string, port: number) => runTailscale(cli, ['serve', '--bg', '--https=443', `http://127.0.0.1:${port}`]);

/** The mods on https://<name>:8443: each under its own name on the Mac (<mod>.localhost), which the phone cannot reach. */
export const serveMods = (cli: string, modsPort: number) => runTailscale(cli, ['serve', '--bg', `--https=${PHONE_MODS_PORT}`, `http://127.0.0.1:${modsPort}`]);

export async function stopServing(cli: string) {
  await runTailscale(cli, ['serve', '--https=443', 'off']);
  await runTailscale(cli, ['serve', `--https=${PHONE_MODS_PORT}`, 'off']).catch(() => { /* never served (an older version) */ });
}
