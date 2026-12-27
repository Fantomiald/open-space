// The machines this computer drives (shared/machines.ts) as the page knows them: their state, what each said of itself,
// and which computer a session, a folder or a file is on. A machine's settings, models and folders are kept apart from
// this computer's, and a folder of a machine never stands for the folder of the same path here.
import type { DeviceScope } from '../../shared/devices.ts';
import { machineOf, namedMachine, type MachineInfo, type MachineKnown } from '../../shared/machines.ts';
import type { ClaudeInfo, ClientMessage, ModelChoice, Preferences, Quota, ServerMessage, SlashCommand, WorkerCli, WorkerDetails, WorkerSignIn } from '../../shared/protocol.ts';

import { formatClock, formatDay } from '../lib/format.ts';

export { machineOf };

/** What one computer offers its sessions: for this one the store itself, for a machine what it said of itself. */
export interface Home {
  models: ModelChoice[];
  commands: SlashCommand[];
  /** by placeOf(machine, folder) */
  folderCommands: Record<string, SlashCommand[]>;
  roots: string[];
  directories: string[];
  browserAvailable: boolean;
  workerStatus: Partial<Record<WorkerCli, WorkerSignIn>>;
  workerDetails: Partial<Record<WorkerCli, WorkerDetails>>;
  /** the agents, by id, and 'browser', that cannot run there for want of Node */
  needsNode: string[];
  claude: ClaudeInfo | null;
  quota: Quota | null;
  preferences: Preferences | null;
}

/** A machine; `home` and `scope` (what it lets this computer do) once it spoke to this page, `heard` once it did on the connection open now. */
export interface Machine extends Omit<MachineInfo, 'address'> { address?: string; home?: Home; scope?: DeviceScope; heard?: number }
export type Machines = Readonly<Record<string, Machine>>;

/** A machine not heard yet offers nothing: never what this computer offers. */
const UNHEARD: Home = {
  models: [], commands: [], folderCommands: {}, roots: [], directories: [], browserAvailable: false, workerStatus: {}, workerDetails: {}, needsNode: [],
  claude: null, quota: null, preferences: null,
};

/** What keeps a session from starting on a machine, null when one can: listed as online, it may not have spoken to this page yet. */
export function startState(machine: Pick<Machine, 'state' | 'heard'>): Exclude<Machine['state'], 'online'> | null {
  if (machine.state !== 'online') return machine.state;
  return machine.heard ? null : 'connecting';
}

/** A folder as the page keys it: its path here, under its machine's id there. */
export const placeOf = (machine: string | null | undefined, cwd: string) => (machine ? `${machine}:${cwd}` : cwd);

/** The sessions of one computer: this one (no machine), or a machine. */
export const onComputer = <T extends { machine?: string }>(sessions: readonly T[], machine?: string): T[] => sessions.filter((session) => session.machine === machine);

/** The folder of the project picked in the header (a placeOf), when it is on that computer; '' for another's. */
export function projectFolder(project: string, machine?: string): string {
  const [, id, path = project] = /^([a-z0-9]{8}):(.*)$/s.exec(project) ?? [];
  return id === machine ? path : '';
}

/** Where a file attached for a session of that computer is sent: through this computer for a machine. */
export function uploadUrl(name: string, machine?: string) {
  const through = machine ? `/machines/${machine}` : '';
  return `${through}/upload?name=${encodeURIComponent(name)}`;
}

/** The computer of a session (or of a machine picked for a new one): the same object until what it offers changes. */
export const homeOf = (state: Home & { machines: Machines }, session?: { machine?: string }): Home =>
  session?.machine ? (state.machines[session.machine]?.home ?? UNHEARD) : state;

/** Where the page gets a file of a session: from this computer, which fetches it from the session's machine. */
export function fileUrl(sessionId: string, path: string) {
  const machine = machineOf(sessionId);
  return machine ? `/machines/${machine}${path}` : path;
}

