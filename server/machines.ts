// The remote machines the user added (shared/machines.ts): OFFICE_DIR/machines.json, and for each one a folder
// OFFICE_DIR/machines/<id>/ (0700) holding the key Open Space reaches it with (made here, used for nothing else) and the
// known_hosts file pinning the host key the user confirmed. Also what a connection needs before it starts: the address
// it goes to (only a LAN address or a peer of the user's tailnet, never the internet), the host key a machine shows,
// OpenSSH's executables and the exact ssh command line (server/machine-link.ts). Never a shell: execFile with arguments.
import { execFile } from 'node:child_process';
import { createHash, randomInt, randomUUID } from 'node:crypto';
import { lookup as dnsLookup } from 'node:dns/promises';
import { existsSync } from 'node:fs';
import { chmod, mkdir, readFile, rename, rm, writeFile } from 'node:fs/promises';
import { isIP } from 'node:net';
import path from 'node:path';
import { addressAllowed, isLanAddress, isTailscaleAddress, MACHINE_HOST, MACHINE_ID, MACHINE_USER, type Machine, type MachineNetwork } from '../shared/machines.ts';
import { isAbsolutePath, isFullPath } from '../shared/paths.ts';
import { st } from './i18n/index.ts';
import { asArray, asJson, asString, isJson } from './json.ts';
import { findTailscale, readTailscaleStatus, tailnetPeers } from './tailscale.ts';

export const MAX_MACHINES = 20;
export const MAX_MACHINE_ROOTS = 50;
const MAX_NAME = 80;
const ID_ALPHABET = 'abcdefghijklmnopqrstuvwxyz0123456789';
const COMMAND_TIMEOUT_MS = 15_000;

// ---------------------------------------------------------------------------------------------------------------------
// Host keys

/** "ssh-ed25519 <base64>": only ed25519, the type the agent's setup asks for and ssh-keyscan is told to fetch. */
const HOST_KEY = /^ssh-ed25519 ([A-Za-z0-9+/]+={0,2})$/;

/** The key's blob when `key` is a well-formed ed25519 public key (its type, then 32 bytes, as SSH encodes them), else null. */
function hostKeyBlob(key: string): Buffer | null {
  const match = HOST_KEY.exec(key);
  if (!match) return null;
  const blob = Buffer.from(match[1], 'base64');
  // string "ssh-ed25519" (4-byte length, 11 bytes), then string key (4-byte length, 32 bytes)
  if (blob.length !== 51 || blob.readUInt32BE(0) !== 11 || blob.toString('latin1', 4, 15) !== 'ssh-ed25519' || blob.readUInt32BE(15) !== 32) return null;
  return blob;
}

export const isHostKey = (key: string) => hostKeyBlob(key) !== null;

/** What `ssh-keygen -lf` shows for a key ("SHA256:…", base64 without padding), for the user to compare; null for a bad key. */
export function fingerprint(key: string): string | null {
  const blob = hostKeyBlob(key);
  return blob ? `SHA256:${createHash('sha256').update(blob).digest('base64').replace(/=+$/, '')}` : null;
}

/** The ed25519 key in what `ssh-keyscan` printed ("<host> ssh-ed25519 AAAA…" lines, "#" comments), else null. */
export function parseKeyscan(output: string): string | null {
  for (const line of output.split(/\r?\n/)) {
    if (!line.trim() || line.startsWith('#')) continue;
    const [, type, data] = line.trim().split(/\s+/);
    const key = `${type} ${data}`;
    if (type === 'ssh-ed25519' && isHostKey(key)) return key;
  }
  return null;
}

// ---------------------------------------------------------------------------------------------------------------------
// The machines file

/** A machine as stored, or null when anything in it is off (an unknown or edited entry is dropped, never half-trusted). */
export function validMachine(value: unknown): Machine | null {
  if (!isJson(value)) return null;
  const { id, name, host, port, user, network, roots, hostKey } = value;
  if (typeof id !== 'string' || !MACHINE_ID.test(id)) return null;
  const fields = validFields({ name, host, port, user, network, roots, hostKey });
  return fields ? { id, ...fields } : null;
}

export type MachineFields = Omit<Machine, 'id'>;

