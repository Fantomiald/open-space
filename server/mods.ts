// The user's mods (shared/mods.ts): one folder each under OFFICE_DIR/mods, written by sessions that run there. This
// lists them, makes the folder of a new one, watches their files, and remembers when the user last saw each one's data
// (OFFICE_DIR/mods-seen.json). The variables the user gives a mod in its settings are kept apart from its folder, which its
// session reads (in the vault, else OFFICE_DIR/mods-env.json: see `keys`), and go only to its page when it asks. The folder's CLAUDE.md, the rules a session writing a mod reads, is Open Space's own
// (the kit's GUIDE.md): written again whenever it differs.
import { createHash, createHmac } from 'node:crypto';
import { existsSync, mkdirSync, readdirSync, readFileSync, realpathSync, renameSync, rmSync, statSync, watch, writeFileSync, type FSWatcher } from 'node:fs';
import { readFile, writeFile } from 'node:fs/promises';
import type { Stats } from 'node:fs';
import path from 'node:path';
import type { Language } from '../shared/i18n.ts';
import { hasNewData, isLogoFile, isModId, MAX_MOD_NAME, MOD_DATA_FOLDER, modIdFor, readCatalogMod, readManifest, toolOfMod, type CatalogMod, type ModInfo, type ModMaking, type ModSettings } from '../shared/mods.ts';
import { isLogoPicture } from '../shared/tool-logos.ts';
import { asJson } from './json.ts';
import { SHIPPED_PAGES } from './mod-shipped-pages.ts';
import { resolveInside } from './paths.ts';
import { pruneShelf, type KeyShelf } from './vault.ts';
import { moveToTrash } from './trash.ts';

/** The folder the mods live in; sessions may run in it, beside the user's own folders. */
export const modsFolder = (dataDir: string) => path.join(dataDir, 'mods');
/** What lets a mod's page in, without a cookie: part of its address. */
export const modKey = (secret: string, id: string) => createHmac('sha256', secret).update(`mod:${id}`).digest('hex').slice(0, 32);
/** Where a mod's page is served: under a name of its own, so with an origin of its own (see server/http.ts) */
export const modUrl = (secret: string, id: string, port: number) => `http://${id}.localhost:${port}/mods/${modKey(secret, id)}/${id}/`;

const GUIDE = 'GUIDE.md';
/** in each mod's folder: the address its page is served at, for its session to test it (never served: it starts with a dot) */
const ADDRESS = '.address';
/** in each mod's folder: what its page saved (the kit's OpenSpace.store), one JSON file per name. Hidden, so a save neither reloads the page nor marks new data */
const STORE = '.store';
const MAX_STORE_NAMES = 100;
/** the saves of a burst (a page saving at each key typed) go to disk once */
const STORE_FLUSH_MS = 400;
const STARTER = 'starter.html';
const MAKING = '.making.json';
/** a burst of writes (a session saving several files) is one change */
const SETTLE_MS = 250;
/** how deep and how many files are read to tell when a mod last changed */
const MAX_DEPTH = 4;
const MAX_FILES = 400;
const LOGO_FILE = 'logo.png';
const PICTURE_START = 'data:image/png;base64,';
const isShown = (name: string) => !name.startsWith('.') && name !== 'node_modules';

/** The latest change time (ms) among the files under `folder`, null when it holds none. */
function changedAt(folder: string): number | null {
  let latest: number | null = null, seen = 0;
  const walk = (directory: string, depth: number) => {
    let names: string[];
    try { names = readdirSync(directory).filter(isShown); } catch { return; }
    for (const name of names) {
      if (++seen > MAX_FILES) return;
      let info: Stats;
      try { info = statSync(path.join(directory, name)); } catch { continue; }
      if (info.isDirectory()) { if (depth < MAX_DEPTH) walk(path.join(directory, name), depth + 1); }
      else if (latest === null || info.mtimeMs > latest) latest = info.mtimeMs;
    }
  };
  walk(folder, 0);
  return latest === null ? null : Math.round(latest);
}

function logoIn(folder: string, logo: string | null): string | null {
  if (!isLogoFile(logo)) return logo;
  const file = resolveInside(folder, logo);
  if (!file) return null;
  try {
    const picture = `${PICTURE_START}${readFileSync(file).toString('base64')}`;
    return isLogoPicture(picture) ? picture : null;
  } catch { return null; }
}

