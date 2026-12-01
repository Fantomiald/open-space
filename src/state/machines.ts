// The remote machines (Réglages › Machines) as the page knows them: the list and each link's state sent by the server,
// the pairing of a machine being added (the command to paste, the host key to compare), and the folders a new session
// can pick on a machine. What a remote session lacks is shared/machines.ts' `remoteHas`: the page asks it, nowhere else.
import { create } from 'zustand';
import { isLanAddress, isTailscaleAddress, MACHINE_HOST, MACHINE_USER, remoteHas, trimSlash, withinRoots, type Machine, type MachineLinkState, type MachineNetwork, type RemoteFeature } from '../../shared/machines.ts';
import type { ClientMessage, SessionInfo } from '../../shared/protocol.ts';
import { t } from '../i18n/index.ts';

/** A machine being paired: the command to run on it (step 1), then the host key read from it to compare (step 2). */
export interface Pairing { command: string; step: 'command' | 'scan'; scanning: boolean; fingerprint?: string; error?: string }

/** The subfolders of a folder of a machine, or why there are none (the machine is offline, the folder is not one of its roots). */
export interface Subfolders { dirs: string[] | null; error?: string }

interface MachinesState {
  /** whether the server's list came yet: before it, no machine is known, which is not the same as being offline */
  received: boolean;
  machines: Machine[];
  links: Record<string, MachineLinkState>;
  pairing: Record<string, Pairing>;
  subfolders: Record<string, Subfolders>;
}

export const useMachines = create<MachinesState>(() => ({ received: false, machines: [], links: {}, pairing: {}, subfolders: {} }));

/** The list the server sent: a pairing is over once its machine has its host key pinned (or is gone). */
export function hearMachines(machines: Machine[], links: Record<string, MachineLinkState>): void {
  useMachines.setState((state) => ({
    received: true, machines, links,
    pairing: Object.fromEntries(Object.entries(state.pairing).filter(([id]) => machines.some((machine) => machine.id === id && !machine.hostKey))),
  }));
}

/** The command to paste on a machine (after adding it, or asked again). */
export function hearSetup(id: string, command: string): void {
  useMachines.setState((state) => ({ pairing: { ...state.pairing, [id]: { command, step: 'command', scanning: false } } }));
}

/** "I pasted the command": the server is reading the host key. */
export function startScan(id: string): void {
  useMachines.setState((state) => ({ pairing: { ...state.pairing, [id]: { command: state.pairing[id]?.command ?? '', step: 'scan', scanning: true } } }));
}

export function hearHostKey(id: string, fingerprint: string | undefined, error: string | undefined): void {
  useMachines.setState((state) => {
    const current = state.pairing[id] ?? { command: '', step: 'scan' as const, scanning: false };
    return { pairing: { ...state.pairing, [id]: { command: current.command, step: 'scan', scanning: false, ...(fingerprint ? { fingerprint } : {}), ...(error ? { error } : {}) } } };
  });
}

export function backToCommand(id: string): void {
  useMachines.setState((state) => {
    const current = state.pairing[id];
    return current ? { pairing: { ...state.pairing, [id]: { command: current.command, step: 'command', scanning: false } } } : state;
  });
}

export function closePairing(id: string): void {
  useMachines.setState((state) => ({ pairing: Object.fromEntries(Object.entries(state.pairing).filter(([other]) => other !== id)) }));
}

// --- the link of a machine

/** A machine the server has not reported on yet is still being reached. */
export const linkOf = (links: Readonly<Record<string, MachineLinkState>>, id: string): MachineLinkState => links[id] ?? { state: 'connecting' };

/** Whether the machine a session runs on is reachable: a session of this computer (no machine) always is. */
export const machineOnline = (links: Readonly<Record<string, MachineLinkState>>, id: string | undefined): boolean => id === undefined || links[id]?.state === 'online';

/**
 * What a window shows of a session's machine: its name (a neutral one while the machine is not known), and whether it is
 * reachable (taken as such until the server's list came). Null for a session of this computer.
 */
export function useSessionMachine(session: Pick<SessionInfo, 'machine'> | undefined): { name: string; online: boolean } | null {
  const id = session?.machine;
  const received = useMachines((state) => state.received);
  const machines = useMachines((state) => state.machines);
  const links = useMachines((state) => state.links);
  if (!id) return null;
  return { name: machines.find((machine) => machine.id === id)?.name ?? t.machines.session.unknown, online: !received || machineOnline(links, id) };
}

// --- what a remote session does not have

/** The slash commands Open Space does itself that need a feature a remote session lacks. */
const COMMAND_FEATURES: Readonly<Record<string, RemoteFeature>> = { btw: 'aside', diff: 'changes', fork: 'duplicate', secret: 'secrets', resume: 'resume' };