function validFields(value: { [K in keyof MachineFields]: unknown }): MachineFields | null {
  const { name, host, port, user, network, roots, hostKey } = value;
  if (typeof name !== 'string' || !name.trim() || name.length > MAX_NAME || /\p{Cc}/u.test(name)) return null;
  // MACHINE_HOST and MACHINE_USER never start with "-": neither can become an option of ssh (see sshArgs)
  if (typeof host !== 'string' || host.length > 253 || !MACHINE_HOST.test(host)) return null;
  if (typeof user !== 'string' || !MACHINE_USER.test(user)) return null;
  if (typeof port !== 'number' || !Number.isInteger(port) || port < 1 || port > 65535) return null;
  if (network !== 'lan' && network !== 'tailscale') return null;
  if (!Array.isArray(roots) || roots.length > MAX_MACHINE_ROOTS) return null;
  // the machine's own absolute paths: "~" means nothing until it is resolved there, so it is refused
  if (!roots.every((root): root is string => typeof root === 'string' && isFullPath(root) && isAbsolutePath(root))) return null;
  if (hostKey !== undefined && (typeof hostKey !== 'string' || !isHostKey(hostKey))) return null;
  return { name: name.trim(), host: host.toLowerCase(), port, user, network, roots: [...new Set(roots)], ...(hostKey ? { hostKey } : {}) };
}

/** A new random id, [a-z0-9]{12}. */
const newId = () => Array.from({ length: 12 }, () => ID_ALPHABET[randomInt(ID_ALPHABET.length)]).join('');

/** The files of a machine under OFFICE_DIR/machines/<id>/. */
export interface MachinePaths { dir: string; key: string; knownHosts: string }

export const machinePaths = (officeDir: string, id: string): MachinePaths => {
  const dir = path.join(officeDir, 'machines', id);
  return { dir, key: path.join(dir, 'key'), knownHosts: path.join(dir, 'known_hosts') };
};

/** The name ssh looks the pinned key up under (HostKeyAlias), whatever address the machine is reached at. */
export const hostKeyAlias = (id: string) => `os-${id}`;

/** Makes the key pair at `keyFile` (and `${keyFile}.pub`). */
export type KeyMaker = (keyFile: string) => Promise<void>;

/** ssh-keygen, without passphrase: the key lives in a 0700 folder of this account and opens nothing but the agent's gate. */
export const sshKeygen = (keygen: string): KeyMaker => (keyFile) => new Promise((resolve, reject) => {
  execFile(keygen, ['-t', 'ed25519', '-N', '', '-C', 'open-space', '-f', keyFile, '-q'], { timeout: COMMAND_TIMEOUT_MS, windowsHide: true }, (error) => (error ? reject(error) : resolve()));
});

/**
 * The machines, in OFFICE_DIR/machines.json (0600, written whole through a temporary file). `keys` makes a machine's
 * key pair when it is added (by default OpenSSH's ssh-keygen, found when needed).
 */
export class MachineStore {
  private machines: Machine[] = [];
  private officeDir: string;
  private keys: KeyMaker | null;
  private saving: Promise<void> = Promise.resolve();
  /** adds, changes and removals one at a time: two adds at once never pass MAX_MACHINES together */
  private mutations: Promise<unknown> = Promise.resolve();

  constructor(officeDir: string, options: { keys?: KeyMaker } = {}) {
    this.officeDir = officeDir;
    this.keys = options.keys ?? null;
  }

  private get file() { return path.join(this.officeDir, 'machines.json'); }

  paths(id: string): MachinePaths { return machinePaths(this.officeDir, id); }

  private serial<T>(work: () => Promise<T>): Promise<T> {
    const done = this.mutations.catch(() => {}).then(work);
    this.mutations = done;
    return done;
  }

  /** Reads the file; entries that do not validate are dropped. Rewrites each pinned key's known_hosts from it. */
  async load() {
    let stored: unknown = null;
    try { stored = JSON.parse(await readFile(this.file, 'utf8')); } catch { /* none yet, or unreadable: no machines */ }
    const seen = new Set<string>();
    this.machines = asArray(asJson(stored).machines).map(validMachine).filter((machine): machine is Machine => {
      if (!machine || seen.has(machine.id)) return false;
      seen.add(machine.id);
      return true;
    }).slice(0, MAX_MACHINES);
    for (const machine of this.machines) {
      await this.writeKnownHosts(machine);
      await this.repairModes(machine.id);
    }
  }