/** how often the mods in the Trash are looked for: put back, or the Trash emptied */
const TRASH_CHECK_MS = 60_000;

export interface ModsOptions {
  /** OFFICE_DIR/mods */
  folder: string;
  /** where the kit ships (GUIDE.md, starter.html, served under /mod-kit/) */
  kitDir: string;
  /** where the mods Open Space ships are (one folder each: mod.json, index.html); none without it */
  catalogDir?: string;
  /** OFFICE_DIR/mods-seen.json */
  seenFile: string;
  /** the variables given to each mod, by mod id: in the vault (server/vault.ts), else OFFICE_DIR/mods-env.json (server/key-file.ts) */
  keys: KeyShelf;
  /** the connection of the Tools page the user gave a mod (server/connections.ts) */
  uses?: (id: string) => string | null;
  /** OFFICE_DIR/mods-trashed.json:the mods put in the Trash, whose variables stay until the Trash is emptied */
  trashFile: string;
  /** the Trash folder, given by the tests */
  trash?: string;
  secret: string;
  /** the port the mods' pages are served on (config.modsPort) */
  port: number;
  onChange: (mods: ModInfo[]) => void;
  log: (message: string, error?: unknown) => void;
}

/** Copies a folder file by file: `cpSync` cannot read the installed app's archive (app.asar), where the catalogue is. */
function copyFolder(from: string, to: string, takes: (name: string) => boolean = () => true) {
  mkdirSync(to, { recursive: true });
  for (const entry of readdirSync(from, { withFileTypes: true })) {
    if (!takes(entry.name)) continue;
    const source = path.join(from, entry.name), target = path.join(to, entry.name);
    if (entry.isDirectory()) copyFolder(source, target);
    else if (entry.isFile()) writeFileSync(target, readFileSync(source));
  }
}

const isPreview = (name: string) => /^preview\.\w+\.webp$/.test(name);
const isPageFile = (name: string) => isShown(name) && ![MOD_DATA_FOLDER, LOGO_FILE, 'mod.json'].includes(name) && !isPreview(name);

export function pagePrint(folder: string): string {
  const hash = createHash('sha256');
  const add = (directory: string, within: string, names: string[]) => {
    for (const name of names.sort()) {
      const file = path.join(directory, name), relative = `${within}${name}`;
      if (statSync(file).isDirectory()) add(file, `${relative}/`, readdirSync(file).filter(isShown));
      else hash.update(`${relative}\0`).update(createHash('sha256').update(readFileSync(file)).digest());
    }
  };
  add(folder, '', readdirSync(folder).filter(isPageFile));
  return hash.digest('hex').slice(0, 16);
}

export class Mods {
  private options: ModsOptions;
  private seen: Record<string, number> = {};
  private watcher: FSWatcher | null = null;
  private settling: NodeJS.Timeout | null = null;
  private last = '';
  /** the values saved and not written yet, by mod then name */
  private unwritten = new Map<string, Map<string, unknown>>();
  private flushing: NodeJS.Timeout | null = null;
  /** the mods in the Trash: their name, and where their folder went */
  private trashed: Record<string, { name: string; path: string }> = {};
  private trashCheck: NodeJS.Timeout | null = null;

  constructor(options: ModsOptions) {
    this.options = options;
  }

  /** Makes the folder, writes the guide, reads what was seen, and starts watching. */
  async prepare() {
    const { folder, kitDir, seenFile, log } = this.options;
    mkdirSync(folder, { recursive: true, mode: 0o700 });
    try {
      const guide = readFileSync(path.join(kitDir, GUIDE), 'utf8');
      const target = path.join(folder, 'CLAUDE.md');
      if (!existsSync(target) || readFileSync(target, 'utf8') !== guide) writeFileSync(target, guide);
    } catch (error) { log('cannot write the mods guide', error); }
    try {
      const raw = asJson(JSON.parse(await readFile(seenFile, 'utf8')));
      for (const [id, at] of Object.entries(raw)) if (isModId(id) && typeof at === 'number') this.seen[id] = at;
    } catch { /* nothing seen yet */ }
    try {
      const raw = asJson(JSON.parse(await readFile(this.options.trashFile, 'utf8')));
      for (const [id, entry] of Object.entries(raw)) {
        const { name, path: where } = asJson(entry);
        if (isModId(id) && typeof name === 'string' && typeof where === 'string') this.trashed[id] = { name, path: where };
      }
    } catch { /* none in the Trash */ }
    const mods = this.list();
    for (const mod of mods) this.writeAddress(mod);
    this.last = JSON.stringify(mods);
    this.forgetGone(mods);
    this.trashCheck = setInterval(() => this.checkTrash(), TRASH_CHECK_MS);
    this.trashCheck.unref();
    try {
      this.watcher = watch(folder, { recursive: true }, () => {
        if (this.settling) clearTimeout(this.settling);
        this.settling = setTimeout(() => this.announce(), SETTLE_MS);
      });
      this.watcher.on('error', (error) => log('the mods folder is not watched any more', error));
    } catch (error) { log('cannot watch the mods folder', error); }
  }

