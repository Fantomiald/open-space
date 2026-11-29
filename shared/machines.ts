// The remote machines the user added (Réglages › Machines): where they are, how they are reached, which folders
// their sessions may work in. Plain data, shared by the server and the page.

/** `lan`: a private address of the local network; `tailscale`: a peer of the user's tailnet (required off the LAN). */
export type MachineNetwork = 'lan' | 'tailscale';

export interface Machine {
  /** random, [a-z0-9]{12}: names its folder under OFFICE_DIR/machines/ and its sessions' `machine` */
  id: string;
  name: string;
  /** what the user typed: an IP, a .local name, a MagicDNS name */
  host: string;
  port: number;
  user: string;
  network: MachineNetwork;
  /** absolute folders of the machine its sessions may work in (realpath on the machine) */
  roots: string[];
  /** the pinned host key ("ssh-ed25519 AAAA…"), set once the user confirmed its fingerprint; absent until then */
  hostKey?: string;
}

/** What the page shows of a machine's link, from the hub (never stored). */
export type MachineLinkState =
  | { state: 'unpaired' }
  | { state: 'connecting' }
  | { state: 'online'; node: string; claude: string | null; nodeOutdated: boolean; agentPending?: boolean }
  | { state: 'offline'; reason: string };

/**
 * What a session on a remote machine does not have yet: each one reads or runs something in the session's folder on
 * this computer. The server refuses them for a remote session, the page leaves them out (one list for both).
 * `mentions` is "@" for files and folders only: "@" for another session reads nothing on disk and stays.
 */
export const REMOTE_UNSUPPORTED = [
  'files', 'changes', 'git', 'shell', 'mentions', 'worktree', 'browser', 'chrome', 'secrets',
  'duplicate', 'resume', 'aside', 'terminal', 'uploads', 'roles',
] as const;
export type RemoteFeature = (typeof REMOTE_UNSUPPORTED)[number];
export const remoteHas = (machine: string | undefined, feature: RemoteFeature) => !machine || !(REMOTE_UNSUPPORTED as readonly string[]).includes(feature);

export const MACHINE_ID = /^[a-z0-9]{12}$/;
export const MACHINE_USER = /^[a-z_][a-z0-9_.-]{0,31}$/i;
/** a host name or an IP literal (v4 or v6, no brackets); resolved and checked against `network` before each connection */
export const MACHINE_HOST = /^(?:[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?(?:\.[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?)*|[0-9a-f:.]+)$/i;

const v4 = (address: string): number[] | null => {
  const parts = address.split('.');
  if (parts.length !== 4 || !parts.every((part) => /^\d{1,3}$/.test(part) && Number(part) <= 255)) return null;
  return parts.map(Number);
};

/** 100.64.0.0/10 (the addresses Tailscale gives) or Tailscale's IPv6 range fd7a:115c:a1e0::/48. */
export function isTailscaleAddress(address: string): boolean {
  const bytes = v4(address);
  if (bytes) return bytes[0] === 100 && bytes[1] >= 64 && bytes[1] <= 127;
  return /^fd7a:115c:a1e0:/i.test(address);
}

/** A private address of the local network: 10/8, 172.16/12, 192.168/16, IPv4 link-local, IPv6 ULA (fc00::/7) or link-local. Never loopback, never Tailscale's. */
export function isLanAddress(address: string): boolean {
  const bytes = v4(address);
  if (bytes) {
    const [a, b] = bytes;
    return a === 10 || (a === 172 && b >= 16 && b <= 31) || (a === 192 && b === 168) || (a === 169 && b === 254);
  }
  if (isTailscaleAddress(address)) return false;
  return /^f[cd][0-9a-f]{2}:/i.test(address) || /^fe[89ab][0-9a-f]:/i.test(address);
}

/** Whether an address resolved for a machine is one it may be reached at: nothing on the internet, ever. */
export const addressAllowed = (network: MachineNetwork, address: string) => (network === 'tailscale' ? isTailscaleAddress(address) : isLanAddress(address));

/** A path of a machine without its trailing slashes (the root alone stays "/"). */
export const trimSlash = (path: string): string => (path.length > 1 ? path.replace(/\/+$/, '') || '/' : path);

const within = (path: string, root: string) => path === root || path.startsWith(root === '/' ? '/' : `${root}/`);

/** Whether a path of a machine is one of its roots or inside one, as written (the machine compares real paths: rpc resolveDir). */
export const withinRoots = (path: string, roots: readonly string[]): boolean => roots.some((root) => within(trimSlash(path), trimSlash(root)));
