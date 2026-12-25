// Open Space as a desktop app: a window on the bridge, the program atrium-server (server/), which the app runs as
// its child and stops with it. When an Open Space already listens on the port (npm start), the window opens
// that one instead, and quitting the app leaves it running. Closing the window keeps the sessions going: the Dock
// or Windows tray icon brings it back, and the notifications still come.
import { execFile } from 'node:child_process';
import { appendFileSync, readFileSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { BrowserWindow, Menu, Notification, Tray, app, dialog, ipcMain, nativeImage, nativeTheme, powerMonitor, powerSaveBlocker, safeStorage, screen, session, shell, utilityProcess, type UtilityProcess } from 'electron';
import electronUpdater from 'electron-updater';
import { dictationEnvironment, hostEnvironment, type AppMessage, type AppNews } from '../shared/app-port.ts';
import type { AppUpdate, Preferences } from '../shared/protocol.ts';
import { loadConfig } from '../shared/config.ts';
import { APP_PALETTE } from '../src/design/app-palette.ts';
import { attentionBadge } from './badge.ts';
import { startServer, type ServerChild } from './server.ts';
import { sealedProgram } from './signature.ts';

const OUT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
/** in the app, beside its archive, with the page and the adapter of Codex; from the repo, where app:dev built it */
const PROGRAM = path.join(app.isPackaged ? process.resourcesPath : path.join(OUT, 'native', `${process.platform}-${process.arch}`),
  process.platform === 'win32' ? 'atrium-server.exe' : 'atrium-server');
/** how often the app looks for a new Open Space, besides at launch */
const UPDATE_CHECK_MS = 60 * 60 * 1000;
/** a bridge that stops sooner than this after it started is broken: it is not started again */
const STEADY_AFTER_MS = 10_000;
/** the room behind the page while it loads, so the window does not flash white */
const BACKGROUND = APP_PALETTE.background;

const config = loadConfig(process.env, os.homedir());
const address = `http://127.0.0.1:${config.port}`;
const logFile = path.join(config.dataDir, 'server.log');
const boundsFile = path.join(app.getPath('userData'), 'window.json');
const outFile = path.join(app.getPath('userData'), 'out-windows.json');
/** the keys vault (server/src/keys/vault.rs): in this app's own folder, so the app run from the repo (app:dev) has another one */
const vaultFile = path.join(app.getPath('userData'), 'keys-vault.json');
/** how long the window stays still before where it is gets written down */
const BOUNDS_SAVE_MS = 500;
/** a window taken out of Open Space (src/state/out.ts): a session, a mod or a browser */
const OUT_KEY = /^(session:[\w-]+|mod:[\w-]+|browser:[\w-]+:\d{1,2})$/;

let window: BrowserWindow | null = null;
/** the windows taken out, by key: one each, kept over the other apps unless the user said otherwise */
const outWindows = new Map<string, BrowserWindow>();
/** which are open (opened again at the next launch), where each was, and the ones the user let go behind */
interface OutSaved { open: string[]; bounds: Record<string, Electron.Rectangle>; behind: string[] }
let tray: Tray | null = null;
let bridge: ServerChild | null = null;
/** where the window goes: the /pair link, which sets the session cookie, then the page */
let page = '';
let quitting = false;
/** what the bridge last said of its sessions and settings */
let host: Extract<AppMessage, { t: 'host' }> = { t: 'host', working: 0, awake: false };
let blocker: number | null = null;
/** the computer is shutting down: nothing holds it back */
let shuttingDown = false;

type HostSettings = Partial<Pick<Preferences, 'language' | 'confirmQuit' | 'autoUpdate'>>;
function readSettings(): HostSettings {
  try { return JSON.parse(readFileSync(path.join(config.dataDir, 'settings.json'), 'utf8')) as HostSettings; } catch { return {}; }
}
const inEnglish = () => readSettings().language === 'en';

function applyHost(told: typeof host) {
  host = told;
  if (told.awake && blocker === null) blocker = powerSaveBlocker.start('prevent-app-suspension');
  else if (!told.awake && blocker !== null) { powerSaveBlocker.stop(blocker); blocker = null; }
}

/** Whether to quit although sessions work: asked once, never when the computer shuts down. */
function agreesToQuit(): boolean {
  if (!host.working || shuttingDown || readSettings().confirmQuit === false) return true;
  const english = inEnglish(), many = host.working > 1;
  const choice = dialog.showMessageBoxSync({
    type: 'question', defaultId: 1, cancelId: 1, noLink: true,
    message: english ? 'Quit Atrium?' : 'Quitter Atrium ?',
    detail: english ? `${host.working} ${many ? 'sessions are' : 'session is'} still working and will be stopped. You can resume ${many ? 'them' : 'it'} later.`
      : `${host.working} ${many ? 'sessions travaillent' : 'session travaille'} encore et ${many ? 'seront arrêtées' : 'sera arrêtée'}. Tu pourras ${many ? 'les' : 'la'} reprendre ensuite.`,
    buttons: english ? ['Quit', 'Cancel'] : ['Quitter', 'Annuler'],
  });
  return choice === 0;
}
/** the new Open Space found, told to every bridge started */
let update: AppUpdate | null = null;
/** asked from the page: once the bridge has stopped, the app restarts on the new version */
let installing = false;
/** the notifications shown, kept so their click handler is not collected with them */
const shown = new Set<Notification>();
const NOTIFICATIONS_KEPT = 20;

const log = (line: string) => {
  try { appendFileSync(logFile, `${line}\n`); } catch { /* no data folder yet */ }
};


/** An app opened from the Dock gets a bare PATH: the login shell's, so that claude, git and the MCP servers are found. */
function loginPath(): Promise<string | undefined> {
  if (process.platform !== 'darwin') return Promise.resolve(process.env.PATH);
  const marker = '__OPEN_SPACE_PATH__';
  return new Promise((resolve) => {
    execFile(process.env.SHELL || '/bin/zsh', ['-ilc', `printf '${marker}%s${marker}' "$PATH"`], { timeout: 5000 }, (error, stdout) => {
      resolve(error ? undefined : stdout.split(marker)[1] || undefined);
    });
  });
}

/** Whether something already answers on the port: an Open Space started with npm start. */
async function alreadyRunning(): Promise<boolean> {
  try {
    await fetch(`${address}/`, { signal: AbortSignal.timeout(1000) });
    return true;
  } catch {
    return false;
  }
}

/**
 * How the vault's values can be sealed here, once the app is ready: by the Keychain, by Windows for the user's account,
 * by a Linux keyring; null when there is none (Linux with no keyring gives "basic_text", a key written in clear).
 */
async function vaultStorage(): Promise<'keychain' | 'windows' | 'linux' | null> {
  if (process.platform === 'linux' && ['basic_text', 'unknown'].includes(safeStorage.getSelectedStorageBackend())) return null;
  try { if (!(await safeStorage.isAsyncEncryptionAvailable())) return null; } catch { return null; }
  return process.platform === 'darwin' ? 'keychain' : process.platform === 'win32' ? 'windows' : 'linux';
}

/** the servers already seen to be the app's own program */
const vouched = new WeakSet<ServerChild>();
let toldRefused = false;

/** Whether this server may be handed the values of the vault (desktop/signature.ts), looked at once for each start. */
async function mayHaveKeys(child: ServerChild): Promise<boolean> {
  if (process.platform !== 'darwin' || !app.isPackaged || vouched.has(child)) return true;
  if (await sealedProgram(path.resolve(process.execPath, '../../..'), PROGRAM, child.pid)) {
    vouched.add(child);
    return true;
  }
  log('  !  the server is not the program this app was signed with: no key of the vault is given to it');
  if (!toldRefused) {
    toldRefused = true;
    const english = inEnglish();
    void dialog.showMessageBox({
      type: 'warning',
      message: english ? 'Atrium did not hand your saved keys to its server' : 'Atrium n’a pas donné tes clés enregistrées à son serveur',
      detail: english
        ? 'The server inside the app is not the one Atrium was signed with. Your keys are kept. Quit Atrium and open it again; if this comes back, download Atrium again.'
        : 'Le serveur de l’app n’est pas celui avec lequel Atrium a été signé. Tes clés sont gardées. Quitte Atrium et rouvre-le ; si le message revient, télécharge de nouveau Atrium.',
    });
  }
  return false;
}

/** Seals or opens values of the vault for the bridge (only this app's main process has safeStorage). */
async function answerVault(child: ServerChild, message: Extract<AppMessage, { t: 'seal' | 'open' }>) {
  if (message.t === 'seal') {
    const sealed = await safeStorage.encryptStringAsync(message.text).then((bytes) => bytes.toString('base64'), () => null);
    child.post({ t: 'sealed', id: message.id, sealed });
    return;
  }
  const texts = (await mayHaveKeys(child))
    ? await Promise.all(message.sealed.map((each) => safeStorage.decryptStringAsync(Buffer.from(each, 'base64')).then(({ result }) => result, () => null)))
    : message.sealed.map(() => null);
  child.post({ t: 'opened', id: message.id, texts });
}

const simulatorHosts = new Map<boolean, UtilityProcess>();

/** The process that shows the iOS simulators (desktop/simulator-host.mjs), and the one of their light picture, for the bridge: the app cannot run as plain Node. */
function runSimulatorHost(child: ServerChild, id: number, light: boolean, on: boolean) {
  simulatorHosts.get(light)?.kill();
  simulatorHosts.delete(light);
  if (!on) return;
  const host = utilityProcess.fork(path.join(OUT, 'desktop', 'simulator-host.mjs'), [], { env: hostEnvironment(process.env, light), stdio: 'pipe', serviceName: 'Atrium Simulator' });
  simulatorHosts.set(light, host);
  const tellBridge = (address: string | null) => { if (bridge === child) child.post({ t: 'simulatorHost', id, light, address }); };
  host.stdout?.on('data', () => {});
  host.stderr?.on('data', (chunk: Buffer) => log(chunk.toString().trimEnd()));
  host.once('message', (message: { address: string }) => { if (simulatorHosts.get(light) === host) tellBridge(message.address); });
  host.once('exit', () => { if (simulatorHosts.get(light) === host) { simulatorHosts.delete(light); tellBridge(null); } });
}

let dictationHost: UtilityProcess | null = null;

function runDictationHost(child: ServerChild, id: number, model: string, on: boolean) {
  dictationHost?.kill();
  dictationHost = null;
  if (!on) return;
  const host = utilityProcess.fork(path.join(OUT, 'desktop', 'dictation-host.mjs'), [], { env: dictationEnvironment(process.env, model), stdio: 'pipe', serviceName: 'Atrium Dictation' });
  dictationHost = host;
  const tellBridge = (address: string | null) => { if (bridge === child) child.post({ t: 'dictationHost', id, address } satisfies AppNews); };
  host.stdout?.on('data', () => {});
  host.stderr?.on('data', (chunk: Buffer) => log(chunk.toString().trimEnd()));
  host.once('message', (message: { address: string }) => { if (dictationHost === host) tellBridge(message.address); });
  host.once('exit', () => { if (dictationHost === host) { dictationHost = null; tellBridge(null); } });
}

/** Starts the bridge; resolves with its /pair link once it listens. It is started again if it stops on its own. */
function startBridge(environment: NodeJS.ProcessEnv): Promise<string> {
  const startedAt = Date.now();
  return new Promise((resolve, reject) => {
    const child = startServer(PROGRAM, [], { env: environment, cwd: os.homedir() }, {
      log,
      message: (message) => {
        if (message.t === 'ready') { resolve(message.link); if (update) tell(update); }
        else if (message.t === 'notify') showNotification(message.title, message.body, message.sessionId);
        else if (message.t === 'restart' && update?.state === 'ready') { installing = true; quitting = true; child.stop(); }
        else if (message.t === 'check') checkNow();
        else if (message.t === 'host') applyHost(message);
        else if (message.t === 'seal' || message.t === 'open') void answerVault(child, message);
        else if (message.t === 'simulatorHost') runSimulatorHost(child, message.id, message.light, message.on);
        else if (message.t === 'dictationHost') runDictationHost(child, message.id, message.model, message.on);
      },
      exit: (why) => {
        bridge = null;
        applyHost({ ...host, working: 0, awake: false });
        for (const light of [...simulatorHosts.keys()]) runSimulatorHost(child, 0, light, false);
        runDictationHost(child, 0, '', false);
        // the sessions are saved: Squirrel (Mac) or the silent NSIS installer (Windows) replaces the app and opens the new one
        if (installing) { electronUpdater.autoUpdater.quitAndInstall(true, true); return; }
        if (quitting) { app.quit(); return; }
        log(`  !  the bridge stopped (${why})`);
        // said even when its page was already open, and nothing waits for the link any more
        if (Date.now() - startedAt < STEADY_AFTER_MS) { reject(new Error(why)); showBroken(); return; }
        // the open page reconnects by itself; one that was still waiting for the first link gets this one's
        startBridge(environment).then(resolve, reject);
      },
    });
    bridge = child;
  });
}

function showBroken() {
  const text = `<body style="background:${BACKGROUND};color:${APP_PALETTE.text};font:15px -apple-system;padding:48px">`
    + `<h2>Atrium n’a pas pu démarrer</h2><p>Le détail est dans ${logFile}.</p></body>`;
  showWindow();
  void window?.loadURL(`data:text/html;charset=utf-8,${encodeURIComponent(text)}`);
}

/** where the window was and whether it filled the screen */
interface WindowSaved extends Electron.Rectangle { maximized?: boolean }

/** The window as it was left; its place is dropped (the size kept) when no screen shows it any more. */
function readBounds(): Partial<WindowSaved> | undefined {
  let saved: Partial<WindowSaved> | null;
  try { saved = JSON.parse(readFileSync(boundsFile, 'utf8')) as Partial<WindowSaved> | null; } catch { return undefined; }
  const { x, y, width, height } = saved ?? {};
  const isNumber = (value: unknown): value is number => Number.isFinite(value);
  if (!(isNumber(x) && isNumber(y) && isNumber(width) && isNumber(height))) return undefined;
  const maximized = saved?.maximized === true;
  // its title bar must be on a screen, enough of it to grab
  const seen = screen.getAllDisplays().some(({ workArea: area }) =>
    x + width > area.x + 100 && x < area.x + area.width - 100 && y >= area.y - 10 && y < area.y + area.height - 40);
  return seen ? { x, y, width, height, maximized } : { width, height, maximized };
}

/** Writes where the window is down: its size out of the maximized state, and that state (kept while minimized). */
function saveBounds(current: BrowserWindow) {
  const maximized = current.isMinimized() ? readBounds()?.maximized : current.isMaximized();
  try { writeFileSync(boundsFile, JSON.stringify({ ...current.getNormalBounds(), maximized } satisfies WindowSaved)); } catch { /* not kept */ }
}

function showWindow() {
  if (window) { if (window.isMinimized()) window.restore(); window.show(); window.focus(); return; }
  const { maximized, ...bounds } = readBounds() ?? {};
  window = new BrowserWindow({
    width: 1440, height: 900, ...bounds, minWidth: 380, minHeight: 520,
    title: 'Atrium', backgroundColor: BACKGROUND, show: false,
    ...(process.platform === 'darwin' ? { titleBarStyle: 'hidden' as const, trafficLightPosition: { x: 16, y: 7 } } : {}),
    ...(process.platform === 'win32' ? { icon: path.join(OUT, 'desktop', 'icon.png') } : {}),
    // plugins: Chromium's PDF viewer, for the PDFs the files explorer shows (the only plugin left)
    webPreferences: { contextIsolation: true, sandbox: true, spellcheck: true, plugins: true, webviewTag: true, autoplayPolicy: 'no-user-gesture-required', preload: path.join(OUT, 'desktop', 'preload.cjs') },
  });
  const current = window;
  // given again once the window exists: on Windows, a place on a screen scaled unlike the main one gets a wrong size
  if (bounds.x !== undefined) current.setBounds(bounds);
  current.once('ready-to-show', () => { if (maximized) current.maximize(); current.show(); });
  // written as it changes too: an update or a shutdown can end the app without closing the window
  let saving: NodeJS.Timeout | undefined;
  const saveSoon = () => { clearTimeout(saving); saving = setTimeout(() => { if (!current.isDestroyed()) saveBounds(current); }, BOUNDS_SAVE_MS); };
  current.on('move', saveSoon).on('resize', saveSoon).on('maximize', saveSoon).on('unmaximize', saveSoon);
  current.on('close', (event) => {
    clearTimeout(saving);
    saveBounds(current);
    // Keep the page and its unread counts alive. The tray's Quit action stops sessions cleanly.
    if (process.platform === 'win32' && tray && !quitting) { event.preventDefault(); current.hide(); }
  });
  current.on('closed', () => { window = null; });
  // "(2) Open Space": two sessions wait for the user, on the Dock icon too
  current.on('page-title-updated', (_event, title) => {
    const count = /^\((\d+)\)/.exec(title)?.[1] ?? '';
    app.dock?.setBadge(count);
    if (process.platform === 'win32') current.setOverlayIcon(count ? attentionBadge(Number(count)) : null, count);
    tray?.setToolTip(title);
  });
  guard(current.webContents);
  if (page) void current.loadURL(page);
}

/**
 * Where a page of Open Space goes. Links (an MCP sign-in, a link in a message) open in the browser; the window stays on
 * Open Space. A file a session sent ("Open the original") opens in a window of the app: the browser has no session
 * cookie to load it with. A window taken out opens as one of the app's own (openOut).
 */
function guard(contents: Electron.WebContents) {
  const isAttachment = (url: string) => url.startsWith(`${address}/attachments/`);
  contents.setWindowOpenHandler(({ url, features }) => {
    if (isAttachment(url)) return { action: 'allow', overrideBrowserWindowOptions: { width: 1100, height: 800, backgroundColor: BACKGROUND, webPreferences: { webviewTag: false } } };
    const key = outKeyOf(url);
    if (key) openOut(key, sizeOf(features));
    else openOutside(url);
    return { action: 'deny' };
  });
  offerImageMenu(contents);
  contents.on('did-create-window', (opened) => {
    offerImageMenu(opened.webContents);
    opened.webContents.setWindowOpenHandler(({ url }) => { openOutside(url); return { action: 'deny' }; });
    // the window's own first load goes through will-navigate too: stopping it sent the file to the browser
    opened.webContents.on('will-navigate', (event, url) => {
      if (isAttachment(url)) return;
      event.preventDefault();
      openOutside(url);
    });
  });
  contents.on('will-navigate', (event, url) => {
    if (url.startsWith(`${address}/`) || url === address) return;
    event.preventDefault();
    openOutside(url);
  });
}

const CLAUDE_PAGE = /^https:\/\/claude\.ai\//;
const CLAUDE_PARTITION = /^persist:claude-[\w-]+$/;
/** where a webview's page and its sign-in windows may go: claude.ai and the sign-in pages it sends to (Google, Apple) */
const SIGN_IN_PAGE = /^https:\/\/(?:claude\.ai|accounts\.google\.com|accounts\.youtube\.com|appleid\.apple\.com|idmsa\.apple\.com)\//;

/**
 * The pages published on claude.ai, live beside a session (src/command/PagesView.tsx), for every web contents of the
 * app: only Open Space's own page (not a file opened from it) may hold a webview, on claude.ai, in a partition of its
 * own per Claude account (signed in once, kept), with nothing of the app's preload and the web's usual safety. Its page
 * and its sign-in windows stay on claude.ai and its sign-in pages; any other address opens in the browser. It reads as
 * Chrome, which Google's sign-in asks for.
 */
function guardPages(contents: Electron.WebContents) {
  contents.on('will-attach-webview', (event, preferences, params) => {
    const embedder = contents.getURL();
    const ours = (embedder === address || embedder.startsWith(`${address}/`)) && !embedder.startsWith(`${address}/attachments/`);
    if (!ours || !CLAUDE_PAGE.test(params.src) || !CLAUDE_PARTITION.test(params.partition ?? '')) { event.preventDefault(); return; }
    delete preferences.preload;
    delete (preferences as { preloadURL?: string }).preloadURL;
    Object.assign(preferences, {
      nodeIntegration: false, nodeIntegrationInSubFrames: false, contextIsolation: true, sandbox: true, webSecurity: true,
      allowRunningInsecureContent: false, experimentalFeatures: false, webviewTag: false, partition: params.partition,
    });
    session.fromPartition(params.partition).setUserAgent(chromeAgent());
  });
  contents.on('did-attach-webview', (_event, guest) => {
    keepOnSignInPages(guest);
    guest.setWindowOpenHandler(({ url }) => {
      if (!SIGN_IN_PAGE.test(url)) { openOutside(url); return { action: 'deny' }; }
      const parent = BrowserWindow.fromWebContents(contents) ?? undefined;
      return { action: 'allow', overrideBrowserWindowOptions: { parent, width: 480, height: 680, autoHideMenuBar: true, backgroundColor: BACKGROUND } };
    });
    guest.on('did-create-window', (popup) => {
      keepOnSignInPages(popup.webContents);
      popup.webContents.setWindowOpenHandler(({ url }) => { openOutside(url); return { action: 'deny' }; });
    });
  });
}

/** A page of claude.ai or a sign-in window: anywhere else, the address opens in the browser and the page stays. */
function keepOnSignInPages(contents: Electron.WebContents) {
  const stay = (event: Electron.Event, url: string) => {
    if (SIGN_IN_PAGE.test(url)) return;
    event.preventDefault();
    openOutside(url);
  };
  contents.on('will-navigate', (event, url) => stay(event, url));
  contents.on('will-redirect', (event, url) => stay(event, url));
}

/** The app's user agent without its Electron and app tokens: Chrome's. */
function chromeAgent(): string {
  return app.userAgentFallback.split(' ').filter((token) => !/^(?!Mozilla|AppleWebKit|Chrome|Safari)[\w.-]+\/[\d.]+$/.test(token)).join(' ');
}

/** The key of a window taken out, from its page's address (/?out=<key>); null for any other address. */
function outKeyOf(url: string): string | null {
  try {
    const parsed = new URL(url);
    const key = parsed.searchParams.get('out');
    return parsed.origin === address && parsed.pathname === '/' && key && OUT_KEY.test(key) ? key : null;
  } catch {
    return null;
  }
}

/** The size the page asked for (window.open's "width=…,height=…"), within reason. */
function sizeOf(features: string) {
  const read = (name: string) => Number(new RegExp(`${name}=(\\d+)`).exec(features)?.[1]) || undefined;
  const width = read('width'), height = read('height');
  return width && height ? { width: Math.min(Math.max(width, 280), 2400), height: Math.min(Math.max(height, 160), 1600) } : undefined;
}

function readOut(): OutSaved {
  try {
    const saved = JSON.parse(readFileSync(outFile, 'utf8')) as Partial<OutSaved>;
    return { open: (saved.open ?? []).filter((key) => OUT_KEY.test(key)), bounds: saved.bounds ?? {}, behind: saved.behind ?? [] };
  } catch {
    return { open: [], bounds: {}, behind: [] };
  }
}

function updateOut(change: (saved: OutSaved) => void) {
  const saved = readOut();
  change(saved);
  try { writeFileSync(outFile, JSON.stringify(saved)); } catch { /* not kept */ }
}

/** Over the other apps, on every desktop and over an app in full screen (a video), or a window like the others. */
function keepOnTop(current: BrowserWindow, onTop: boolean) {
  current.setAlwaysOnTop(onTop, 'floating');
  current.setVisibleOnAllWorkspaces(onTop, { visibleOnFullScreen: onTop });
}

/** A window taken out of Open Space, or the one open already brought forward. It opens where it was last. */
function openOut(key: string, size?: { width: number; height: number }) {
  const existing = outWindows.get(key);
  if (existing) { if (existing.isMinimized()) existing.restore(); existing.show(); existing.focus(); return; }
  const saved = readOut();
  const current = new BrowserWindow({
    ...(size ?? { width: 520, height: 720 }), ...saved.bounds[key], minWidth: 280, minHeight: 160,
    title: 'Atrium', backgroundColor: BACKGROUND, show: false, fullscreenable: false,
    // the page's head carries it (-webkit-app-region in components.css); its own close button closes it
    ...(process.platform === 'darwin' ? { titleBarStyle: 'hidden' as const } : {}),
    ...(process.platform === 'win32' ? { icon: path.join(OUT, 'desktop', 'icon.png') } : {}),
    webPreferences: { contextIsolation: true, sandbox: true, spellcheck: true, plugins: true, webviewTag: true, preload: path.join(OUT, 'desktop', 'preload.cjs') },
  });
  if (process.platform === 'darwin') current.setWindowButtonVisibility(false);
  keepOnTop(current, !saved.behind.includes(key));
  outWindows.set(key, current);
  updateOut((out) => { out.open = [...out.open.filter((each) => each !== key), key]; });
  current.once('ready-to-show', () => current.show());
  current.on('close', () => updateOut((out) => { out.bounds[key] = current.getNormalBounds(); }));
  current.on('closed', () => {
    outWindows.delete(key);
    // quitting, it stays in the list: it opens again at the next launch
    if (!quitting) updateOut((out) => { out.open = out.open.filter((each) => each !== key); });
  });
  guard(current.webContents);
  void current.loadURL(`${address}/?out=${encodeURIComponent(key)}`);
}

/** The window taken out that sent this message (its page itself, not a frame in it). */
function outOf(event: Electron.IpcMainInvokeEvent): [string, BrowserWindow] | undefined {
  return [...outWindows].find(([, current]) => event.sender === current.webContents && event.senderFrame === current.webContents.mainFrame);
}

/** A right click on a picture (one shown large, a sent file opened in its window) offers to save or copy it, as a browser does. */
function offerImageMenu(contents: Electron.WebContents) {
  contents.on('context-menu', (_event, params) => {
    if (params.mediaType !== 'image' || !params.srcURL) return;
    const english = inEnglish();
    Menu.buildFromTemplate([
      { label: english ? 'Save Image As…' : 'Enregistrer l’image sous…', click: () => contents.downloadURL(params.srcURL) },
      { label: english ? 'Copy Image' : 'Copier l’image', click: () => contents.copyImageAt(params.x, params.y) },
    ]).popup();
  });
}

function openOutside(url: string) {
  if (/^https?:\/\//.test(url)) void shell.openExternal(url);
}

function showNotification(title: string, body: string, sessionId: string) {
  if (!Notification.isSupported()) return;
  const notification = new Notification({ title, body, silent: true });
  shown.add(notification);
  if (shown.size > NOTIFICATIONS_KEPT) shown.delete(shown.values().next().value as Notification);
  notification.on('click', () => { shown.delete(notification); openSession(sessionId); });
  notification.on('close', () => shown.delete(notification));
  notification.show();
}

/** That session: its window taken out if it is, else Open Space's window on it. */
function openSession(sessionId: string) {
  const out = outWindows.get(`session:${sessionId}`);
  if (out) { out.show(); out.focus(); return; }
  if (/^[\w-]+$/.test(sessionId)) openLink(`session=${sessionId}`);
}

/**
 * The window, on a link of its page: #session=<id>, #mod=<id>, #browser=<id>:<lane> (see src/App.tsx), which shows
 * that in it; a new window once its page is loaded.
 */
function openLink(hash: string) {
  const fresh = !window;
  showWindow();
  const contents = window?.webContents;
  if (!contents) return;
  const open = () => { void contents.executeJavaScript(`location.hash = ${JSON.stringify(hash)}`); };
  if (fresh || contents.isLoading()) contents.once('did-finish-load', open);
  else open();
}

function createWindowsTray() {
  if (process.platform !== 'win32') return;
  tray = new Tray(nativeImage.createFromPath(path.join(OUT, 'desktop', 'icon.png')).resize({ width: 32, height: 32 }));
  tray.setToolTip('Atrium');
  tray.on('click', () => showWindow());
  tray.on('right-click', () => {
    const english = inEnglish();
    tray?.popUpContextMenu(Menu.buildFromTemplate([
      { label: english ? 'Open Atrium' : 'Ouvrir Atrium', click: () => showWindow() },
      { type: 'separator' },
      { label: english ? 'Quit Atrium' : 'Quitter Atrium', click: () => app.quit() },
    ]));
  });
}

function tell(found: AppUpdate) {
  update = found;
  bridge?.post({ t: 'update', update: found });
}

const lookForUpdate = () => electronUpdater.autoUpdater.checkForUpdates();

/** Looks for a new Open Space when asked from the settings, and tells the page what came of it. */
function checkNow() {
  if (!app.isPackaged) { tell({ state: 'failed', text: 'dev build' }); return; }
  tell({ state: 'checking' });
  lookForUpdate().then(
    (found) => { if (!found?.isUpdateAvailable) tell({ state: 'upToDate' }); },
    (error: unknown) => tell({ state: 'failed', text: error instanceof Error ? error.message : String(error) }),
  );
}

/**
 * Looks for a new Open Space at launch and every hour, and downloads it. It never restarts the app by itself, which
 * would cut every session, nor looks for one while the user turned that off: it installs when the user restarts from the settings, or when they quit the app.
 */
function watchForUpdates() {
  if (!app.isPackaged) return;
  const { autoUpdater } = electronUpdater;
  autoUpdater.logger = null;
  autoUpdater.on('update-available', (info: { version: string }) => tell({ state: 'downloading', version: info.version, percent: 0 }));
  // told at each whole percent, not at every chunk
  autoUpdater.on('download-progress', (progress: { percent: number }) => {
    const percent = Math.floor(progress.percent);
    if (update?.state === 'downloading' && percent > update.percent) tell({ ...update, percent });
  });
  autoUpdater.on('update-downloaded', (info: { version: string }) => tell({ state: 'ready', version: info.version }));
  // an unsigned Mac build cannot be updated in place (Windows can): the error is only logged
  const check = async () => { if (readSettings().autoUpdate !== false) await lookForUpdate().catch((error: unknown) => log(`  !  update: ${error instanceof Error ? error.message : error}`)); };
  void check();
  setInterval(() => { if (update?.state !== 'ready') void check(); }, UPDATE_CHECK_MS);
}

async function start() {
  if (process.platform === 'win32') app.setAppUserModelId('io.github.fantomiald.open-space');
  let pickingFolder = false;
  ipcMain.handle('open-space:pick-folder', async (event) => {
    const owner = window;
    // Only the main app page can open a native dialog, never attachments, subframes or other origins.
    if (process.platform !== 'win32' || config.rootsLocked || !owner || event.sender !== owner.webContents
      || event.senderFrame !== owner.webContents.mainFrame || !event.senderFrame.url.startsWith(`${address}/`) || pickingFolder) return null;
    pickingFolder = true;
    try {
      const result = await dialog.showOpenDialog(owner, { properties: ['openDirectory'] });
      return result.canceled ? null : result.filePaths[0] ?? null;
    } finally { pickingFolder = false; }
  });
  ipcMain.handle('open-space:claude-sign-out', async (event, partition: unknown) => {
    const page = event.senderFrame?.url ?? '';
    if (event.senderFrame !== event.sender.mainFrame || !page.startsWith(`${address}/`) || page.startsWith(`${address}/attachments/`)) return;
    if (typeof partition !== 'string' || !CLAUDE_PARTITION.test(partition)) return;
    await session.fromPartition(partition).clearStorageData();
  });
  // a window taken out goes back into Open Space's window (its key gives the link, see openLink)
  ipcMain.handle('open-space:out-back', (event) => {
    const found = outOf(event);
    if (!found) return;
    const [key, current] = found;
    current.close();
    openLink(key.replace(':', '='));
  });
  ipcMain.handle('open-space:out-top', (event, onTop: unknown) => {
    const found = outOf(event);
    if (!found) return false;
    const [key, current] = found;
    if (typeof onTop === 'boolean') {
      keepOnTop(current, onTop);
      updateOut((out) => { out.behind = onTop ? out.behind.filter((each) => each !== key) : [...out.behind.filter((each) => each !== key), key]; });
    }
    return current.isAlwaysOnTop();
  });
  // the title bar and the menus go with the page
  nativeTheme.themeSource = 'dark';
  powerMonitor.on('shutdown', () => { shuttingDown = true; });
  Menu.setApplicationMenu(process.platform === 'win32' ? null : Menu.buildFromTemplate([
    ...(process.platform === 'darwin' ? [{ role: 'appMenu' as const }] : [{ label: 'Atrium', submenu: [{ role: 'quit' as const }] }]),
    { role: 'editMenu' }, { role: 'viewMenu' }, { role: 'windowMenu' },
  ]));
  createWindowsTray();
  showWindow();
  if (await alreadyRunning()) {
    // the bridge started by npm start: same data folder, so same secret
    try {
      page = `${address}/pair?secret=${readFileSync(path.join(config.dataDir, 'secret'), 'utf8').trim()}`;
    } catch {
      showBroken();
      return;
    }
  } else {
    const [found, storage] = await Promise.all([loginPath(), vaultStorage()]);
    try {
      page = await startBridge({ ...process.env, ...(found ? { PATH: found } : {}),
        OPEN_SPACE_VAULT: storage ? vaultFile : '', OPEN_SPACE_VAULT_STORAGE: storage ?? '',
        // packaged, the page is beside the program
        ...(app.isPackaged ? {} : { OFFICE_DIST: path.join(OUT, 'dist') }),
        ...(process.platform === 'win32' ? { OPEN_SPACE_KNOWN_FOLDERS: JSON.stringify([app.getPath('desktop'), app.getPath('documents')]) } : {}),
      });
    } catch {
      showBroken();
      return;
    }
  }
  // the windows taken out at the last quit come back once the page has paired this app with the bridge (its cookie)
  window?.webContents.once('did-finish-load', () => { for (const key of readOut().open) openOut(key); });
  void window?.loadURL(page);
  watchForUpdates();
}

if (!app.requestSingleInstanceLock()) app.quit();
else {
  app.on('second-instance', () => showWindow());
  // the sessions keep running without a window: the Dock icon brings it back
  app.on('window-all-closed', () => { if (process.platform !== 'darwin' && !tray) app.quit(); });
  app.on('activate', () => showWindow());
  // SIGTERM: the bridge closes its sessions (they can be resumed) and saves, then the app quits (see startBridge)
  app.on('before-quit', (event) => {
    if (!bridge) { quitting = true; return; }
    event.preventDefault();
    if (quitting || !agreesToQuit()) return;
    quitting = true;
    bridge.stop();
  });
  app.on('web-contents-created', (_event, contents) => guardPages(contents));
  app.whenReady().then(start).catch((error: unknown) => { log(`  !  ${error instanceof Error ? error.message : error}`); showBroken(); });
}