  stop() {
    this.watcher?.close();
    if (this.trashCheck) clearInterval(this.trashCheck);
    if (this.settling) clearTimeout(this.settling);
    this.flushStore();
  }

  /** What a mod's page saved under `name`, null when nothing. */
  async stored(id: string, name: string): Promise<unknown> {
    const waiting = this.unwritten.get(id);
    if (waiting?.has(name)) return waiting.get(name);
    const own = this.folderOf(id);
    if (!own) return null;
    try { return JSON.parse(await readFile(path.join(own, STORE, `${name}.json`), 'utf8')); } catch { return null; }
  }

  /** The names a mod's page saved something under. */
  storedNames(id: string): string[] {
    const own = this.folderOf(id);
    let names: string[] = [];
    try { names = own ? readdirSync(path.join(own, STORE)).filter((name) => name.endsWith('.json')).map((name) => name.slice(0, -'.json'.length)) : []; } catch { /* none yet */ }
    return [...new Set([...names, ...(this.unwritten.get(id)?.keys() ?? [])])].sort();
  }

  /** Keeps what a mod's page saved, written a little later; false when the mod is gone or has too many names already. */
  store(id: string, name: string, value: unknown): boolean {
    const own = this.folderOf(id);
    if (!own || !existsSync(path.join(own, 'mod.json'))) return false;
    const waiting = this.unwritten.get(id) ?? new Map<string, unknown>();
    if (!waiting.has(name) && !existsSync(path.join(own, STORE, `${name}.json`))) {
      let names: string[] = [];
      try { names = readdirSync(path.join(own, STORE)); } catch { /* none yet */ }
      if (names.length + waiting.size >= MAX_STORE_NAMES) return false;
    }
    waiting.set(name, value);
    this.unwritten.set(id, waiting);
    this.flushing ??= setTimeout(() => this.flushStore(), STORE_FLUSH_MS);
    return true;
  }

  /** Writes the values waiting, each whole or not at all (a temporary file renamed). */
  private flushStore() {
    if (this.flushing) clearTimeout(this.flushing);
    this.flushing = null;
    for (const [id, waiting] of this.unwritten) {
      const own = this.folderOf(id);
      if (!own) continue;
      try {
        mkdirSync(path.join(own, STORE), { recursive: true, mode: 0o700 });
        for (const [name, value] of waiting) {
          const file = path.join(own, STORE, `${name}.json`);
          writeFileSync(`${file}.tmp`, JSON.stringify(value));
          renameSync(`${file}.tmp`, file);
        }
      } catch (error) { this.options.log(`cannot save the data of mod ${id}`, error); }
    }
    this.unwritten.clear();
  }

  /** Tells the pages when the list is not what they last got. */
  announce() {
    const mods = this.list();
    const now = JSON.stringify(mods);
    if (now === this.last) return;
    this.last = now;
    this.options.onChange(mods);
  }

