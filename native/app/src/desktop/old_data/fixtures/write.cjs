// Writes the folder the tests of old_data.rs read: the userData of an installed Electron app (what Snowkite was before the
// native one), made by the Electron it last used, with made up data. From the root of the repository:
//
//   npm install --no-save electron@44.5.1 && node native/app/src/desktop/old_data/fixtures/write.cjs
//
// It writes `electron-user-data.json` (the files of that folder, each in base64: the database as Chromium leaves it,
// window.json, out-windows.json) and `values.json` (what must come back). No window is shown. The port is not 4848, so that a Snowkite in use is never touched.
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');

const PORT = 4291;
const ORIGIN = `http://127.0.0.1:${PORT}`;
const WINDOW = { x: 120, y: 80, width: 1280, height: 820, maximized: false };
const OUT = { open: ['session:made-up-1'], bounds: { 'session:made-up-1': { x: 40, y: 40, width: 520, height: 720 } }, behind: [] };

/** What the page has written last under `poste:`, so what must come back. */
const VALUES = {
  layout: { columns: [['made-up-1', 'made-up-2'], ['mod:demo']], widths: [0.6180339887, 0.3819660113] },
  windows: [{ key: 'session:made-up-1', x: 40, y: 40 }],
  seen: Object.fromEntries(Array.from({ length: 400 }, (_, i) => [`made-up-${i}`, 1766500000000 + i])),
  awaited: ['made-up-2'],
  pendingLater: { 'made-up-3': 1766600000000 },
  branchSnoozes: { '/w/acme/feat/menu': 1766700000000 },
  listFolded: ['Résumé de l’été'],
  listSort: 'recent',
  listWidth: 320,
  splitShare: 0.42,
  terminalHeight: 260,
  sound: false,
  project: null,
  view: 'sessions',
  dashboard: 'd1',
  'mods-open': ['demo'],
  pip: { id: 'made-up-1', corner: 'br' },
  pageAccounts: { 'https://claude.ai/artifacts/acme': 'work' },
  pageTitles: { a: 'Café 🚀 漢字 \u0000 end' },
  language: 'en',
};

/** As src/lib/preferences.ts writes them; the language is kept as it is (src/i18n). */
const kept = (values) => Object.fromEntries(Object.entries(values).map(([key, value]) =>
  [`poste:${key}`, key === 'language' ? value : JSON.stringify(value)]));

/** One launch of the app each, so that the database goes through what months of use do to it. */
const LAUNCHES = [
  // older values, other origins (another port, a mod's page), and enough for Chromium to write a table
  [
    { origin: ORIGIN, set: { ...kept({ ...VALUES, listSort: 'name', sound: true, gone: 1 }), filler: 'a'.repeat(2_500_000) } },
    { origin: `http://127.0.0.1:${PORT + 7}`, set: kept({ layout: 'of another port' }) },
    { origin: `http://demo.localhost:${PORT + 2}`, set: kept({ sound: 'of a mod' }) },
  ],
  [{ origin: ORIGIN, set: { filler: 'b'.repeat(2_500_000) } }],
  // changed and removed since: these stay in the log
  [{ origin: ORIGIN, set: kept({ listSort: VALUES.listSort, sound: VALUES.sound }), remove: ['poste:gone', 'filler'] }],
];

/** Inside Electron: one launch on the userData folder given. */
async function launch(folder, steps) {
  const { app, BrowserWindow } = require('electron');
  const http = require('node:http');
  app.setPath('userData', folder);
  app.commandLine.appendSwitch('use-mock-keychain');
  // no window shown, no Dock icon, no focus taken
  app.setActivationPolicy?.('accessory');
  app.on('window-all-closed', () => {});
  await app.whenReady();
  const window = new BrowserWindow({ show: false });
  for (const { origin, set = {}, remove = [] } of steps) {
    const url = new URL(origin);
    // the page is served here; a .localhost name is this computer too
    const server = http.createServer((_, response) => response.end('<!doctype html>'));
    await new Promise((done, failed) => server.once('error', failed).listen(Number(url.port), '127.0.0.1', done));
    await window.loadURL(origin);
    await window.webContents.executeJavaScript(`
      for (const [key, value] of Object.entries(${JSON.stringify(set)})) localStorage.setItem(key, value);
      for (const key of ${JSON.stringify(remove)}) localStorage.removeItem(key);
    `);
    server.close();
    server.closeAllConnections();
  }
  window.destroy();
  app.quit();
}

/** Outside: runs Electron once a launch, then keeps of its folder what the installed app's would give. */
function write() {
  const { spawnSync } = require('node:child_process');
  const electron = require('electron');
  const temporary = fs.mkdtempSync(path.join(os.tmpdir(), 'snowkite-fixture-'));
  for (const steps of LAUNCHES) {
    const stepsFile = path.join(temporary, 'steps.json');
    fs.writeFileSync(stepsFile, JSON.stringify(steps));
    const run = spawnSync(electron, [__filename, path.join(temporary, 'userData'), stepsFile], { stdio: 'inherit', timeout: 60_000 });
    if (run.status !== 0) throw new Error(`Electron stopped with ${run.status ?? run.signal}`);
  }
  const database = 'Local Storage/leveldb';
  const files = {};
  // not LOG nor LOG.old: they are not data, and they name the folders of this computer
  for (const name of fs.readdirSync(path.join(temporary, 'userData', database)).sort()) {
    if (!name.startsWith('LOG')) files[`${database}/${name}`] = fs.readFileSync(path.join(temporary, 'userData', database, name));
  }
  // as desktop/main.ts writes them
  files['window.json'] = Buffer.from(JSON.stringify(WINDOW));
  files['out-windows.json'] = Buffer.from(JSON.stringify(OUT));
  const packed = Object.fromEntries(Object.entries(files).map(([name, bytes]) => [name, bytes.toString('base64')]));
  fs.writeFileSync(path.join(__dirname, 'electron-user-data.json'), `${JSON.stringify(packed, null, 2)}\n`);
  const expected = Object.fromEntries(Object.entries(VALUES).map(([key, value]) => [`poste:${key}`, value]));
  fs.writeFileSync(path.join(__dirname, 'values.json'), `${JSON.stringify(expected)}\n`);
  fs.rmSync(temporary, { recursive: true, force: true });
}

if (process.versions.electron) {
  const [folder, stepsFile] = process.argv.slice(-2);
  launch(folder, JSON.parse(fs.readFileSync(stepsFile, 'utf8'))).catch((error) => {
    console.error(error);
    process.exit(1);
  });
} else write();