/** Whether a command of Open Space (by its name) is offered in a session of `machine`. */
export const commandAvailable = (machine: string | undefined, name: string): boolean => {
  const feature = COMMAND_FEATURES[name];
  return feature === undefined || remoteHas(machine, feature);
};

// --- the form of a machine

export interface MachineForm { name: string; host: string; port: string; user: string; network: MachineNetwork }
export type MachineProblem =
  | { field: 'name' | 'host' | 'user' | 'port'; problem: 'invalid' }
  | { field: 'host'; problem: 'useTailscale' | 'notLan' | 'notTailscale' };

const isIpLiteral = (host: string) => /^\d{1,3}(?:\.\d{1,3}){3}$/.test(host) || host.includes(':');

/** What is wrong with a machine's form, if anything. A name (not an IP) is resolved and checked by the server: not refused here. */
export function machineProblem(form: MachineForm): MachineProblem | null {
  const host = form.host.trim();
  const port = Number(form.port);
  if (!form.name.trim() || form.name.trim().length > 40) return { field: 'name', problem: 'invalid' };
  if (!MACHINE_HOST.test(host)) return { field: 'host', problem: 'invalid' };
  if (!Number.isInteger(port) || port < 1 || port > 65535) return { field: 'port', problem: 'invalid' };
  if (!MACHINE_USER.test(form.user.trim())) return { field: 'user', problem: 'invalid' };
  if (isIpLiteral(host)) {
    if (form.network === 'lan' && isTailscaleAddress(host)) return { field: 'host', problem: 'useTailscale' };
    if (form.network === 'lan' && !isLanAddress(host)) return { field: 'host', problem: 'notLan' };
    if (form.network === 'tailscale' && !isTailscaleAddress(host)) return { field: 'host', problem: 'notTailscale' };
  }
  return null;
}

/** Whether changing a machine from `before` to `after` asks to confirm its host key again (the server unpins it). */
export const asksNewHostKey = (before: Pick<Machine, 'host' | 'port' | 'network'>, after: Pick<Machine, 'host' | 'port' | 'network'>): boolean =>
  before.host !== after.host || before.port !== after.port || before.network !== after.network;

/** The roots of a machine, one per line as typed: trimmed, absolute, once each. */
export const parseRoots = (text: string): { roots: string[]; invalid: string[] } => {
  const lines = [...new Set(text.split('\n').map((line) => trimSlash(line.trim())).filter(Boolean))];
  return { roots: lines.filter((line) => line.startsWith('/')), invalid: lines.filter((line) => !line.startsWith('/')) };
};

// --- the folders of a machine

const parentOf = (path: string): string => {
  const folder = trimSlash(path);
  const cut = folder.lastIndexOf('/');
  return cut <= 0 ? '/' : folder.slice(0, cut);
};

/** The folders to list for what is typed: the folder itself (its subfolders) and the one around it (its siblings), when inside the roots. */
export function foldersToList(value: string, roots: readonly string[]): string[] {
  const folder = trimSlash(value.trim());
  if (!folder.startsWith('/') || !withinRoots(folder, roots)) return [];
  const parent = parentOf(folder);
  return withinRoots(parent, roots) && parent !== folder ? [folder, parent] : [folder];
}

const subfolderKey = (machine: string, path: string) => `${machine}\n${trimSlash(path)}`;

/** The roots, then the subfolders found for what is typed (its own and its siblings'), once each. */
export function remoteChoices(machine: string, roots: readonly string[], value: string, subfolders: Readonly<Record<string, Subfolders>>): string[] {
  const found = foldersToList(value, roots).flatMap((path) => subfolders[subfolderKey(machine, path)]?.dirs ?? []);
  return [...new Set([...roots.map(trimSlash), ...found])];
}

/** The questions sent and not answered yet, by their id: an answer to another one (or from nobody's question) is dropped. */
const asked = new Map<number, string>();
let lastId = 0;
const REMEMBERED = 50;

export function askSubfolders(send: (message: ClientMessage) => boolean, machine: string, path: string): void {
  const id = ++lastId;
  const target = trimSlash(path);
  asked.set(id, subfolderKey(machine, target));
  asked.delete(id - REMEMBERED);
  send({ t: 'machineDirs', id, machine, path: target });
}

/** The server's answer (the 'machineDirs' message), kept for the folder it was asked for. */
export function hearSubfolders(id: number, machine: string, path: string, dirs: string[] | null, error: string | undefined): void {
  const key = asked.get(id);
  if (key === undefined || key !== subfolderKey(machine, path)) return;
  asked.delete(id);
  useMachines.setState((state) => ({ subfolders: { ...state.subfolders, [key]: { dirs, ...(error ? { error } : {}) } } }));
}