  /** The mods, by name: every folder with a mod.json (one that cannot be read yet still shows, under its folder's name). */
  list(): ModInfo[] {
    const { secret } = this.options;
    let folder: string, names: string[];
    // the real path: what a session running there has as its folder
    try { folder = realpathSync(this.options.folder); names = readdirSync(folder).filter(isModId); } catch { return []; }
    const mods: ModInfo[] = [];
    for (const id of names) {
      const own = path.join(folder, id);
      const manifest = path.join(own, 'mod.json');
      if (!existsSync(manifest)) continue;
      let raw: unknown = null;
      try { raw = JSON.parse(readFileSync(manifest, 'utf8')); } catch { /* being written */ }
      const dataAt = changedAt(path.join(own, MOD_DATA_FOLDER));
      const read = readManifest(raw, id);
      const envSet = this.options.keys.names(id);
      const uses = toolOfMod(read) ? this.options.uses?.(id) ?? null : null;
      mods.push({
        ...read, logo: logoIn(own, read.logo), id, folder: own, url: modUrl(secret, id, this.options.port),
        version: changedAt(own) ?? 0,
        unread: hasNewData(dataAt, this.seen[id]),
        dataAt,
        addedAt: statSync(own).birthtimeMs,
        opened: id in this.seen,
        envSet,
        uses,
        connected: read.connection !== null && (uses !== null || (read.env.length > 0 && read.env.every((need) => envSet.includes(need.name)))),
        ...this.makingOf(own, read.draft),
      });
    }
    return mods.sort((a, b) => a.name.localeCompare(b.name));
  }

  private makingOf(own: string, draft: boolean): { making?: ModMaking; madeIn?: number } {
    const file = path.join(own, MAKING);
    try {
      const { request, at, madeIn } = asJson(JSON.parse(readFileSync(file, 'utf8')));
      if (typeof madeIn === 'number') return { madeIn };
      if (typeof request !== 'string' || typeof at !== 'number') return {};
      if (draft) return { making: { request, at, written: readFileSync(path.join(own, 'index.html'), 'utf8') !== this.starter() } };
      const took = Math.max(0, Math.round(statSync(path.join(own, 'mod.json')).mtimeMs - at));
      writeFileSync(file, JSON.stringify({ request, at, madeIn: took }));
      return { madeIn: took };
    } catch { return {}; }
  }

  private starter = () => readFileSync(path.join(this.options.kitDir, STARTER), 'utf8');

  /** The folder of a new mod asked for with `request`, with a manifest and the starter page: its session fills it. */
  create(request: string): ModInfo {
    const { folder } = this.options;
    const id = modIdFor(request, new Set(readdirSync(folder)));
    const own = path.join(folder, id);
    mkdirSync(own, { mode: 0o700 });
    writeFileSync(path.join(own, 'mod.json'), `${JSON.stringify({ name: id, description: '', icon: 'puzzle', width: 380, height: 320, draft: true }, null, 2)}\n`);
    writeFileSync(path.join(own, 'index.html'), this.starter());
    writeFileSync(path.join(own, MAKING), JSON.stringify({ request, at: Date.now() }));
    this.announce();
    const made = this.list().find((mod) => mod.id === id);
    if (!made) throw new Error(`mod ${id} was not made`);
    this.writeAddress(made);
    return made;
  }

  /** The mods Open Space ships, by id: every folder of the catalogue whose mod.json reads. */
  catalog(): CatalogMod[] {
    const { catalogDir } = this.options;
    if (!catalogDir) return [];
    let names: string[];
    try { names = readdirSync(catalogDir).filter(isModId).sort(); } catch { return []; }
    return names.flatMap((id) => {
      try { return readCatalogMod(JSON.parse(readFileSync(path.join(catalogDir, id, 'mod.json'), 'utf8')), id) ?? []; } catch { return []; }
    });
  }

  /** The files of a catalogue's mod but its mod.json, which the installed copy has one of its own, and the pictures of it the Mods page shows. */
  private copyPage(entry: CatalogMod, own: string) {
    const source = resolveInside(this.options.catalogDir ?? '', entry.id);
    if (!source) throw new Error(`mod ${entry.id} is not in the catalogue`);
    copyFolder(source, own, (name) => name !== 'mod.json' && !isPreview(name));
  }

  /** What a catalogue's mod says of its service, written in the installed copy's mod.json. */
  private connectionOf({ connection, env }: CatalogMod, language: Language) {
    return { ...(connection ? { connection } : {}), ...(env.length ? { env: env.map((need) => ({ ...need, label: need.label[language] })) } : {}) };
  }

