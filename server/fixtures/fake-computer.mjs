// Stands in for Peekaboo and for the watcher, so that computer use is tried without touching this Mac. Set
// OFFICE_COMPUTER_DRIVER and OFFICE_COMPUTER_WATCH to this file, and FAKE_COMPUTER to a folder of your own.
//   mcp ...            the driver: MCP over stdio, each action added to $FAKE_COMPUTER/actions.jsonl
//   open ...           /usr/bin/open: only recorded
//   permissions ...    `peekaboo permissions request`: only recorded
//   no argument        the watcher: a reading of the screen every 200 ms, the pointer following the last click or move
// $FAKE_COMPUTER/screen.json changes the screen, read again each time: { front, windows, usable, secure,
// permissions: { screen, accessibility }, hang: true (no call is answered), die: true (both programs end),
// cut: 'truncated' or 'incomplete' (the element list stops short, said only in the text), ignoresHome: true }. A window with
// unreadable: true is none for Accessibility (an app's suggestion bubble), and a look at it fails; with unreadable: 'once',
// only the first one does.
// Like Peekaboo, each look keeps a copy of the capture under <home>/.peekaboo/snapshots, where <home> is
// CFFIXED_USER_HOME, or $FAKE_COMPUTER/account with ignoresHome, and a click needs that copy.
// The driver writes its pid, arguments and environment to $FAKE_COMPUTER/driver.json.
// The answers have the shape of Peekaboo 4.11.0's (docs/MCP.md and its tools' source), and its rules: a click or a key
// whose effect it cannot know is an error without accept_dispatched, and typing and scrolling are always one.
import { spawn } from 'node:child_process';
import { randomBytes } from 'node:crypto';
import { appendFileSync, existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { crc32, deflateSync } from 'node:zlib';

const folder = process.env.FAKE_COMPUTER;
if (!folder) throw new Error('FAKE_COMPUTER names the folder of the fake screen');
const inFolder = (name) => path.join(folder, name);

const DEFAULTS = {
  front: { pid: 501, bundleId: 'com.apple.TextEdit', name: 'TextEdit' },
  windows: [{ id: 41, pid: 501, bundleId: 'com.apple.TextEdit', owner: 'TextEdit', layer: 0, bounds: { x: 100, y: 100, width: 800, height: 600 } }],
  usable: [{ x: 0, y: 25, width: 1440, height: 875 }],
  secure: false,
  permissions: { screen: true, accessibility: true },
  hang: false,
  die: false,
  cut: null,
  ignoresHome: false,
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

const stored = (snapshot) => {
  const home = !screen().ignoresHome && process.env.CFFIXED_USER_HOME;
  return path.join(home || inFolder('account'), '.peekaboo', 'snapshots', snapshot);
};

/** The captures taken, to map the pixels of a click back to the screen. */
const captures = new Map();

const text = (value) => ({ type: 'text', text: value });
const done = (message, meta) => ({ content: [text(message)], _meta: meta });
const failed = (message, meta) => ({ isError: true, content: [text(message)], _meta: meta });
const unverified = (state) => ({ state, effect: 'unverifiable', mutation_dispatched: true, retry_safe: false });
const refused = (message) => failed(message, { state: 'refused', effect: 'refused', mutation_dispatched: false, retry_safe: true });

/** the windows a look failed at */
const misread = new Set();

function see(args) {
  const now = screen();
  const window = now.windows.find((each) => each.id === args.window_id) ?? now.windows[0];
  if (window.unreadable === true || (window.unreadable === 'once' && !misread.has(window.id))) {
    misread.add(window.id);
    return failed('Failed to capture UI state: Warning: AX tree incomplete at incomplete accessibility read. Retry once to obtain a fresh observation.', {});
  }
  const size = { width: Math.round(window.bounds.width / 2), height: Math.round(window.bounds.height / 2) };
  const image = picture(size.width, size.height);
  if (args.path) writeFileSync(args.path, image);
  const snapshot = `ps1_${randomBytes(16).toString('hex')}`;
  captures.set(snapshot, { bounds: window.bounds, size });
  mkdirSync(stored(snapshot), { recursive: true });
  writeFileSync(path.join(stored(snapshot), 'raw.png'), image);
  writeFileSync(path.join(stored(snapshot), 'snapshot.json'), '{}');
  // the words of DetectionTruncationInfo.remediationMessage
  const warning = now.cut ? `\nElements found: 1\n${'Selection: none\n'.repeat(60)}\nWarning: AX tree ${now.cut} at depth 12.` : '';
  const elements = [{ id: 'B1', role: 'button', ax_role: 'AXButton', role_description: 'button', label: 'Save', bounds: { x: window.bounds.x + 10, y: window.bounds.y + 10, width: 80, height: 24 }, is_actionable: true }];
  if (now.secure) elements.push({ id: 'T1', role: 'textField', ax_role: 'AXTextField', role_description: 'secure text field', bounds: { x: window.bounds.x + 10, y: window.bounds.y + 50, width: 200, height: 24 }, is_actionable: true });
  return {
    content: [text(`UI State Captured\nSnapshot ID: ${snapshot}\nApplication: ${now.front?.name}${warning}`), { type: 'image', data: image.toString('base64'), mimeType: 'image/png' }],
    _meta: {
      snapshot_id: snapshot,
      coordinate_context: { version: 1, reference_id: snapshot, logical_space: 'global_display_points', origin: 'top_left', logical_bounds: window.bounds, delivered_image_size: size },
      ui_elements: elements,
    },
  };
}

const point = (value) => {
  const [x, y] = String(value).split(',').map(Number);
  return { x, y };
};

function click(args) {
  if (args.coordinate_space === 'image_pixels' && !args.coordinate_reference) return refused('image_pixels coordinates require coordinate_reference from see.');
  const capture = captures.get(args.coordinate_reference);
  if (!capture || !existsSync(path.join(stored(args.coordinate_reference), 'snapshot.json'))) return refused('The click snapshot is unavailable. Run see again before clicking.');
  const at = point(args.coords);
  const onScreen = { x: capture.bounds.x + (at.x * capture.bounds.width) / capture.size.width, y: capture.bounds.y + (at.y * capture.bounds.height) / capture.size.height };
  record({ tool: 'click', args, at: onScreen });
  return args.accept_dispatched ? done('Clicked', unverified('dispatched_unverified')) : failed('Click did not confirm any change.', unverified('dispatched_unverified'));
}

function permissions() {
  const { screen: recording, accessibility } = screen().permissions;
  const meta = { permission_snapshot_available: true, screen_recording: recording, accessibility, event_synthesizing: accessibility, required_permissions_granted: recording && accessibility };
  return meta.required_permissions_granted ? done('macOS Permissions Status', meta) : failed('macOS Permissions Status', meta);
}

function call(name, args) {
  if (name === 'permissions') return permissions();
  if (name === 'click') return click(args);
  record(name === 'move' ? { tool: name, args, at: point(args.to) } : { tool: name, args });
  if (name === 'see') return see(args);
  if (name === 'type' || name === 'scroll') return failed(`${name} did not confirm any change at its destination.`, unverified('indeterminate'));
  if (name === 'press') return args.accept_dispatched ? done('Pressed', unverified('dispatched_unverified')) : failed('Raw chord did not return a confirmed outcome.', unverified('dispatched_unverified'));
  return done('Moved', {});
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
  if (now.hang) {
    // a helper of its own, which only a signal to the whole group ends
    const helper = spawn(process.execPath, ['-e', 'setInterval(() => {}, 1000)'], { stdio: 'ignore' });
    started(helper.pid);
    return;
  }
  send({ jsonrpc: '2.0', id, result: call(params.name, params.arguments ?? {}) });
}

const started = (helper) => writeFileSync(inFolder('driver.json'), JSON.stringify({ pid: process.pid, helper, args: process.argv.slice(2), env: process.env }));

function drive() {
  started(null);
  // lines end at \n only, as for Peekaboo: node:readline would cut a text at U+2028
  let rest = '';
  process.stdin.setEncoding('utf8').on('data', (chunk) => {
    const lines = `${rest}${chunk}`.split('\n');
    rest = lines.pop();
    for (const line of lines) answer(JSON.parse(line));
  }).on('end', () => process.exit(0));
}

/** Where the last click or move left the pointer. */
function pointer() {
  try {
    const actions = readFileSync(inFolder('actions.jsonl'), 'utf8').trim().split('\n').map((line) => JSON.parse(line));
    return actions.findLast((action) => action.at)?.at ?? { x: 0, y: 0 };
  } catch {
    return { x: 0, y: 0 };
  }
}

function watch() {
  let first = true;
  const tick = () => {
    const { front, windows, usable, secure, die } = screen();
    if (die) process.exit(1);
    // stamped a little in the past: on Windows the clock of this process can be a few ms ahead of the reader's, and
    // a reading from the future is refused as stale
    send({ at: Date.now() - 20, pointer: pointer(), front, windows, usable, secure, ...(first ? { secureName: 'secure text field' } : {}) });
    first = false;
  };
  tick();
  setInterval(tick, 200);
}

const [mode, ...rest] = process.argv.slice(2);
if (mode === 'mcp') drive();
else if (mode === 'open' || mode === 'permissions') record({ tool: mode, args: rest, env: process.env });
else watch();
