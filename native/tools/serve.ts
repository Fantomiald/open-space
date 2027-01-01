// A throwaway Snowkite with made up data, to run the native window against. Ctrl+C removes it.
//
//   node native/tools/serve.ts [number of sessions] [--every-change] [--window]
//
// The first conversation has changed files; --every-change adds a binary one, one outside git and one too long.
import { spawnSync } from 'node:child_process';
import { once } from 'node:events';
import { cpSync, mkdirSync, readFileSync, realpathSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { parseArgs } from 'node:util';
import { seed } from '../../scripts/bench/seed.ts';
import { startServer } from '../../scripts/bench/server.ts';
import { throwaway } from '../../scripts/bench/throwaway.ts';
import { buildHere } from '../../scripts/server.ts';
import { seedChanges } from './changes.ts';

/** the pipelines and the open conversations of the made up data take this many */
const FEWEST = 130;
const { values: asked, positionals } = parseArgs({ options: { 'every-change': { type: 'boolean' }, window: { type: 'boolean' } }, allowPositionals: true });
const count = Number(positionals[0] ?? 2300);
if (!Number.isInteger(count) || count < FEWEST) throw new Error(`the number of sessions is a whole number, ${FEWEST} or more`);
const program = buildHere();
if (typeof program !== 'string') throw new Error('the server could not be built');
const native = path.join(import.meta.dirname, '..');
if (asked.window && spawnSync('/bin/sh', [path.join(native, 'preview.sh')], { stdio: 'inherit' }).status !== 0) throw new Error('the window could not be built');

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

/** A form on a file of the user's, outside the mod's folder: what GUIDE.md shows, in English. */
const LIMITS_PAGE = `<!doctype html>
<meta charset="utf-8">
<title>Limits</title>
<link rel="stylesheet" href="/mod-kit/kit.css">
<script src="/mod-kit/kit.js"></script>
<style>form { display: grid; gap: var(--space-2); justify-items: start; }</style>
<os-loading rows="2"></os-loading>
<os-error hidden></os-error>
<form hidden>
  <label for="limit">Limit</label>
  <input class="os-input" id="limit" type="number" min="0" required>
  <button class="os-button" data-variant="primary">Save</button>
  <p class="os-note" role="status"></p>
</form>
<script>
  const [loading, failure, form] = ['os-loading', 'os-error', 'form'].map((each) => document.querySelector(each));
  const limit = document.getElementById('limit');
  const button = form.querySelector('button');
  const said = form.querySelector('[role=status]');
  let settings;
  function fail(title, text) {
    loading.hidden = form.hidden = true;
    failure.setAttribute('title', title);
    failure.setAttribute('text', text);
    failure.hidden = false;
  }
  function refused(error) {
    if (error.reason === 'not-allowed') fail('No access to the file', 'Allow it in the settings of this mod.');
    else fail('The file could not be read or saved', error.message);
  }
  // false when the file is not what the form edits: saving would write over it
  function show(text) {
    try { settings = JSON.parse(text ?? '{}'); } catch { settings = null; }
    if (!settings || typeof settings !== 'object' || Array.isArray(settings)) {
      fail('The file is not a list of settings', 'It is left as it is.');
      return false;
    }
    limit.value = settings.limit ?? '';
    loading.hidden = true;
    form.hidden = false;
    return true;
  }
  OpenSpace.files.read('limits').then(show, refused);
  form.addEventListener('submit', async (event) => {
    event.preventDefault();
    const wanted = Number(limit.value);
    button.disabled = true;
    said.textContent = 'Saving…';
    try {
      // only this key changes, the others stay
      await OpenSpace.files.write('limits', JSON.stringify({ ...settings, limit: wanted }, null, 2) + '\\n');
      settings.limit = wanted;
      said.textContent = 'Saved.';
    } catch (error) {
      if (error.reason !== 'changed') refused(error);
      else if (show(error.text)) said.textContent = 'The file changed meanwhile: ' + wanted + ' was not saved. This is its value now.';
    }
    button.disabled = false;
  });
</script>
`;

const SALES_PAGE = `<!doctype html>
<meta charset="utf-8">
<title>Sales</title>
<link rel="stylesheet" href="/mod-kit/kit.css">
<script src="/mod-kit/kit.js"></script>
<os-stats>
  <os-stat label="This week" value="1,284 €" delta="+18 %" tone="good"></os-stat>
  <os-stat label="Orders" value="46" delta="+6" tone="good"></os-stat>
  <os-stat label="Refunds" value="2" delta="+1" tone="bad"></os-stat>
</os-stats>
<os-section title="By shop"><os-line id="sales" unit="€" legend></os-line></os-section>
<script>
  const day = (n) => new Date(Date.UTC(2026, 11, 19 + n)).toISOString().slice(0, 10);
  const line = (name, values) => ({ name, points: values.map((value, n) => ({ date: day(n), value })) });
  document.getElementById('sales').series = [line('Shop', [92, 110, 104, 131, 128, 156, 149, 171, 188, 204]), line('Mobile', [61, 58, 72, 70, 83, 79, 96, 101, 98, 117])];
</script>
`;

/** Mods as a user has them: one of their own, two of the catalogue. */
function madeMods(office: string) {
  const own = path.join(office, 'mods', 'sales');
  mkdirSync(own, { recursive: true });
  writeFileSync(path.join(own, 'mod.json'), JSON.stringify({ name: 'Sales', description: 'What the shops sold this week', icon: 'trend', width: 608, height: 420, refresh: 300 }));
  writeFileSync(path.join(own, 'index.html'), SALES_PAGE);
  for (const entry of ['costs', 'kanban']) {
    const folder = path.join(office, 'mods', entry);
    cpSync(path.join(import.meta.dirname, '..', '..', 'public', 'mod-catalog', entry), folder, { recursive: true, filter: (from) => !from.endsWith('.webp') });
    const manifest = JSON.parse(readFileSync(path.join(folder, 'mod.json'), 'utf8')) as { version: number; name: { en: string }; description: { en: string } };
    writeFileSync(path.join(folder, 'mod.json'), JSON.stringify({ ...manifest, name: manifest.name.en, description: manifest.description.en, catalog: { id: entry, version: manifest.version } }));
  }
}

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

/** A result card with its file and a check, and a pull request, on the first session; a mod that asks for a service. */
function brought(office: string, id: string) {
  cpSync(path.join(import.meta.dirname, '..', '..', 'public', 'mod-catalog', 'sentry'), path.join(office, 'mods', 'sentry'), { recursive: true });
  const attach = path.join(office, 'attachments', id);
  mkdirSync(attach, { recursive: true });
  writeFileSync(path.join(attach, 'report.html'), '<!doctype html><body style="font:16px system-ui;padding:24px"><h1>Totals</h1><p>12 of 12 pass.</p>');
  const log = path.join(office, 'logs', `${id}.jsonl`);
  const lines = readFileSync(log, 'utf8').trimEnd().split('\n');
  const add = (ev: object) => lines.push(JSON.stringify({ seq: lines.length + 1, at: Date.now() - 1000 + lines.length, ev }));
  add({ k: 'start', text: 'Show me the totals.' });
  add({ k: 'say', who: 'chef', text: 'Here they are, with what I ran.' });
  add({ k: 'files', who: 'chef', caption: 'The totals page', files: [{ title: 'report.html', stored: `/attachments/${id}/report.html`, image: false, page: true, size: 140 }], result: { title: 'Totals of the order', labels: ['After'], checks: [{ command: 'npm test', label: 'Tests', status: 'passed', output: { lines: ['ok 12 tests passed'], total: 1 } }] } });
  add({ k: 'end', ok: true, text: 'Done.', ms: 4000 });
  writeFileSync(log, `${lines.join('\n')}\n`);
  const file = path.join(office, 'sessions.json');
  const saved = JSON.parse(readFileSync(file, 'utf8')) as { sessions: { id: string; pullRequests?: object[]; tags: string[] }[] };
  saved.sessions[0].pullRequests = [{ forge: 'github', host: 'github.com', repo: 'acme/app', number: 12, url: 'https://github.com/acme/app/pull/12', title: 'Add the totals of the order', state: 'open', base: 'main', head: 'feat/totals', checks: 'success', review: 'approved', watched: true, checkedAt: Date.now() }];
  writeFileSync(file, JSON.stringify(saved));
}

/** The mod "limits" and the file it asks to change, outside the office. */
function limits(root: string, office: string) {
  const file = path.join(root, 'settings', 'limits.json');
  mkdirSync(path.dirname(file));
  writeFileSync(file, `${JSON.stringify({ limit: 5, team: 'acme' }, null, 2)}\n`);
  const mod = path.join(office, 'mods', 'limits');
  mkdirSync(mod, { recursive: true });
  const files = [{ name: 'limits', path: file, label: "The team's limits" }];
  writeFileSync(path.join(mod, 'mod.json'), JSON.stringify({ name: 'Limits', description: 'Changes one number of a settings file', icon: 'wrench', width: 320, height: 240, files }));
  writeFileSync(path.join(mod, 'index.html'), LIMITS_PAGE);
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
  limits(root, data.office);
  madeMods(data.office);
  release(data.office);
  brought(data.office, data.open[0]);
  const server = await startServer(here, path.join(import.meta.dirname, '..', '..'), data, '20', program);
  console.log(`A throwaway Snowkite with ${count} made up sessions, two pipelines and six mods is running. Ctrl+C removes it.

Its data is under ${here.root}. In another terminal, from the root of the repository:

  SNOWKITE_PAIR='${server.pair}' native/headless.sh --shot window.png
`);
  if (asked.window) {
    const window = here.run(path.join(process.env.CARGO_TARGET_DIR || path.join(native, 'target'), 'preview', 'snowkite-rune'), [], {
      stdio: 'inherit', env: { ...process.env, SNOWKITE_PAIR: server.pair, SNOWKITE_DATA: path.join(root, 'window'), XDG_RUNTIME_DIR: root },
    });
    await once(window, 'exit');
    await here.remove();
  }
  // the server is what keeps this running
} catch (error) {
  await here.remove();
  // after Ctrl+C everything fails at once: that is no news
  if (!here.interrupted()) throw error;
}