  /**
   * Installs a mod of the catalogue: a copy of its page in a folder of the user's mods, named and described in
   * `language`. The one already installed from it when there is one, unless `another` is asked for (a second company's
   * Sentry), whose name ends with `called` when it has one; null when the catalogue has no such mod.
   */
  install(id: string, language: Language, another?: { called: string }): ModInfo | null {
    const entry = this.catalog().find((each) => each.id === id);
    if (!entry) return null;
    const copies = this.list().filter((mod) => mod.catalog?.id === entry.id);
    if (copies.length && !another) return copies[0];
    const { folder } = this.options;
    const made = modIdFor(entry.id.replaceAll('-', ' '), new Set(readdirSync(folder)));
    const name = copies.length ? `${entry.name[language]} ${another?.called || copies.length + 1}`.slice(0, MAX_MOD_NAME) : entry.name[language];
    const own = path.join(folder, made);
    mkdirSync(own, { mode: 0o700 });
    try { this.copyPage(entry, own); } catch (error) { rmSync(own, { recursive: true, force: true }); throw error; }
    const { icon, width, height, refresh, version } = entry;
    writeFileSync(path.join(own, 'mod.json'), `${JSON.stringify({ name, description: entry.description[language], icon, width, height, refresh, draft: false, ...this.connectionOf(entry, language), catalog: { id: entry.id, version, page: pagePrint(own) } }, null, 2)}\n`);
    this.announce();
    const mod = this.list().find((each) => each.id === made);
    if (mod) this.writeAddress(mod);
    return mod ?? null;
  }

  /**
   * Brings a mod installed from the catalogue to the catalogue's version: its page is replaced, what it saved and what
   * the user set (name, icon, pace, variables) stay. False when there is nothing newer.
   */
  update(id: string, language: Language): boolean {
    const mod = this.list().find((each) => each.id === id);
    const entry = this.catalog().find((each) => each.id === mod?.catalog?.id);
    if (!mod?.catalog || !entry || entry.version <= mod.catalog.version) return false;
    this.copyPage(entry, mod.folder);
    const manifest = path.join(mod.folder, 'mod.json');
    let raw: Record<string, unknown> = {};
    try { raw = asJson(JSON.parse(readFileSync(manifest, 'utf8'))); } catch { /* rewritten whole */ }
    writeFileSync(manifest, `${JSON.stringify({ ...raw, ...this.connectionOf(entry, language), catalog: { id: entry.id, version: entry.version, page: pagePrint(mod.folder) } }, null, 2)}\n`);
    this.announce();
    return true;
  }

  updateUntouched(language: Language) {
    for (const mod of this.list()) {
      try { if (mod.catalog && this.isUntouched(mod.folder, mod.catalog.id)) this.update(mod.id, language); }
      catch (error) { this.options.log(`cannot update mod ${mod.id}`, error); }
    }
  }

  private isUntouched(folder: string, entry: string): boolean {
    const { page } = asJson(asJson(JSON.parse(readFileSync(path.join(folder, 'mod.json'), 'utf8'))).catalog);
    const now = pagePrint(folder);
    return typeof page === 'string' ? page === now : SHIPPED_PAGES[entry]?.includes(now) === true;
  }

  /** The rules for writing a mod: the folder's CLAUDE.md. */
  guide(): string {
    try { return readFileSync(path.join(this.options.folder, 'CLAUDE.md'), 'utf8'); } catch { return ''; }
  }

  /**
   * Puts a mod's folder in the Trash. Its variables stay while it can be put back (checkTrash), and go at once when it
   * was deleted or sent to the Recycle Bin, where Open Space cannot tell when it goes.
   */
  async remove(id: string) {
    const own = this.folderOf(id);
    if (!own) return;
    const name = this.list().find((mod) => mod.id === id)?.name ?? id;
    const where = await moveToTrash(own, true, this.options.trash);
    delete this.seen[id];
    await this.saveSeen();
    if (where) { this.trashed[id] = { name, path: where }; await this.saveTrashed(); }
    else this.options.keys.drop(id);
    this.announce();
  }

  /** The mods in the Trash, by id, with their name: their variables are still kept. */
  inTrash(): Record<string, string> {
    return Object.fromEntries(Object.entries(this.trashed).map(([id, { name }]) => [id, name]));
  }

  /** A mod put back from the Trash is no longer in it; one whose folder left the Trash (emptied) loses its variables. */
  async checkTrash() {
    let changed = false;
    for (const [id, { path: where }] of Object.entries(this.trashed)) {
      const back = existsSync(path.join(this.folderOf(id) ?? '', 'mod.json'));
      if (!back && existsSync(where)) continue;
      if (!back) this.options.keys.drop(id);
      delete this.trashed[id];
      changed = true;
    }
    if (changed) await this.saveTrashed();
  }