  /** A folder or key made readable by others since (a copy, a restore) is closed again; Windows has no such modes. */
  private async repairModes(id: string) {
    if (process.platform === 'win32') return;
    const { dir, key, knownHosts } = this.paths(id);
    for (const [file, mode] of [[path.dirname(dir), 0o700], [dir, 0o700], [key, 0o600], [`${key}.pub`, 0o600], [knownHosts, 0o600]] as const) {
      await chmod(file, mode).catch(() => { /* not there */ });
    }
  }

  list(): Machine[] { return this.machines.map((machine) => ({ ...machine, roots: [...machine.roots] })); }

  get(id: string): Machine | null {
    const machine = this.machines.find((each) => each.id === id);
    return machine ? { ...machine, roots: [...machine.roots] } : null;
  }

  /** Adds a machine with its own new key pair; null when the fields do not validate or there are MAX_MACHINES already. */
  add(fields: { [K in keyof MachineFields]: unknown }): Promise<Machine | null> {
    return this.serial(() => this.addNow(fields));
  }

  private async addNow(fields: { [K in keyof MachineFields]: unknown }): Promise<Machine | null> {
    const valid = validFields(fields);
    if (!valid || this.machines.length >= MAX_MACHINES) return null;
    let id = newId();
    while (this.machines.some((machine) => machine.id === id)) id = newId();
    const machine: Machine = { id, ...valid };
    const paths = this.paths(id);
    await mkdir(path.dirname(paths.dir), { recursive: true, mode: 0o700 });
    // not recursive: a folder already there is not ours to put a key in
    await mkdir(paths.dir, { mode: 0o700 });
    try {
      await (this.keys ?? defaultKeys())(paths.key);
      if (!existsSync(paths.key) || !existsSync(`${paths.key}.pub`)) throw new Error('ssh-keygen made no key');
    } catch (error) {
      await rm(paths.dir, { recursive: true, force: true });
      throw error;
    }
    this.machines.push(machine);
    await this.writeKnownHosts(machine);
    await this.save();
    return machine;
  }

  /**
   * Changes a machine's fields; `hostKey: null` unpins its key, a field left undefined stays as it is. A new host, port
   * or network may be another machine: its key is unpinned, to be confirmed again (unless this change pins one itself).
   * Null when it does not validate.
   */
  update(id: string, patch: Partial<{ [K in keyof MachineFields]: unknown }> & { hostKey?: unknown }): Promise<Machine | null> {
    return this.serial(async () => {
      const index = this.machines.findIndex((machine) => machine.id === id);
      if (index < 0) return null;
      const current = this.machines[index];
      const changes: Record<string, unknown> = Object.fromEntries(Object.entries(patch).filter(([, value]) => value !== undefined));
      const merged = { ...current, ...changes };
      const valid = validFields({ ...merged, hostKey: merged.hostKey === null ? undefined : merged.hostKey });
      if (!valid) return null;
      const moved = valid.host !== current.host || valid.port !== current.port || valid.network !== current.network;
      const { hostKey, ...fields } = valid;
      const machine: Machine = { id, ...fields, ...(hostKey && (!moved || typeof changes.hostKey === 'string') ? { hostKey } : {}) };
      this.machines[index] = machine;
      await this.writeKnownHosts(machine);
      await this.save();
      return machine;
    });
  }

  /** Forgets a machine and deletes its folder (its key with it). */
  remove(id: string): Promise<boolean> {
    return this.serial(async () => {
      if (!MACHINE_ID.test(id) || !this.machines.some((machine) => machine.id === id)) return false;
      this.machines = this.machines.filter((machine) => machine.id !== id);
      await this.save();
      await rm(this.paths(id).dir, { recursive: true, force: true });
      return true;
    });
  }

  /** The public key line ("ssh-ed25519 AAAA… open-space") the machine's setup authorizes (agent/setup.ts); null without one. */
  async authorizedKeyOf(id: string): Promise<string | null> {
    if (!this.machines.some((machine) => machine.id === id)) return null;
    try {
      const line = (await readFile(`${this.paths(id).key}.pub`, 'utf8')).trim();
      return /^ssh-ed25519 [A-Za-z0-9+/]+={0,2}(?: [\w.@-]*)?$/.test(line) ? line : null;
    } catch {
      return null;
    }
  }

  private async writeKnownHosts(machine: Machine) {
    const { dir, knownHosts } = this.paths(machine.id);
    if (!machine.hostKey) { await rm(knownHosts, { force: true }); return; }
    await mkdir(dir, { recursive: true, mode: 0o700 });
    await writeFile(knownHosts, `${hostKeyAlias(machine.id)} ${machine.hostKey}\n`, { mode: 0o600 });
  }

