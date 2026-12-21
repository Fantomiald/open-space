// Finds what the code defines but nothing uses: a component never rendered, a translation never read, a class
// styled nowhere. A merge that drops a mount point (or a feature left half wired) shows up here, not in the types.
// `npm run orphans`; known exceptions are listed in scripts/orphans-allow.json, each with its reason.
import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = fileURLToPath(new URL('..', import.meta.url));
const SKIPPED = new Set(['node_modules', 'dist', 'out', '.git', 'fixtures']);

/** Every file under `dir` whose name ends with one of `extensions`, tests left out, as a path with forward slashes on every system. */
function filesIn(dir: string, extensions: string[]): string[] {
  return readdirSync(join(ROOT, dir), { withFileTypes: true }).flatMap((entry) => {
    const path = `${dir}/${entry.name}`;
    if (entry.isDirectory()) return SKIPPED.has(entry.name) ? [] : filesIn(path, extensions);
    return extensions.some((extension) => entry.name.endsWith(extension)) && !entry.name.includes('.test.') ? [path] : [];
  });
}

const read = (path: string) => readFileSync(join(ROOT, path), 'utf8');
const words = (text: string) => new Set(text.match(/[A-Za-z_$][\w$]*/g) ?? []);

/** The leaf and branch names of a dictionary, each with its dotted path. */
function keysOf(value: unknown, path: string[] = []): { path: string; name: string }[] {
  if (!value || typeof value !== 'object' || Array.isArray(value)) return [];
  return Object.entries(value).flatMap(([name, child]) => [{ path: [...path, name].join('.'), name }, ...keysOf(child, [...path, name])]);
}

/**
 * A key whose name appears in no source file outside the dictionaries is never read; its children are reported with it.
 * The children of a table read by index (`verbs[tool]`, `windows[key]`) count as read, and so does a key that is data rather
 * than a name (a model id, a tool name, a version: anything but camelCase).
 */
function unreadKeys(dictionary: unknown, sources: string[], prefix: string): string[] {
  const names = new Set(sources.flatMap((text) => [...words(text)]));
  const indexed = new Set(sources.flatMap((text) => [...text.matchAll(/([A-Za-z_$][\w$]*)\s*\??\.?\[/g)].map((match) => match[1])));
  const keys = keysOf(dictionary);
  const unread = keys.filter(({ path, name }) => {
    const parent = path.split('.').at(-2);
    return /^[a-z][a-zA-Z0-9]*$/.test(name) && !names.has(name) && !(parent && indexed.has(parent));
  }).map(({ path }) => `${prefix}.${path}`);
  return unread.filter((path) => !unread.some((other) => other !== path && path.startsWith(`${other}.`)));
}

/** An exported component (a PascalCase function or constant of a .tsx file) named in no other file and only once in its own. */
function unusedComponents(files: string[]): string[] {
  const texts = new Map(files.map((file) => [file, read(file)]));
  return files.filter((file) => file.endsWith('.tsx')).flatMap((file) => {
    const own = texts.get(file) ?? '';
    const names = [...own.matchAll(/export (?:function|const) ([A-Z]\w*)/g)].map((match) => match[1]);
    return names.filter((name) => {
      const word = new RegExp(`\\b${name}\\b`, 'g');
      if ((own.match(word) ?? []).length > 1) return false;
      return ![...texts].some(([other, text]) => other !== file && word.test(text));
    }).map((name) => `${file}: ${name}`);
  });
}

/** A `cp-` class written in a component that no stylesheet defines, nor any of its elements (`cp-block__element`). */
function unstyledClasses(components: string[], styles: string[]): string[] {
  const defined = new Set(styles.flatMap((file) => read(file).match(/\.cp-[\w-]+/g) ?? []).map((name) => name.slice(1)));
  const used = new Set(components.flatMap((file) => [...read(file).matchAll(/className=(?:"([^"]+)"|\{`([^`]+)`\}|\{'([^']+)'\})/g)].flatMap((match) => (match[1] ?? match[2] ?? match[3] ?? '').split(/\s+/))));
  const styled = (name: string) => defined.has(name) || [...defined].some((each) => each.startsWith(`${name}__`));
  return [...used].filter((name) => /^cp-[\w-]+$/.test(name) && !styled(name)).sort();
}

const allow: Record<string, string> = JSON.parse(read('scripts/orphans-allow.json'));
const pageSources = filesIn('src', ['.ts', '.tsx']).filter((file) => !file.startsWith('src/i18n/'));
const serverSources = [...filesIn('server', ['.ts']), ...filesIn('shared', ['.ts'])].filter((file) => !file.startsWith('server/i18n/'));
const pageTexts = pageSources.map(read);
const serverTexts = serverSources.map(read);

const { t: fr } = await import('../src/i18n/index.ts');
const { fr: serverFr } = await import('../server/i18n/fr.ts');

const found: Record<string, string[]> = {
  'Composants jamais affichés': unusedComponents(filesIn('src', ['.ts', '.tsx'])),
  'Textes jamais lus (page)': unreadKeys(fr, pageTexts, 't'),
  'Textes jamais lus (serveur)': unreadKeys(serverFr, serverTexts, 'st'),
  'Classes sans style': unstyledClasses(filesIn('src', ['.tsx']), filesIn('src', ['.css'])),
};

let failed = false;
for (const [title, items] of Object.entries(found)) {
  const left = items.filter((item) => !(item in allow));
  if (!left.length) continue;
  failed = true;
  console.error(`${title} (${left.length}) :\n${left.map((item) => `  ${item}`).join('\n')}`);
}
const stale = Object.keys(allow).filter((item) => !Object.values(found).some((items) => items.includes(item)));
if (stale.length) {
  console.warn(`Exceptions devenues inutiles dans scripts/orphans-allow.json, à retirer :\n${stale.map((item) => `  ${item}`).join('\n')}`);
}
if (failed) process.exit(1);
console.log('Aucun orphelin.');
