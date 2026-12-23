// The Claude accounts the sessions can run on. The main one is Claude Code's own sign-in; each added one is signed in
// in a Claude Code config folder of its own (CLAUDE_CONFIG_DIR, which keys its credentials apart, Keychain included),
// whose other entries are links to the main folder's: the settings, plugins, skills, hooks, memory and conversations
// stay the same whatever the account, and a conversation goes on from one account to the other.
import { copyFileSync, existsSync, lstatSync, mkdirSync, readdirSync, readFileSync, renameSync, symlinkSync, unlinkSync, writeFileSync } from 'node:fs';
import { lstat, mkdir, readdir, readFile, rename, rm, unlink, writeFile } from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { apiEnv, isFreeApi, monthOf, parseAccountApi, type AccountApi } from '../shared/api-accounts.ts';
import { colorAccounts, isAccountColor, type AccountColor } from '../shared/account-colors.ts';
import { ACCOUNT_ID, MAIN_ACCOUNT } from '../shared/protocol.ts';
import { asArray, asJson, isJson, type Json } from './json.ts';

/** A month's spending on an account with a key; `uncounted`: the models it misses, for want of a price. */
export interface Spent { month: string; dollars: number; uncounted?: string[] }
export interface StoredAccount { id: string; name: string; api?: AccountApi; spent?: Spent }

/** What an added account's folder keeps of its own: its sign-in (outside the Keychain, on Linux and Windows) and its .claude.json. */
const OWN_ENTRIES = new Set(['.credentials' + '.json', '.claude.json']);
/** A lock Claude Code holds a moment: linked, it outlives the main one's and nothing is saved in the account's folder any more, its renewed sign-in included. */
const isLock = (name: string) => name.endsWith('.lock');
/** What its .claude.json does not take from the main one: who is signed in there. */
const OWN_KEYS = ['oauthAccount', 'primaryApiKey', 'customApiKeyResponses', 'userID'];
/** What its .claude.json follows from the main one at every launch: the user's MCP servers. */
const SHARED_KEYS = ['mcpServers'];
export const MAX_ACCOUNT_NAME = 40;
const MAX_ACCOUNTS = 10;
const MAX_UNCOUNTED = 10;

/** The main Claude Code config folder and its .claude.json, as Claude Code finds them. */
export function mainConfig(env: NodeJS.ProcessEnv, home = os.homedir()) {
  const dir = env.CLAUDE_CONFIG_DIR ? path.resolve(env.CLAUDE_CONFIG_DIR) : path.join(home, '.claude');
  return { dir, globalFile: env.CLAUDE_CONFIG_DIR ? path.join(dir, '.claude.json') : path.join(home, '.claude.json') };
}

/** An id for a new account named `name`: its letters, unique among `taken`. */
export function accountId(name: string, taken: readonly string[]): string {
  const base = name.normalize('NFD').replace(/[̀-ͯ]/g, '').toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-+|-+$/g, '').slice(0, 16) || 'compte';
  for (let n = 1; ; n++) {
    const id = n === 1 ? base : `${base}-${n}`;
    if (!taken.includes(id) && ACCOUNT_ID.test(id)) return id;
  }
}

function parseSpent(raw: unknown): { spent?: Spent } {
  const { month, dollars, uncounted } = asJson(raw);
  if (typeof month !== 'string' || typeof dollars !== 'number' || !Number.isFinite(dollars)) return {};
  const names = [...new Set(asArray(uncounted).filter((name): name is string => typeof name === 'string' && !!name))].slice(0, MAX_UNCOUNTED);
  return { spent: { month, dollars: Math.max(0, dollars), ...(names.length ? { uncounted: names } : {}) } };
}

export function parseAccounts(raw: unknown): StoredAccount[] {
  const seen = new Set<string>();
  return asArray(isJson(raw) ? raw.accounts : raw).flatMap((entry) => {
    const { id, name, api, spent } = asJson(entry);
    if (typeof id !== 'string' || !id || !ACCOUNT_ID.test(id) || seen.has(id) || typeof name !== 'string' || !name.trim()) return [];
    seen.add(id);
    const parsed = api === undefined ? undefined : parseAccountApi(api);
    const kept = parseSpent(spent);
    return [{ id, name: name.trim().slice(0, MAX_ACCOUNT_NAME), ...(parsed && !('error' in parsed) ? { api: parsed, ...kept } : {}) }];
  }).slice(0, MAX_ACCOUNTS);
}

