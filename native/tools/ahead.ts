// The sources of the commit of main the native window is ahead of the branch's page on, written once in
// native/target/main/. Without native/main-ahead.txt they are the branch's own. Prints the folder.
//
//   node native/tools/ahead.ts
import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, renameSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import path from 'node:path';

const REPOSITORY = path.join(import.meta.dirname, '..', '..');
/** in the folder, the commit it was written from: it is there only once everything else is */
const WRITTEN = '.ahead-commit';

const writtenFrom = (folder: string) => existsSync(path.join(folder, WRITTEN)) ? readFileSync(path.join(folder, WRITTEN), 'utf8') : '';

/** The folder to read the page and the server of the commit that is ahead from. */
export function ahead(root = REPOSITORY) {
  const named = path.join(root, 'native', 'main-ahead.txt');
  if (!existsSync(named)) return root;
  const hash = readFileSync(named, 'utf8').trim();
  if (!/^[0-9a-f]{40}$/.test(hash)) throw new Error(`${named} must hold a full commit hash`);
  const folder = path.join(root, 'native', 'target', 'main');
  if (writtenFrom(folder) === hash) return folder;

  // written beside, then renamed: a run stopped on the way, or two at once, never leave half a folder to read
  mkdirSync(path.dirname(folder), { recursive: true });
  const beside = mkdtempSync(`${folder}-`);
  try {
    try {
      // without biome.jsonc: a second one under the repository stops `npm run lint`, even in what a stopped run left
      // eslint-disable-next-line sonarjs/no-os-command-from-path -- the git of whoever runs the tests
      execFileSync('git', ['-C', root, 'archive', '--output', path.join(beside, 'tree.tar'), hash, '--', '.', ':(exclude)biome.jsonc'], { stdio: 'pipe' });
    } catch (error) {
      throw new Error(`git cannot read ${hash}: run "git fetch origin ${hash}" first`, { cause: error });
    }
    // a relative name: a tar that reads "C:" as another computer takes it too
    // eslint-disable-next-line sonarjs/no-os-command-from-path -- the system's tar
    execFileSync('tar', ['-xf', 'tree.tar'], { cwd: beside, stdio: 'pipe' });
    rmSync(path.join(beside, 'tree.tar'));
    symlinkSync(path.join(root, 'node_modules'), path.join(beside, 'node_modules'), 'junction');
    writeFileSync(path.join(beside, WRITTEN), hash);
    // another run may have finished meanwhile: its folder is being read
    if (writtenFrom(folder) !== hash) {
      rmSync(folder, { recursive: true, force: true });
      try {
        renameSync(beside, folder);
      } catch (error) {
        if (writtenFrom(folder) !== hash) throw error;
      }
    }
    return folder;
  } finally {
    rmSync(beside, { recursive: true, force: true });
  }
}

if (process.argv[1] && path.resolve(process.argv[1]) === import.meta.filename) {
  try {
    console.log(ahead());
  } catch (error) {
    console.error((error as Error).message);
    process.exitCode = 1;
  }
}
