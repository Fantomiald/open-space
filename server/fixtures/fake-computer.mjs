// Stands in for Cua Driver and for the watcher, so that computer use is tried without touching this Mac. Set
// OFFICE_COMPUTER_DRIVER and OFFICE_COMPUTER_WATCH to this file, and FAKE_COMPUTER to a folder of your own.
//   mcp ...            the driver: MCP over stdio, each action added to $FAKE_COMPUTER/actions.jsonl
//   start, show, corner, open, permissions ...    macOS's own programs: only recorded
//   no argument        the watcher: a reading of the screen every 200 ms
// $FAKE_COMPUTER/screen.json changes the screen, read again each time: { front, windows, offScreen, secure, idleMs, elements,
// electron: true (a scroll is done but said refused), permissions: { screen, accessibility }, hang: true (no call of the agent's driver is answered), die: true (both programs end), cut: true (the
// element list stops short), password: true (the window holds a password field) }. A look at a window with
// unreadable: true fails; with unreadable: 'once', only the first one does.
// The driver writes its pid, arguments and environment to $FAKE_COMPUTER/driver.json.
import { spawn } from 'node:child_process';
import { randomBytes } from 'node:crypto';
import { appendFileSync, readFileSync, renameSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { crc32, deflateSync } from 'node:zlib';

const folder = process.env.FAKE_COMPUTER;
if (!folder) throw new Error('FAKE_COMPUTER names the folder of the fake screen');
const inFolder = (name) => path.join(folder, name);

const DEFAULTS = {
  front: { pid: 900, bundleId: 'com.example.editor', name: 'Editor' },
  windows: [{ id: 41, pid: 501, bundleId: 'com.apple.TextEdit', owner: 'TextEdit', layer: 0, bounds: { x: 100, y: 100, width: 800, height: 600 } }],
  offScreen: [],
  secure: false,
  idleMs: 60_000,
  elements: [],
  password: false,
  electron: false,
  permissions: { screen: true, accessibility: true },
  hang: false,
  die: false,
  cut: false,
};

function screen() {
  try { return { ...DEFAULTS, ...JSON.parse(readFileSync(inFolder('screen.json'), 'utf8')) }; } catch { return DEFAULTS; }
}

const record = (action) => appendFileSync(inFolder('actions.jsonl'), `${JSON.stringify(action)}\n`);
const send = (message) => process.stdout.write(`${JSON.stringify(message)}\n`);

/** A grey PNG, half the size of the window in each direction. */
function picture(width, height) {
  const chunk = (type, data) => {
    const body = Buffer.concat([Buffer.from(type), data]);
    const framed = Buffer.alloc(body.length + 8);
    framed.writeUInt32BE(data.length, 0);
    body.copy(framed, 4);
    framed.writeUInt32BE(crc32(body), body.length + 4);
    return framed;
  };
  const header = Buffer.alloc(13);
  header.writeUInt32BE(width, 0);
  header.writeUInt32BE(height, 4);
  header[8] = 8; // bits per sample, grey
  const rows = Buffer.alloc((width + 1) * height, 0xc0);
  for (let row = 0; row < height; row += 1) rows[row * (width + 1)] = 0;
  return Buffer.concat([Buffer.from('89504e470d0a1a0a', 'hex'), chunk('IHDR', header), chunk('IDAT', deflateSync(rows)), chunk('IEND', Buffer.alloc(0))]);
}

const text = (value) => ({ type: 'text', text: value });
const done = (message, structuredContent = {}) => ({ content: [text(message)], structuredContent });
const refused = (message, code) => ({ isError: true, content: [text(message)], structuredContent: { code, effect: 'refused' } });

/** the windows a look failed at */
const misread = new Set();
/** the last snapshot and picture of each session of the driver */
const last = new Map();
let snapshots = 0;

function windowState(args) {
  const now = screen();
  const window = [...now.windows, ...now.offScreen].find((each) => each.id === args.window_id);
  if (!window) return refused(`window_id ${args.window_id} is not a live window`, 'window_id_not_found');
  if (window.unreadable === true || (window.unreadable === 'once' && !misread.has(window.id))) {
    misread.add(window.id);
    return refused('The window has no accessibility tree.', 'window_unreadable');
  }
  snapshots += 1;
  const snapshot = `s${String(snapshots).padStart(8, '0')}`;
  const size = { width: Math.round(window.bounds.width / 2), height: Math.round(window.bounds.height / 2) };
  const rows = [
    { role: 'AXWindow', title: 'Untitled', actions: ['AXRaise'], screenshot_frame: { x: 0, y: 0, w: size.width, h: size.height } },
    { role: 'AXButton', label: 'Save', actions: ['AXPress'], screenshot_frame: { x: 10, y: 10, w: 40, h: 20 } },
    { role: 'AXStaticText', label: 'Draft', actions: [], screenshot_frame: { x: 60, y: 10, w: 40, h: 20 } },
    { role: 'AXTextField', label: 'Name', value: 'Ada', actions: [], screenshot_frame: { x: 10, y: 40, w: 100, h: 20 } },
    ...now.elements,
    ...(now.password ? [{ role: 'AXTextField', subrole: 'AXSecureTextField', label: 'Code', actions: ['AXPress'], screenshot_frame: { x: 10, y: 70, w: 100, h: 20 } }] : []),
  ];
  const elements = rows.map((row, index) => ({ element_index: index, element_token: `${snapshot}:${index}`, enabled: true, ...row }));
  const capture = `capture_${randomBytes(8).toString('hex')}`;
  last.set(args.session, { snapshot, capture });
  const data = { pid: window.pid, window_id: window.id, elements, truncated: now.cut, snapshot_id: snapshot };
  if (args.include_screenshot === false) return done('Elements', data);
  return {
    content: [text('Window'), { type: 'image', data: picture(size.width, size.height).toString('base64'), mimeType: 'image/png' }],
    structuredContent: { ...data, capture_id: capture, screenshot_width: size.width, screenshot_height: size.height },
  };
}

function act(name, args) {
  const seen = last.get(args.session);
  if (args.element_token && !args.element_token.startsWith(`${seen?.snapshot}:`)) return refused('stale element token', 'stale_element_token');
  if (args.capture_id && args.capture_id !== seen?.capture) return refused('capture id is unknown', 'capture_not_found');
  record({ tool: name, args });
  if (name === 'scroll' && screen().electron) return refused('Background scroll is unavailable for this window', 'background_unavailable');
  return done(`Sent, effect not verified: ${name}`, { effect: 'unverifiable', delivery: { mode: 'background' } });
}

function permissions() {
  const { screen: recording, accessibility } = screen().permissions;
  return done('Permissions', { screen_recording: recording, accessibility });
}

const processOf = (bundleId) => [...screen().windows, ...screen().offScreen].find((each) => each.bundleId === bundleId)?.pid;

function launch(args) {
  record({ tool: 'launch_app', args });
  return done('Launched', { pid: processOf(args.bundle_id) ?? 777 });
}

/** where the windows were moved, and the agent's screen, kept in files: each driver of a test sees them */
const kept = (name, value) => { try { return JSON.parse(readFileSync(inFolder(name), 'utf8')); } catch { return value; } };
const AGENT_SCREEN = { display_id: 9, x: 5000, y: 5000, width: 1920, height: 1200 };
let agentScreen = false;

function display({ action }) {
  if (action === 'create') agentScreen = true;
  if (action === 'remove') agentScreen = false;
  if (action !== 'list') record({ tool: 'agent_display', args: { action } });
  return done('Displays', action === 'list' ? { displays: agentScreen ? [AGENT_SCREEN] : [] } : AGENT_SCREEN);
}

function setFrame({ window_id, x, y, width, height }) {
  record({ tool: 'set_window_frame', args: { window_id, x, y, width, height } });
  writeFileSync(inFolder('frames.json'), JSON.stringify({ ...kept('frames.json', {}), [window_id]: { x, y, width, height } }));
  return done('Moved');
}

function call(name, args) {
  if (name === 'agent_display') return display(args);
  if (name === 'set_window_frame') return setFrame(args);
  if (name === 'check_permissions') return permissions();
  if (name === 'launch_app') return launch(args);
  if (name === 'list_windows') {
    return done('Windows', { windows: [...screen().windows, ...screen().offScreen].filter((each) => each.pid === args.pid).map(({ id, ...each }) => ({ title: each.owner, ...each, bounds: kept('frames.json', {})[id] ?? each.bounds, window_id: id })) });
  }
  if (name !== 'get_window_state') return act(name, args);
  record({ tool: name, args });
  return windowState(args);
}

/** What the driver does at a call, when screen.json does not make it hang or die. */
function answer({ id, method, params }) {
  if (method === 'initialize') {
    send({ jsonrpc: '2.0', id, result: { protocolVersion: params.protocolVersion, capabilities: { tools: {} }, serverInfo: { name: 'fake-computer', version: '1' } } });
    return;
  }
  if (method !== 'tools/call') return;
  const now = screen();
  if (now.die) process.exit(1);
  if (now.hang && ownFile === 'driver.json') {
    // a helper of its own, which only a signal to the whole group ends
    const helper = spawn(process.execPath, ['-e', 'setInterval(() => {}, 1000)'], { stdio: 'ignore' });
    started(helper.pid);
    return;
  }
  send({ jsonrpc: '2.0', id, result: call(params.name, params.arguments ?? {}) });
}

const alive = (pid) => { try { return process.kill(pid, 0); } catch { return false; } };
const before = kept('driver.json', {}).pid;
/** the agent's driver starts first: the one of the windows, started while it runs, has a file of its own */
const ownFile = before && before !== process.pid && alive(before) ? 'driver-of-windows.json' : 'driver.json';
const started = (helper) => {
  const whole = inFolder(`${ownFile}.${process.pid}`);
  writeFileSync(whole, JSON.stringify({ pid: process.pid, helper, args: process.argv.slice(2), env: process.env }));
  renameSync(whole, inFolder(ownFile));
};

function drive() {
  started(null);
  // lines end at \n only: node:readline would cut a text at U+2028
  let rest = '';
  process.stdin.setEncoding('utf8').on('data', (chunk) => {
    const lines = `${rest}${chunk}`.split('\n');
    rest = lines.pop();
    for (const line of lines) answer(JSON.parse(line));
  }).on('end', () => process.exit(0));
}

function watch() {
  const tick = () => {
    const { front, windows, secure, idleMs, die } = screen();
    if (die) process.exit(1);
    // stamped a little in the past: on Windows the clock of this process can be a few ms ahead of the reader's, and
    // a reading from the future is refused as stale
    send({ at: Date.now() - 20, front, windows, secure, idleMs });
  };
  tick();
  setInterval(tick, 200);
}

const [mode, ...rest] = process.argv.slice(2);
if (mode === 'mcp') drive();
else if (mode === 'start') {
  record({ tool: mode, args: rest, env: process.env });
  process.stdout.write(String(processOf(rest[0]) ?? ''));
} else if (mode === 'show' || mode === 'corner' || mode === 'open' || mode === 'permissions') record({ tool: mode, args: rest, env: process.env });
else watch();