/** An added account's .claude.json from the main one: without who is signed in there, with the shared keys of now. */
export function accountGlobal(main: Json, own: Json | null): Json {
  const base: Json = own ?? Object.fromEntries(Object.entries(main).filter(([key]) => !OWN_KEYS.includes(key)));
  const shared = Object.fromEntries(SHARED_KEYS.filter((key) => main[key] !== undefined).map((key) => [key, main[key]]));
  return { ...base, ...shared };
}

async function readJson(file: string): Promise<Json | null> {
  try {
    const parsed: unknown = JSON.parse(await readFile(file, 'utf8'));
    return isJson(parsed) ? parsed : null;
  } catch {
    return null;
  }
}

function readJsonSync(file: string): Json | null {
  try {
    const parsed: unknown = JSON.parse(readFileSync(file, 'utf8'));
    return isJson(parsed) ? parsed : null;
  } catch {
    return null;
  }
}

const exists = (file: string) => { try { lstatSync(file); return true; } catch { return false; } };

export class Accounts {
  private stored: StoredAccount[] = [];
  private main = '';
  private emails: Record<string, string> = {};
  private colors: Record<string, AccountColor> = {};
  private readonly file: string;
  private readonly folder: string;
  private readonly options: { dataDir: string; env: NodeJS.ProcessEnv; home?: string; keyOf?: (id: string) => string };

  constructor(options: { dataDir: string; env: NodeJS.ProcessEnv; home?: string; keyOf?: (id: string) => string }) {
    this.options = options;
    this.file = path.join(options.dataDir, 'accounts.json');
    this.folder = path.join(options.dataDir, 'accounts');
  }

  async load() {
    const raw = await readJson(this.file);
    this.stored = parseAccounts(raw);
    this.main = isJson(raw) && typeof raw.main === 'string' ? raw.main.trim().slice(0, MAX_ACCOUNT_NAME) : '';
    this.emails = Object.fromEntries(Object.entries(asJson(isJson(raw) ? raw.emails : undefined))
      .filter((entry): entry is [string, string] => typeof entry[1] === 'string' && !!entry[1] && this.has(entry[0])));
    this.colors = Object.fromEntries(Object.entries(asJson(isJson(raw) ? raw.colors : undefined)).filter((entry): entry is [string, AccountColor] => isAccountColor(entry[1])));
    this.giveColors();
  }

  private giveColors() {
    this.colors = colorAccounts([MAIN_ACCOUNT, ...this.stored.filter((account) => !account.api).map((account) => account.id)], this.colors);
  }

  colorOf(id: string): AccountColor | undefined { return this.colors[id]; }

  async setColor(id: string, color: AccountColor) {
    if (!this.colors[id] || this.colors[id] === color) return;
    this.colors = { ...this.colors, [id]: color };
    await this.save();
  }

  pinnedEmail(id: string): string | undefined { return this.emails[id]; }

  async pin(id: string, email: string) {
    if (!email || !this.has(id) || this.emails[id] === email) return;
    this.emails = { ...this.emails, [id]: email };
    await this.save();
  }

  mainName(): string { return this.main; }

  async rename(id: string, name: string) {
    const trimmed = name.trim().slice(0, MAX_ACCOUNT_NAME);
    if (id === MAIN_ACCOUNT) this.main = trimmed;
    else if (trimmed && this.has(id)) this.stored = this.stored.map((account) => (account.id === id ? { ...account, name: trimmed } : account));
    else return;
    await this.save();
  }

  list(): readonly StoredAccount[] { return this.stored; }
  has(id: string): boolean { return id === MAIN_ACCOUNT || this.stored.some((account) => account.id === id); }
  dirOf(id: string): string { return path.join(this.folder, id); }

  /** The variables a process on this account gets: its config folder, made ready (nothing for the main one, or an account gone). */
  env(id: string | undefined): Record<string, string> {
    if (!id || !this.has(id)) return {};
    this.prepare(id);
    const api = this.apiOf(id);
    return { CLAUDE_CONFIG_DIR: this.dirOf(id), ...(api ? apiEnv(api, this.options.keyOf?.(id) ?? '') : {}) };
  }

  apiOf(id: string | undefined): AccountApi | undefined {
    return id ? this.stored.find((account) => account.id === id)?.api : undefined;
  }

  spentOf(id: string, at: number): number {
    const spent = this.stored.find((account) => account.id === id)?.spent;
    return spent?.month === monthOf(at) ? spent.dollars : 0;
  }

  overBudget(id: string | undefined, at: number): boolean {
    const api = this.apiOf(id);
    return !!id && !!api?.budget && this.spentOf(id, at) >= api.budget;
  }

  uncountedOf(id: string, at: number): string[] {
    const spent = this.stored.find((account) => account.id === id)?.spent;
    return spent?.month === monthOf(at) ? spent.uncounted ?? [] : [];
  }