/**
 * Which connection to a session's computer this is, for what has to be asked again after a cut: 0 for this computer
 * (whose own connection says it), a new number each time a machine speaks, null while it is not reached.
 */
export function reachOf({ connection, machines }: { connection: string; machines: Machines }, machine: string | null | undefined): number | null {
  if (!machine) return 0;
  const found = machines[machine];
  return connection === 'live' && found?.state === 'online' ? (found.heard ?? null) : null;
}

/**
 * What a session's window asks on its own, as it opens, after each of its turns and once its machine is back: what it
 * changed, and its branch when it is isolated (`branch`). Nothing while its machine has not spoken to this page (`reach`
 * null, see reachOf): it would be refused, and said so, on every reload.
 */
export function windowAsks(sessionId: string, { reach, turns, branch }: { reach: number | null; turns: number | undefined; branch: boolean }): ClientMessage[] {
  if (reach === null) return [];
  const changes: ClientMessage[] = turns === undefined ? [] : [{ t: 'changes', sessionId }];
  return branch ? [...changes, { t: 'branch', sessionId, action: 'refresh' }] : changes;
}

/** The machines as just listed, each keeping what it already said of itself. */
export function listed(machines: readonly (Omit<MachineKnown, 'address' | 'sessions'> & { address?: string; sessions?: unknown })[], known: Machines): Record<string, Machine> {
  return Object.fromEntries(machines.map(({ sessions: _sessions, ...machine }) => [machine.id, { home: known[machine.id]?.home, scope: known[machine.id]?.scope, heard: known[machine.id]?.heard, ...machine }]));
}

/** The machines on a new connection to this computer: none has spoken to it yet, so nothing is asked of one. */
export const unheard = (machines: Machines): Record<string, Machine> => Object.fromEntries(Object.entries(machines).map(([id, { heard: _heard, ...machine }]) => [id, machine]));

/** Whether nothing of this machine is shown: its Snowkite does not speak what this one does, or it no longer knows this computer. */
export const isShut = ({ state }: Pick<Machine, 'state'>) => state === 'older' || state === 'newer' || state === 'revoked';

/** Since when a machine out of reach was last there, with the day once that is not today; '' when it never was, null while it is not offline. */
export function awaySince(machine: Pick<Machine, 'state' | 'seenAt'> | undefined, now = Date.now()): string | null {
  if (machine?.state !== 'offline') return null;
  const { seenAt } = machine;
  if (seenAt === undefined) return '';
  return new Date(seenAt).toDateString() === new Date(now).toDateString() ? formatClock(seenAt) : `${formatDay(seenAt)} ${formatClock(seenAt)}`;
}

/** The name of the machine a message is for while that one, or this page's own link to it, cannot take it; null when it may leave. */
export function offlineName(machines: Machines, message: ClientMessage): string | null {
  const id = namedMachine(message);
  const machine = id ? machines[id] : undefined;
  return machine && (machine.state !== 'online' || !machine.heard) ? machine.name : null;
}

/** What a machine says of its own computer, as the changes to its `home`; null for anything else it sends. */
export function saidOfItself(home: Home, machine: string, message: ServerMessage): Partial<Home> | null {
  switch (message.t) {
    case 'commands': return { commands: message.commands };
    case 'folderCommands': return { folderCommands: { ...home.folderCommands, [placeOf(machine, message.cwd)]: message.commands } };
    case 'models': return { models: message.models };
    case 'directories': return { directories: message.directories };
    case 'quota': return { quota: message.quota };
    case 'claude': return { claude: message.claude };
    case 'workerStatus': return { workerStatus: message.workers, ...(message.details ? { workerDetails: message.details } : {}), ...(message.needsNode ? { needsNode: message.needsNode } : {}) };
    case 'preferences': return { preferences: message.preferences, roots: message.roots };
    default: return null;
  }
}
