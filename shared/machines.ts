// The other computers running Snowkite that this one drives ("machines"): what the page is told of each, and the only
// kind of address one is reached at, its Tailscale name over https.
import type { DeviceScope } from './devices.ts';
import type { ClientMessage, ServerMessage, SessionInfo } from './protocol.ts';

/** How many machines at once. */
export const MAX_MACHINES = 1;
/** 8 characters this computer draws for a machine: the prefix of every id of its sessions and terminals. */
export const MACHINE_ID = /^[a-z0-9]{8}$/;
/** The machine whose prefix an id carries (`<machine>_<id>`); null for one of this computer, which never has one. */
export const machineOf = (id: string): string | null => /^([a-z0-9]{8})_/.exec(id)?.[1] ?? null;

/** The machine a message names, by its `machine` field or an id with a machine's prefix; null when all of it is this computer's. */
export function namedMachine(message: ClientMessage): string | null {
  const { machine, sessionId, terminalId, questionId, sessions } = message as { machine?: string; sessionId?: string; terminalId?: string; questionId?: string; sessions?: string[] };
  if (machine !== undefined) return machine;
  for (const id of [sessionId, terminalId, questionId, ...sessions ?? []]) {
    const found = id && machineOf(id);
    if (found) return found;
  }
  return null;
}

/** What a page sends on its own: nothing is said when its machine is away. */
export const QUIET: ReadonlySet<ClientMessage['t']> = new Set<ClientMessage['t']>(['seen', 'log', 'browserInput', 'pointElement', 'terminalResize', 'terminalDetach']);

/** `older` / `newer`: its Snowkite does not speak what this one does; `revoked`: it no longer knows this computer. */
export type MachineState = 'connecting' | 'online' | 'offline' | 'older' | 'newer' | 'revoked';
export interface MachineInfo { id: string; name: string; address: string; state: MachineState; version?: string; seenAt?: number }
/** A machine as `hello` tells it: with the last sessions known of it. A phone gets no `address`. */
export type MachineKnown = MachineInfo & { sessions: SessionInfo[] };
/** A link being made from this computer: `code`, the 6 digits to compare once the machine asks its user; `error`, why it was not made. */
export interface MachineLinking { code?: string; error?: string }

/** What a machine says of itself at each connection, and what it lets this computer do there (`device.scope`). */
export type MachineHello = Pick<Extract<ServerMessage, { t: 'hello' }>, 'models' | 'commands' | 'folderCommands' | 'roots' | 'quota' | 'claude' | 'preferences' | 'workerStatus' | 'workerDetails' | 'needsNode' | 'browserAvailable' | 'browsers'> & { device: { scope: DeviceScope } };
/** A machine's sessions, told anew at each connection to it. */
export interface MachineSnapshot { t: 'machine'; id: string; sessions: SessionInfo[]; hello: MachineHello }

/** a name under ts.net: no IP address, no other domain */
const HOST = /^(?:[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?\.)+ts\.net$/;

/** `https://<name>.ts.net` as typed, or null: no port, user, path, query nor fragment. */
export function machineAddress(raw: unknown): string | null {
  if (typeof raw !== 'string' || !URL.canParse(raw)) return null;
  const url = new URL(raw);
  return url.protocol === 'https:' && HOST.test(url.hostname) && !url.port && url.href === `${url.origin}/` ? url.origin : null;
}

/** The link a machine prints (`https://<name>.ts.net/computer#<id>.<code>`): its address and the offer, or null. */
export function parseOfferLink(raw: unknown): { address: string; id: string; code: string } | null {
  if (typeof raw !== 'string') return null;
  const [page = '', offer = '', ...rest] = raw.trim().split('#');
  const address = page.endsWith('/computer') ? machineAddress(page.slice(0, -'/computer'.length)) : null;
  const [, id, code] = /^([\w-]{12})\.([\w-]{43})$/.exec(offer) ?? [];
  return address && id && code && !rest.length ? { address, id, code } : null;
}
