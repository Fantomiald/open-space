// A throwaway Atrium with made up data and one demo mod, to run the native window against. Ctrl+C removes it.
//
//   node native/tools/serve.ts [number of sessions] [--every-change] [--ahead]
//
// The first conversation has changed files; --every-change adds a binary one, one outside git and one too long.
// --ahead: the server and the page of the commit of main that native/main-ahead.txt names (see ahead.ts).
import { once } from 'node:events';
import { existsSync, mkdirSync, readFileSync, realpathSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { parseArgs } from 'node:util';
import { seed } from '../../scripts/bench/seed.ts';
import { startServer } from '../../scripts/bench/server.ts';
import { type Throwaway, throwaway } from '../../scripts/bench/throwaway.ts';
import { ahead } from './ahead.ts';
import { seedChanges } from './changes.ts';

/** the pipelines and the open conversations of the made up data take this many */
const FEWEST = 130;
const { values: asked, positionals } = parseArgs({ options: { ahead: { type: 'boolean' }, 'every-change': { type: 'boolean' } }, allowPositionals: true });
const count = Number(positionals[0] ?? 2300);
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

/** A pipeline with every kind of link and card, and a run of it, beside the flat one of the benchmark's data. */
function release(office: string) {
  const file = path.join(office, 'teams.json');
  const { teams, runs } = JSON.parse(readFileSync(file, 'utf8')) as { teams: { cwd: string }[]; runs: object[] };
  const agent = (id: string, name: string, job: string, after: string[], extra: object = {}) => ({ id, name, job, command: '', prompt: '', model: '', effort: '', after, ...extra });
  const members = [
    agent('scout', 'Scout', 'Writes the plan', []),
    agent('build', 'Builder', 'Builds', ['scout'], { model: 'sonnet', afterKo: ['review'] }),
    agent('review', 'Reviewer', 'Reads the change', ['build']),
    agent('checks', 'Checks', '', ['build'], { script: { command: 'npm test', minutes: 10, keys: [] }, onKo: 'lead' }),
    agent('fix', 'Fixer', 'Takes over', [], { afterKo: ['checks'] }),
    agent('ship', 'Shipper', 'Releases', ['review', 'checks'], { wait: { kind: 'you', label: 'Your review' } }),
  ];
  const id = 'team00000002';
  const step = (memberId: string, value: object) => ({ memberId, ...value });
  const run = {
    id: 'release00001', teamId: id, teamName: 'Release', at: Date.now(), task: 'Ship it', leadSessionId: '', feed: [],
    members: [
      step('scout', { step: 'done', verdict: 'ok' }),
      step('build', { step: 'done', verdict: 'ok' }),
      step('review', { step: 'done', verdict: 'ko', reason: 'The second test is red' }),
      step('checks', { step: 'ready' }),
      step('fix', { step: 'waiting' }),
      step('ship', { step: 'waiting' }),
    ],
  };
  const team = { id, createdAt: Date.now(), name: 'Release', note: '', cwd: teams[0].cwd, permissionMode: 'auto', lead: { name: 'Lena', prompt: '', model: '', effort: '' }, members };
  writeFileSync(file, JSON.stringify({ teams: [team, ...teams], runs: [run, ...runs] }));
}

/** The server sends the page built in its folder: nobody else builds the one of the commit that is ahead. */
async function buildPage(here: Throwaway, project: string) {
  if (existsSync(path.join(project, 'dist', 'index.html'))) return;
  console.error('building the page of the commit that is ahead');
  const vite = here.run(process.execPath, [path.join(project, 'node_modules/vite/bin/vite.js'), 'build', '--logLevel', 'error', '--outDir', 'dist.part', '--emptyOutDir'], { cwd: project, stdio: 'inherit' });
  const [code] = await once(vite, 'exit');
  if (code !== 0) throw new Error('the build of the page failed');
  // whole or not at all, for a run stopped on the way
  rmSync(path.join(project, 'dist'), { recursive: true, force: true });
  renameSync(path.join(project, 'dist.part'), path.join(project, 'dist'));
}

const here = throwaway();
try {
  // git names a file by its real path, and macOS reaches its temporary folder through a link
  const root = realpathSync(here.root);
  const data = seed(root, count);
  seedChanges(root, path.join(data.roots, 'app'), data.open[0], asked['every-change'] ?? false);
  const mod = path.join(data.office, 'mods', 'demo');
  mkdirSync(mod, { recursive: true });
  writeFileSync(path.join(mod, 'mod.json'), JSON.stringify({ name: 'Demo', description: 'Says what the window gave it', icon: 'chart', width: 320, height: 400 }));
  writeFileSync(path.join(mod, 'index.html'), MOD_PAGE);
  release(data.office);
  const project = asked.ahead ? ahead() : path.join(import.meta.dirname, '..', '..');
  if (asked.ahead) await buildPage(here, project);
  const server = await startServer(here, project, data);
  console.log(`A throwaway Atrium with ${count} made up sessions, two pipelines and a demo mod is running. Ctrl+C removes it.

Its data is under ${here.root}. In another terminal, from the root of the repository:

  ATRIUM_PAIR='${server.pair}' native/headless.sh --shot window.png
`);
  // the server is what keeps this running
} catch (error) {
  await here.remove();
  // after Ctrl+C everything fails at once: that is no news
  if (!here.interrupted()) throw error;
}