  private save(): Promise<void> {
    // one write at a time, each publishing a complete file under a temporary name of its own
    this.saving = this.saving.catch(() => {}).then(async () => {
      await mkdir(this.officeDir, { recursive: true, mode: 0o700 });
      const temporary = `${this.file}.${randomUUID()}.tmp`;
      try {
        await writeFile(temporary, JSON.stringify({ version: 1, machines: this.machines }), { mode: 0o600 });
        await rename(temporary, this.file);
      } catch (error) {
        await rm(temporary, { force: true });
        throw error;
      }
    });
    return this.saving;
  }
}

function defaultKeys(): KeyMaker {
  const tools = findSsh();
  if (!tools) throw new Error(st.machines.noSsh);
  return sshKeygen(tools.keygen);
}

// ---------------------------------------------------------------------------------------------------------------------
// Addresses

export type AddressCheck = { ok: true; ip: string } | { ok: false; reason: string };

export interface AddressDeps {
  /** every address a name resolves to (dns.lookup with `all`) */
  lookup?: (host: string) => Promise<{ address: string; family: number }[]>;
  /** `tailscale status --json`, parsed; null when Tailscale is missing or does not answer */
  tailscaleStatus?: () => Promise<unknown>;
}

const defaultLookup = (host: string) => dnsLookup(host, { all: true, verbatim: true });
const defaultTailscaleStatus = async () => {
  const cli = findTailscale();
  return cli ? readTailscaleStatus(cli) : null;
};

/** Why an address is refused on this network: the other network's when it is one, else not a private one at all. */
function refusal(network: MachineNetwork, address: string): string {
  if (network === 'lan' && isTailscaleAddress(address)) return st.machines.goTailscale(address);
  if (network === 'tailscale' && isLanAddress(address)) return st.machines.goLan(address);
  return st.machines.publicAddress(address);
}

/**
 * Where to connect for a machine, checked before each connection: every address its host resolves to must be one of its
 * network (a name that also resolves to a public address is refused: no guessing which one ssh would use), and on
 * Tailscale they must all be those of one online peer of the user's tailnet. The IPv4 address when there is one.
 */
export async function resolveMachineAddress(machine: Pick<Machine, 'host' | 'network'>, deps: AddressDeps = {}): Promise<AddressCheck> {
  const { host, network } = machine;
  const status = network === 'tailscale' ? await (deps.tailscaleStatus ?? defaultTailscaleStatus)() : null;
  if (network === 'tailscale' && !status) return { ok: false, reason: st.machines.noTailscale };
  const peers = tailnetPeers(status);
  // a peer's MagicDNS name: its addresses are Tailscale's own word, no DNS needed
  const named = isIP(host) ? undefined : peers.find((peer) => peer.dnsName === host.replace(/\.$/, '').toLowerCase());
  let addresses: string[];
  if (isIP(host)) addresses = [host];
  else if (named) addresses = named.ips;
  else {
    try { addresses = [...new Set((await (deps.lookup ?? defaultLookup)(host)).map((entry) => entry.address))]; } catch { addresses = []; }
    if (!addresses.length) return { ok: false, reason: st.machines.cannotResolve(host) };
  }
  const refused = addresses.find((address) => !addressAllowed(network, address));
  if (refused) return { ok: false, reason: refusal(network, refused) };
  if (network === 'tailscale') {
    // the one peer that owns every address, whatever the user typed (a MagicDNS name, its short form, an IP)
    const peer = peers.find((each) => addresses.length > 0 && addresses.every((address) => each.ips.includes(address)));
    if (!peer) return { ok: false, reason: st.machines.notPeer(host) };
    if (!peer.online) return { ok: false, reason: st.machines.peerOffline(host) };
  }
  return { ok: true, ip: addresses.find((address) => isIP(address) === 4) ?? addresses[0] };
}

// ---------------------------------------------------------------------------------------------------------------------
// OpenSSH

export interface SshTools { ssh: string; keygen: string; keyscan: string }

