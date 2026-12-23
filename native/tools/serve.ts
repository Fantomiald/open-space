// A throwaway Atrium with made up data and one demo mod, to run the native window against. Ctrl+C removes it.
//
//   node native/tools/serve.ts [number of sessions] [--every-change]
//
// The first conversation has changed files; --every-change adds a binary one, one outside git and one too long.
import { mkdirSync, realpathSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { seed } from '../../scripts/bench/seed.ts';
import { startServer } from '../../scripts/bench/server.ts';
import { throwaway } from '../../scripts/bench/throwaway.ts';
import { seedChanges } from './changes.ts';

/** the pipelines and the open conversations of the made up data take this many */
const FEWEST = 130;
const count = Number(process.argv[2] ?? 2300);
if (!Number.isInteger(count) || count < FEWEST) throw new Error(`the number of sessions is a whole number, ${FEWEST} or more`);

const MOD_PAGE = `<!doctype html>
<meta charset="utf-8">
<title>Demo mod</title>
<link rel="stylesheet" href="/mod-kit/kit.css">
<script src="/mod-kit/kit.js"></script>
<h1>Demo mod</h1>
<p id="theme">Waiting for the theme.</p>
<p id="sessions">Waiting for the sessions.</p>
<button id="count">Clicked 0 times</button>
<input id="field" aria-label="Type here" placeholder="Type here">
<p id="key">No key yet.</p>
<script>
  const by = (id) => document.getElementById(id);
  let clicks = 0;
  OpenSpace.ready.then(() => { by('theme').textContent = 'Theme received.'; });
  OpenSpace.watch('sessions', (sessions) => { by('sessions').textContent = 'Sessions received: ' + Object.keys(sessions ?? {}).length; });
  by('count').addEventListener('click', () => { by('count').textContent = 'Clicked ' + ++clicks + ' times'; });
  by('field').addEventListener('keydown', (event) => { by('key').textContent = 'Key: ' + event.key; });
</script>
`;

// git names a file by its real path, and macOS reaches its temporary folder through a link
process.env.TMPDIR = realpathSync(os.tmpdir());
const here = throwaway();
try {
  const data = seed(here.root, count);
  seedChanges(here.root, path.join(data.roots, 'app'), data.open[0], process.argv.includes('--every-change'));
  const mod = path.join(data.office, 'mods', 'demo');
  mkdirSync(mod, { recursive: true });
  writeFileSync(path.join(mod, 'mod.json'), JSON.stringify({ name: 'Demo', description: 'Says what the window gave it', icon: 'chart', width: 320, height: 400 }));
  writeFileSync(path.join(mod, 'index.html'), MOD_PAGE);
  const server = await startServer(here, path.join(import.meta.dirname, '..', '..'), data);
  console.log(`A throwaway Atrium with ${count} made up sessions and a demo mod is running. Ctrl+C removes it.

Its data is under ${here.root}. In another terminal, from the root of the repository:

  ATRIUM_PAIR='${server.pair}' native/headless.sh --shot window.png
`);
  // the server is what keeps this running
} catch (error) {
  await here.remove();
  throw error;
}
