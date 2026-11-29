// The remote machines as Open Space runs them (Réglages › Machines): the store (server/machines.ts), one link per paired
// machine (server/machine-link.ts), and what the page asks of them: add one, change it, the command to paste on it, read
// its host key and pin it once the user compared its fingerprint, remove it, list its folders. index.ts wires it; the
// sessions on a machine reach its link through MachineAccess (server/sessions.ts).
import { setupCommand } from '../agent/setup.ts';
import type { DaemonSession } from '../shared/agent-protocol.ts';
import type { Machine, MachineLinkState } from '../shared/machines.ts';
import type { ClientMessage, ServerMessage } from '../shared/protocol.ts';
import { st } from './i18n/index.ts';
import type { MachineLink } from './machine-link.ts';
import { fingerprint, type MachineStore } from './machines.ts';

export interface MachineHubDeps {
  store: MachineStore;
  /** a link to a paired machine (ssh, the agent's files, this bridge's port and policy); null when OpenSSH is missing */
  makeLink: (machine: Machine) => MachineLink | null;
  /** the host key the machine shows now (its address checked first: resolveMachineAddress, then scanHostKey) */
  scan: (machine: Machine) => Promise<string>;
  /** the sessions on a machine, closed ones too until they are forgotten, and whether each has a process */
  sessionsOn: (id: string) => { alive: boolean }[];
  /** a machine's daemon said welcome: its sessions get their processes back (SessionManager.machineWelcome) */
  onWelcome: (id: string, sessions: DaemonSession[]) => void;
  /** a machine's roots were changed (SessionManager.machineRootsChanged) */
  onRoots?: (id: string) => void;
  broadcast: (message: ServerMessage) => void;
}

type MachineChanges = Extract<ClientMessage, { t: 'machineUpdate' }>['changes'];

/** What changes how a machine is reached: its link is made again (and its key read again for host, port and network, see MachineStore.update). */
const reachedBy = (machine: Machine) => JSON.stringify([machine.host, machine.port, machine.user, machine.network, machine.hostKey ?? null]);

export class MachineHub {
  private deps: MachineHubDeps;
  private links = new Map<string, MachineLink>();
  /** the host key read for each machine being paired: the only one machinePin may pin, never one from the page */
  private scanned = new Map<string, string>();
  private stopped = false;

  constructor(deps: MachineHubDeps) {
    this.deps = deps;
  }

  /** Connects to every paired machine. */
  start() {
    this.stopped = false;
    for (const machine of this.deps.store.list()) this.connect(machine);
  }

  /** Ends every link: the machines' sessions go on under their daemons. */
  stop() {
    this.stopped = true;
    for (const link of this.links.values()) link.stop();
    this.links.clear();
  }

  machine(id: string): Machine | null { return this.deps.store.get(id); }

  link(id: string): MachineLink | null { return this.links.get(id) ?? null; }

  /** The machines and how each one's link is doing, for the page. */
  message(): ServerMessage {
    const links: Record<string, MachineLinkState> = {};
    for (const machine of this.deps.store.list()) {
      links[machine.id] = this.links.get(machine.id)?.state ?? (machine.hostKey ? { state: 'offline', reason: st.machines.noSsh } : { state: 'unpaired' });
    }
    return { t: 'machines', machines: this.deps.store.list(), links };
  }

  private publish() { this.deps.broadcast(this.message()); }

  /** The link of a machine, made again: none until its host key is pinned. */
  private connect(machine: Machine) {
    this.links.get(machine.id)?.stop();
    this.links.delete(machine.id);
    if (!machine.hostKey || this.stopped) return;
    const link = this.deps.makeLink(machine);
    if (!link) return;
    this.links.set(machine.id, link);
    link.onState(() => { if (this.links.get(machine.id) === link) this.publish(); });
    link.onWelcome((sessions) => { if (this.links.get(machine.id) === link) this.deps.onWelcome(machine.id, sessions); });
    link.start();
  }