/** OpenSSH's ssh, ssh-keygen and ssh-keyscan from PATH (absolute entries only), or Windows' own; null when one is missing. */
export function findSsh(env: NodeJS.ProcessEnv = process.env, platform: NodeJS.Platform = process.platform, exists: (file: string) => boolean = existsSync): SshTools | null {
  const windows = platform === 'win32';
  const join = windows ? path.win32.join : path.posix.join;
  const isAbsolute = windows ? path.win32.isAbsolute : path.posix.isAbsolute;
  const folders = (env.PATH ?? env.Path ?? '').split(windows ? ';' : ':').filter((folder) => folder && isAbsolute(folder));
  if (windows) folders.push(join(env.SystemRoot || 'C:\\Windows', 'System32', 'OpenSSH'));
  const find = (name: string) => {
    for (const folder of folders) {
      const file = join(folder, windows ? `${name}.exe` : name);
      if (exists(file)) return file;
    }
    return null;
  };
  const ssh = find('ssh');
  const keygen = find('ssh-keygen');
  const keyscan = find('ssh-keyscan');
  return ssh && keygen && keyscan ? { ssh, keygen, keyscan } : null;
}

/** The ed25519 host key a machine shows at `ip`:`port` (resolved and checked first), for the user to confirm its fingerprint. */
export function scanHostKey(keyscan: string, ip: string, port: number): Promise<string> {
  if (!isIP(ip) || !Number.isInteger(port) || port < 1 || port > 65535) return Promise.reject(new Error(st.machines.noHostKey));
  return new Promise((resolve, reject) => {
    execFile(keyscan, ['-T', '5', '-t', 'ed25519', '-p', String(port), ip], { timeout: COMMAND_TIMEOUT_MS, windowsHide: true }, (_error, stdout) => {
      const key = parseKeyscan(asString(stdout));
      if (key) resolve(key);
      else reject(new Error(st.machines.noHostKey));
    });
  });
}

/** What the agent's gate on the machine runs, read from SSH_ORIGINAL_COMMAND (its key is restricted to that gate). */
export type MachineCommand = 'info' | 'install' | 'attach';
const COMMANDS: readonly MachineCommand[] = ['info', 'install', 'attach'];

/**
 * The ssh command line for a machine: its own key only, no config file of the user's (-F none), the pinned host key only
 * (its own known_hosts, looked up under HostKeyAlias whatever the address), never a prompt, no forwarding of any kind.
 * ssh has no `--` before the destination, so every value is checked here: the user and the IP can never start with "-".
 */
export function sshArgs(machine: Pick<Machine, 'id' | 'user' | 'port'>, ip: string, paths: Pick<MachinePaths, 'key' | 'knownHosts'>, command: MachineCommand): string[] {
  if (!MACHINE_ID.test(machine.id) || !MACHINE_USER.test(machine.user) || !isIP(ip) || !COMMANDS.includes(command)) throw new Error('refused ssh arguments');
  if (!Number.isInteger(machine.port) || machine.port < 1 || machine.port > 65535) throw new Error('refused ssh arguments');
  if (![paths.key, paths.knownHosts].every((file) => path.isAbsolute(file) && !file.includes('"') && !file.includes('${'))) throw new Error('refused ssh arguments');
  // given as options (-i checks its path before expanding it): quoted, ssh splitting a value at its spaces, and with its % doubled, ssh expanding %-tokens in both
  const [key, knownHosts] = [paths.key, paths.knownHosts].map((file) => `"${file.replaceAll('%', '%%')}"`);
  const options = {
    IdentityFile: key, IdentitiesOnly: 'yes', BatchMode: 'yes', StrictHostKeyChecking: 'yes',
    UserKnownHostsFile: knownHosts, GlobalKnownHostsFile: knownHosts, HostKeyAlias: hostKeyAlias(machine.id), UpdateHostKeys: 'no',
    ServerAliveInterval: '15', ServerAliveCountMax: '3', ConnectTimeout: '10',
    ClearAllForwardings: 'yes', ForwardAgent: 'no', ForwardX11: 'no', PermitLocalCommand: 'no', RequestTTY: 'no',
  };
  return [
    '-T', '-F', 'none',
    ...Object.entries(options).flatMap(([name, value]) => ['-o', `${name}=${value}`]),
    '-p', String(machine.port), '-l', machine.user, ip, command,
  ];
}

/** The first meaningful line of an ssh failure (what ssh or the machine said), bounded: it is shown as a reason. */
export function sshFailure(stderr: string): string {
  const lines = stderr.split(/\r?\n/).map((line) => line.trim()).filter(Boolean);
  return (lines.at(-1) ?? '').replace(/\p{Cc}/gu, '').slice(0, 300);
}
