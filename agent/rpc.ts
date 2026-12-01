// What the hub asks about the machine (RpcCalls), and what it is (MachineFacts). Paths are the machine's own; folders
// are compared on real paths, so a symlink inside a root never leads out of it.
import { execFile } from 'node:child_process';
import { existsSync, readFileSync } from 'node:fs';
import { readdir, readFile, realpath, stat } from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { AGENT_PROTOCOL, type MachineFacts, MAX_REMOTE_FILE_BYTES, MAX_TRUST_FILE_BYTES, type RpcMethod, type TrustFiles } from '../shared/agent-protocol.ts';
import { expandHomePath } from '../shared/paths.ts';
import { buildClaudeEnvironment } from '../server/environment.ts';
import { agentVersion } from './version.ts';

/** How `claude` is run: its executable, and what comes before the session's own arguments (a script, in tests). */
export interface ClaudeCommand { command: string; args: string[] }

const MAX_LISTED_DIRS = 500;
const CLAUDE_TIMEOUT_MS = 15_000;

/** The folder holding agent/, shared/ and server/: the repository, or ~/.open-space-agent on a machine. */
export const codeRoot = path.resolve(import.meta.dirname, '..');

/** The version of the agent's files as they are on disk now. */
export const diskVersion = () => agentVersion((file) => readFileSync(path.join(codeRoot, file), 'utf8'));

function run(claude: ClaudeCommand, args: string[]): Promise<string> {
  return new Promise((resolve) => {
    execFile(claude.command, [...claude.args, ...args], { env: buildClaudeEnvironment(process.env), timeout: CLAUDE_TIMEOUT_MS, windowsHide: true }, (_error, stdout) => resolve(stdout ?? ''));
  });
}

/** The `claude` of the machine: CLAUDE_BIN, then PATH, then where its installers put it (ssh gives a short PATH). */
export function findClaude(env: NodeJS.ProcessEnv = process.env, home = os.homedir()): ClaudeCommand | null {
  const name = process.platform === 'win32' ? 'claude.exe' : 'claude';
  const folders = [...(env.PATH ?? '').split(path.delimiter), path.join(home, '.local', 'bin'), path.join(home, '.claude', 'local'), '/usr/local/bin', '/opt/homebrew/bin'];
  const candidates = [env.CLAUDE_BIN, ...folders.filter((folder) => path.isAbsolute(folder)).map((folder) => path.join(folder, name))];
  const found = candidates.find((candidate) => !!candidate && path.isAbsolute(candidate) && existsSync(candidate));
  return found ? { command: found, args: [] } : null;
}

/** What `claude --version` says ("2.1.305"), or null when it does not answer. */
export async function claudeVersion(claude: ClaudeCommand): Promise<string | null> {
  return (await run(claude, ['--version'])).trim().split(/\s+/)[0] || null;
}

export async function machineFacts(claude: ClaudeCommand | null, version: string, relayPort: number): Promise<MachineFacts> {
  const claudeAt = claude ? await claudeVersion(claude) : null;
  return {
    protocol: AGENT_PROTOCOL,
    agentVersion: version,
    node: process.version,
    platform: process.platform,
    arch: process.arch,
    home: os.homedir(),
    claude: claude && claudeAt ? { path: claude.command, version: claudeAt } : null,
    relayPort,
  };
}

const isWithin = (parent: string, child: string) => {
  const relative = path.relative(parent, child);
  return relative === '' || (relative !== '..' && !relative.startsWith(`..${path.sep}`) && !path.isAbsolute(relative));
};

const asString = (value: unknown, name: string) => {
  if (typeof value !== 'string' || !value || value.includes('\0')) throw new Error(`${name} is missing`);
  return value;
};

const asStrings = (value: unknown, name: string) => {
  if (!Array.isArray(value)) throw new Error(`${name} is missing`);
  return value.map((item) => asString(item, name));
};

async function resolveDir(params: Record<string, unknown>): Promise<string | null> {
  const expanded = expandHomePath(asString(params.path, 'path'), os.homedir());
  const roots = asStrings(params.roots, 'roots');
  if (!path.isAbsolute(expanded)) return null;
  let real: string;
  try {
    real = await realpath(expanded);
    if (!(await stat(real)).isDirectory()) return null;
  } catch {
    return null;
  }
  for (const root of roots) {
    try {
      if (isWithin(await realpath(expandHomePath(root, os.homedir())), real)) return real;
    } catch { /* a root that is gone */ }
  }
  return null;
}

async function listDirs(params: Record<string, unknown>): Promise<string[]> {
  const folder = await resolveDir(params);
  if (!folder) throw new Error('not a folder of the roots');
  const entries = await readdir(folder, { withFileTypes: true });
  return entries.filter((entry) => entry.isDirectory() && !entry.name.startsWith('.')).map((entry) => entry.name).sort().slice(0, MAX_LISTED_DIRS);
}

async function readSmall(file: string): Promise<string | null> {
  try {
    const info = await stat(file);
    return info.isFile() && info.size <= MAX_TRUST_FILE_BYTES ? await readFile(file, 'utf8') : null;
  } catch {
    return null;
  }
}

async function trustFiles(params: Record<string, unknown>): Promise<TrustFiles> {
  const cwd = asString(params.cwd, 'cwd');
  if (!path.isAbsolute(cwd)) throw new Error('cwd is not absolute');
  const [settings, localSettings, mcp, config] = await Promise.all([
    readSmall(path.join(cwd, '.claude', 'settings.json')),
    readSmall(path.join(cwd, '.claude', 'settings.local.json')),
    readSmall(path.join(cwd, '.mcp.json')),
    readFile(path.join(os.homedir(), '.claude.json'), 'utf8').then((text) => JSON.parse(text) as unknown).catch(() => null),
  ]);
  const projects = (config as { projects?: Record<string, { hasTrustDialogAccepted?: unknown }> } | null)?.projects;
  return {
    settings,
    localSettings,
    mcp,
    instructions: existsSync(path.join(cwd, 'CLAUDE.md')) || existsSync(path.join(cwd, '.claude', 'CLAUDE.md')),
    trustedInClaudeCode: projects?.[cwd]?.hasTrustDialogAccepted === true,
  };
}

async function readRemoteFile(params: Record<string, unknown>) {
  const file = asString(params.path, 'path');
  if (!path.isAbsolute(file)) throw new Error('path is not absolute');
  const info = await stat(file);
  if (!info.isFile()) throw new Error('not a file');
  if (info.size > MAX_REMOTE_FILE_BYTES) throw new Error('file too large');
  const data = await readFile(file);
  return { data: data.toString('base64'), size: data.length };
}

async function claudeAccount(claude: ClaudeCommand | null): Promise<unknown> {
  if (!claude) return null;
  // signed out, it prints the same JSON with exit code 1
  try { return JSON.parse(await run(claude, ['auth', 'status', '--json'])); } catch { return null; }
}

/** Answers one call; throws with a short message when it cannot. */
export function callRpc(method: RpcMethod, params: unknown, claude: () => ClaudeCommand | null): Promise<unknown> {
  const given = (params && typeof params === 'object' ? params : {}) as Record<string, unknown>;
  switch (method) {
    case 'resolveDir': return resolveDir(given);
    case 'listDirs': return listDirs(given);
    case 'trustFiles': return trustFiles(given);
    case 'readFile': return readRemoteFile(given);
    case 'claudeAccount': return claudeAccount(claude());
    default: return Promise.reject(new Error(`unknown method ${String(method)}`));
  }
}
