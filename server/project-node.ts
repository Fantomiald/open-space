import { existsSync, readdirSync, readFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { asJson, asString } from './json.ts';
import type { Run } from './simulators.ts';

type Version = [number, number, number];
const TOOLS = ['expo', 'react-native', 'metro'];

export function versionOf(text: string): Version | null {
  const found = /^v?(\d+)(?:\.(\d+))?(?:\.(\d+))?$/.exec(text.trim());
  return found && [Number(found[1]), Number(found[2] ?? 0), Number(found[3] ?? 0)];
}

const compare = (a: Version, b: Version) => a[0] - b[0] || a[1] - b[1] || a[2] - b[2];

function fits(version: Version, comparator: string): boolean {
  const [, sign = '', text = ''] = /^(>=|<=|>|<|=|\^|~)?(.*)$/.exec(comparator) ?? [];
  const plain = text.replace(/(?:\.[xX*])+$/, ''), wanted = versionOf(plain);
  if (!wanted) return true;
  const order = compare(version, wanted), parts = plain.split('.').length;
  if (sign === '>=') return order >= 0;
  if (sign === '<=') return order <= 0;
  if (sign === '>') return order > 0;
  if (sign === '<') return order < 0;
  if (sign === '^') return order >= 0 && version[0] === wanted[0];
  if (sign === '~') return order >= 0 && version[0] === wanted[0] && (parts < 2 || version[1] === wanted[1]);
  return version.slice(0, parts).every((part, at) => part === wanted[at]);
}

export const satisfies = (version: Version, range: string): boolean => range.split('||')
  .some((each) => each.trim().replace(/(>=|<=|>|<|=|\^|~)\s+/g, '$1').split(/\s+/).filter(Boolean).every((comparator) => fits(version, comparator)));

function upwards(root: string): string[] {
  const folders: string[] = [];
  for (let folder = path.resolve(root); ; folder = path.dirname(folder)) {
    folders.push(folder);
    if (path.dirname(folder) === folder || existsSync(path.join(folder, '.git'))) return folders;
  }
}

const read = (file: string) => { try { return readFileSync(file, 'utf8'); } catch { return null; } };
const enginesOf = (file: string) => { try { return asString(asJson(asJson(JSON.parse(read(file) ?? '{}')).engines).node); } catch { return ''; } };

export function nodeRanges(root: string): string[] {
  const folders = upwards(root);
  const pinned = folders.flatMap((folder) => ['.nvmrc', '.node-version'].map((name) => read(path.join(folder, name))?.trim() ?? '')).find((text) => versionOf(text));
  const tools = TOOLS.map((name) => folders.map((folder) => enginesOf(path.join(folder, 'node_modules', name, 'package.json'))).find(Boolean) ?? '');
  return [pinned ?? '', enginesOf(path.join(root, 'package.json')), ...tools].filter(Boolean);
}

export function installedNodes(home = os.homedir()): { folder: string; version: Version }[] {
  const places: [string, string][] = [
    [path.join(home, '.nvm/versions/node'), 'bin'], [path.join(home, '.local/share/fnm/node-versions'), 'installation/bin'],
    [path.join(home, 'Library/Application Support/fnm/node-versions'), 'installation/bin'], [path.join(home, '.volta/tools/image/node'), 'bin'],
    [path.join(home, '.asdf/installs/nodejs'), 'bin'], [path.join(home, '.local/share/mise/installs/node'), 'bin'],
  ];
  return places.flatMap(([place, bin]) => {
    let names: string[];
    try { names = readdirSync(place); } catch { return []; }
    return names.flatMap((name) => {
      const version = /^v?\d+\.\d+\.\d+$/.test(name) ? versionOf(name) : null, folder = path.join(place, name, bin);
      return version && existsSync(path.join(folder, 'node')) ? [{ folder, version }] : [];
    });
  });
}

export async function nodeFolder(root: string, run: Run, installed = installedNodes()): Promise<string | null> {
  const ranges = nodeRanges(root);
  if (!ranges.length || process.platform === 'win32') return null;
  const suits = (version: Version) => ranges.every((range) => satisfies(version, range));
  const current = versionOf((await run('node', ['--version'])).stdout.toString());
  if (current && suits(current)) return null;
  const even = ({ version }: { version: Version }) => Number(version[0] % 2 === 0);
  return installed.filter(({ version }) => suits(version)).sort((a, b) => even(b) - even(a) || compare(b.version, a.version))[0]?.folder ?? null;
}