  /** The command to paste on a machine: its setup, authorizing Open Space's key for it on the agent's gate only. */
  async setup(id: string): Promise<string> {
    const key = await this.deps.store.authorizedKeyOf(id);
    if (!key) throw new Error(this.deps.store.get(id) ? st.machines.noKey : st.machines.unknown);
    return setupCommand(key);
  }

  /** A new machine (its own key made with it): the command to paste on it. */
  async add(fields: Extract<ClientMessage, { t: 'machineAdd' }>['machine']): Promise<{ id: string; command: string }> {
    const machine = await this.deps.store.add({ ...fields, roots: fields.roots ?? [] });
    if (!machine) throw new Error(st.machines.invalid);
    this.publish();
    return { id: machine.id, command: await this.setup(machine.id) };
  }

  /**
   * Changes a machine. Another way to reach it (host, port, user, network) makes its link again: refused while sessions
   * run there, their processes follow the link they started on.
   */
  async update(id: string, changes: MachineChanges) {
    const before = this.deps.store.get(id);
    if (!before) throw new Error(st.machines.unknown);
    const moves = (['host', 'port', 'user', 'network'] as const).some((field) => changes[field] !== undefined && changes[field] !== before[field]);
    if (moves && this.deps.sessionsOn(id).some((session) => session.alive)) throw new Error(st.machines.sessionsRunning);
    const machine = await this.deps.store.update(id, changes);
    if (!machine) throw new Error(st.machines.invalid);
    if (reachedBy(machine) !== reachedBy(before)) {
      this.scanned.delete(id);
      this.connect(machine);
    }
    if (JSON.stringify(machine.roots) !== JSON.stringify(before.roots)) this.deps.onRoots?.(id);
    this.publish();
  }

  /** Reads the host key the machine shows, kept here for machinePin: what the user compares is its fingerprint. */
  async scan(id: string): Promise<{ fingerprint: string } | { error: string }> {
    const machine = this.deps.store.get(id);
    if (!machine) return { error: st.machines.unknown };
    try {
      const key = await this.deps.scan(machine);
      const shown = fingerprint(key);
      if (!shown) throw new Error(st.machines.noHostKey);
      this.scanned.set(id, key);
      return { fingerprint: shown };
    } catch (error) {
      this.scanned.delete(id);
      return { error: error instanceof Error ? error.message : String(error) };
    }
  }

  /** Pins the key read by scan once the user said its fingerprint is the one the machine printed; then connects. */
  async pin(id: string, shown: string) {
    const key = this.scanned.get(id);
    if (!key) throw new Error(st.machines.notScanned);
    if (fingerprint(key) !== shown) throw new Error(st.machines.fingerprintChanged);
    const machine = await this.deps.store.update(id, { hostKey: key });
    if (!machine) throw new Error(st.machines.unknown);
    this.scanned.delete(id);
    this.connect(machine);
    this.publish();
  }

  /** Removes a machine and its key; refused while a session is on it (closed ones too: they would resume there). */
  async remove(id: string) {
    const sessions = this.deps.sessionsOn(id).length;
    if (sessions) throw new Error(st.machines.hasSessions(sessions));
    this.links.get(id)?.stop();
    this.links.delete(id);
    this.scanned.delete(id);
    await this.deps.store.remove(id);
    this.publish();
  }

  /** The subfolders of a folder of the machine, inside its roots (the machine resolves it); null and why when it cannot say. */
  async dirs(id: string, folder: string): Promise<{ dirs: string[] | null; error?: string }> {
    const machine = this.deps.store.get(id);
    const link = this.links.get(id);
    if (!machine) return { dirs: null, error: st.machines.unknown };
    if (!link) return { dirs: null, error: st.machines.offline };
    try {
      return { dirs: await link.rpc('listDirs', { path: folder, roots: machine.roots }) };
    } catch (error) {
      return { dirs: null, error: error instanceof Error ? error.message : String(error) };
    }
  }
}