  /** The variables of mods that are neither here nor in the Trash (removed before this was kept), when the folder could be read. */
  private forgetGone(mods: readonly ModInfo[]) {
    try { readdirSync(this.options.folder); } catch { return; }
    pruneShelf(this.options.keys, (id) => mods.some((mod) => mod.id === id) || id in this.trashed);
  }

  /**
   * What the user set in a mod's settings: its name, description, icon, pace and refresh trigger in its mod.json (the rest of the file
   * as its agent wrote it), its variables here. A variable left out is forgotten; one given without a value keeps its own.
   */
  async configure(id: string, settings: ModSettings) {
    const own = this.folderOf(id);
    if (!own || !existsSync(path.join(own, 'mod.json'))) return;
    const manifest = path.join(own, 'mod.json');
    let raw: Record<string, unknown> = {};
    try { raw = asJson(JSON.parse(await readFile(manifest, 'utf8'))); } catch { /* rewritten whole */ }
    const { name, description, icon, refresh, refreshTrigger } = settings;
    const logo = await this.keepLogo(own, readManifest(raw, id).logo, settings.logo);
    await writeFile(manifest, `${JSON.stringify({ ...raw, name, description, icon, logo, refresh, refreshTrigger }, null, 2)}\n`);
    const { keys } = this.options;
    const before = keys.names(id);
    for (const name of before) if (!settings.env.some((each) => each.name === name)) keys.drop(id, name);
    keys.set(id, settings.env.filter(({ value }) => value));
    this.announce();
  }

  private async keepLogo(folder: string, before: string | null, wanted: string | null | undefined): Promise<string | undefined> {
    if (wanted === undefined || (wanted !== null && wanted === logoIn(folder, before))) return before ?? undefined;
    if (!isLogoPicture(wanted)) return wanted ?? undefined;
    await writeFile(path.join(folder, LOGO_FILE), Buffer.from(wanted.slice(PICTURE_START.length), 'base64'));
    return LOGO_FILE;
  }

  /** The user connects a mod to its service: keeps the variables given among those it asks for. */
  connect(id: string, given: readonly { name: string; value: string }[]) {
    const mod = this.list().find((each) => each.id === id);
    if (!mod?.connection) return;
    this.options.keys.set(id, given.filter(({ name, value }) => value && mod.env.some((need) => need.name === name)));
    this.announce();
  }

  /** Ends it: the variables its service asked for are forgotten, the others stay. */
  disconnect(id: string) {
    const mod = this.list().find((each) => each.id === id);
    if (!mod?.connection) return;
    for (const { name } of mod.env) if (mod.envSet.includes(name)) this.options.keys.drop(id, name);
    this.announce();
  }

  /** The variables the user gave a mod, for its page. */
  envOf(id: string): Record<string, string> {
    return Object.fromEntries(this.options.keys.entries(id).map(({ name, value }) => [name, value]));
  }

  /** The user has the mod in sight: its data as it is now counts as seen. */
  async markSeen(id: string) {
    const own = this.folderOf(id);
    const at = own ? changedAt(path.join(own, MOD_DATA_FOLDER)) ?? 0 : null;
    if (at === null || at <= (this.seen[id] ?? -1)) return;
    this.seen[id] = at;
    await this.saveSeen();
    this.announce();
  }

  private writeAddress(mod: ModInfo) {
    try { writeFileSync(path.join(mod.folder, ADDRESS), `${mod.url}\n`); } catch (error) { this.options.log(`cannot write the address of mod ${mod.id}`, error); }
  }

  private saveTrashed = () => writeFile(this.options.trashFile, `${JSON.stringify(this.trashed)}\n`, { mode: 0o600 });

  private saveSeen = () => writeFile(this.options.seenFile, `${JSON.stringify(this.seen)}\n`, { mode: 0o600 });

  private folderOf(id: string): string | null {
    return isModId(id) ? resolveInside(this.options.folder, id) : null;
  }

  /** The real path of a file of a mod, served to its page: null unless it is a shown file of its folder. */
  file(id: string, relative: string): string | null {
    const own = this.folderOf(id);
    if (!own) return null;
    if (relative.split('/').some((part) => !isShown(part))) return null;
    const real = resolveInside(own, relative || 'index.html');
    try { return real && statSync(real).isFile() ? real : null; } catch { return null; }
  }
}
