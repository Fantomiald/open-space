// What Windows needs to run the made up programs of the tests: it runs no script by the node its first line names, and has
// none of the folders of Unix.
import { existsSync, mkdirSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { pathToFileURL } from 'node:url';

export const WINDOWS = process.platform === 'win32';

/** The PATH of a server under test, `first` before it: this Node and the system's own programs, git among them. */
export function systemPath(...first: string[]) {
  const system = WINDOWS
    ? [path.join(process.env.SystemRoot!, 'System32'), process.env.PATH!.split(path.delimiter).find((folder) => existsSync(path.join(folder, 'git.exe')))]
    : ['/usr/bin', '/bin'];
  return [...first, path.dirname(process.execPath), ...system].filter(Boolean).join(path.delimiter);
}

/** A .cmd that runs with node the script `name` of its own folder, with what it is given. */
export const shim = (name: string) => `@node "%~dp0\\${name}" %*\r\n`;

/**
 * What CLAUDE_BIN names for the stand-in `script`. On Windows a server takes a .cmd of that variable for npm's, and runs
 * with node the package beside it: the script is laid out in a folder of `under` as npm lays out Claude Code.
 */
export function claudeBin(script: string, under: string) {
  if (!WINDOWS || !/\.(ts|mjs)$/.test(script)) return script;
  const folder = path.join(under, `npm-${path.parse(script).name}`);
  const bundle = 'node_modules\\@anthropic-ai\\claude-code\\cli.js';
  const cli = path.join(folder, ...bundle.split('\\'));
  mkdirSync(path.dirname(cli), { recursive: true });
  writeFileSync(cli, `import(${JSON.stringify(pathToFileURL(script).href)});\n`);
  writeFileSync(path.join(folder, 'claude.cmd'), shim(bundle));
  return path.join(folder, 'claude.cmd');
}