  /** `uncounted`: a model these dollars miss, for want of a price. */
  async spend(id: string, dollars: number, at: number, uncounted?: string) {
    // a local model preset costs nothing, whatever price its name matches
    const api = this.apiOf(id);
    if (!api || isFreeApi(api)) return;
    const added = dollars > 0 ? dollars : 0;
    const names = this.uncountedOf(id, at);
    const named = uncounted && !names.includes(uncounted) && names.length < MAX_UNCOUNTED ? [...names, uncounted] : names;
    if (!added && named === names) return;
    const spent: Spent = { month: monthOf(at), dollars: this.spentOf(id, at) + added, ...(named.length ? { uncounted: named } : {}) };
    this.stored = this.stored.map((account) => (account.id === id ? { ...account, spent } : account));
    await this.save();
  }

  async setApi(id: string, api: AccountApi) {
    if (!this.apiOf(id)) return;
    this.stored = this.stored.map((account) => (account.id === id ? { ...account, api } : account));
    await this.save();
  }

  /** Remembers a new account; signing it in is runAuth with its env. */
  async add(name: string, api?: AccountApi): Promise<StoredAccount> {
    if (this.stored.length >= MAX_ACCOUNTS) throw new Error('too many accounts');
    const account: StoredAccount = { id: accountId(name, this.stored.map((each) => each.id)), name: name.trim().slice(0, MAX_ACCOUNT_NAME), ...(api ? { api } : {}) };
    this.stored = [...this.stored, account];
    this.giveColors();
    await this.save();
    this.prepare(account.id);
    return account;
  }

  /** Forgets an account and removes its folder: its links first (never what they point to), then its own files. */
  async remove(id: string) {
    if (id === MAIN_ACCOUNT || !this.has(id)) return;
    this.stored = this.stored.filter((account) => account.id !== id);
    const { [id]: _gone, ...emails } = this.emails;
    this.emails = emails;
    this.giveColors();
    await this.save();
    const dir = this.dirOf(id);
    if (path.dirname(dir) !== this.folder) return;
    for (const name of await readdir(dir).catch((): string[] => [])) {
      const entry = path.join(dir, name);
      if ((await lstat(entry)).isSymbolicLink()) await unlink(entry);
    }
    await rm(dir, { recursive: true, force: true });
  }

  /**
   * Its folder: a link to each entry of the main folder it has not got (a skill or plugins added since), and its
   * .claude.json with the user's MCP servers of now.
   */
  private prepare(id: string) {
    const dir = this.dirOf(id);
    const main = mainConfig(this.options.env, this.options.home);
    mkdirSync(dir, { recursive: true, mode: 0o700 });
    for (const entry of readdirSync(dir, { withFileTypes: true })) if (isLock(entry.name) && entry.isSymbolicLink()) unlinkSync(path.join(dir, entry.name));
    let names: string[] = [];
    try { names = readdirSync(main.dir); } catch { /* no main folder yet: nothing to link */ }
    for (const name of names) {
      if (OWN_ENTRIES.has(name) || isLock(name)) continue;
      const target = path.join(main.dir, name);
      const link = path.join(dir, name);
      if (exists(link)) continue;
      const isDir = lstatSync(target).isDirectory();
      try {
        symlinkSync(target, link, process.platform === 'win32' ? (isDir ? 'junction' : 'file') : undefined);
      } catch (error) {
        // Windows without the right to make file links: a copy, taken again at the next launch only if missing
        if (isDir) throw error;
        copyFileSync(target, link);
      }
    }
    const globalFile = path.join(dir, '.claude.json');
    const next = accountGlobal(readJsonSync(main.globalFile) ?? {}, existsSync(globalFile) ? readJsonSync(globalFile) : null);
    const text = `${JSON.stringify(next, null, 2)}\n`;
    let current = '';
    try { current = readFileSync(globalFile, 'utf8'); } catch { /* first launch */ }
    if (current === text) return;
    const temporary = `${globalFile}.${process.pid}.tmp`;
    writeFileSync(temporary, text, { mode: 0o600 });
    renameSync(temporary, globalFile);
  }

  private saving: Promise<void> = Promise.resolve();

  private save(): Promise<void> {
    this.saving = this.saving.catch(() => {}).then(() => this.write());
    return this.saving;
  }

  private async write() {
    await mkdir(this.options.dataDir, { recursive: true });
    const temporary = `${this.file}.tmp`;
    await writeFile(temporary, `${JSON.stringify({ main: this.main, accounts: this.stored, emails: this.emails, colors: this.colors }, null, 2)}\n`);
    await rename(temporary, this.file);
  }
}
