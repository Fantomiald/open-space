import assert from 'node:assert/strict';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { after, afterEach, describe, it } from 'node:test';
import type { Reading } from './computer-gate.ts';
import { ComputerWatch, shownName, WATCH_SCRIPT, watchCommand } from './computer-watch.ts';

const dir = mkdtempSync(path.join(tmpdir(), 'computer-watch-'));
const watches: ComputerWatch[] = [];
after(() => rmSync(dir, { recursive: true, force: true }));
afterEach(() => { for (const watch of watches.splice(0)) watch.stop(); });

const READING: Reading = {
  at: 1000,
  pointer: { x: 10, y: 20 },
  front: { pid: 7, bundleId: 'com.apple.TextEdit', name: 'TextEdit' },
  windows: [{ id: 41, pid: 7, bundleId: 'com.apple.TextEdit', owner: 'TextEdit', layer: 0, bounds: { x: 0, y: 30, width: 400, height: 300 } }],
  usable: [{ x: 0, y: 30, width: 1800, height: 1000 }],
  secure: false,
};
const LINE = JSON.stringify(READING);

let programs = 1;
/** A watch whose program is this node code, and every reading it has called back with. */
function watching(code: string) {
  const file = path.join(dir, `watch-${programs}.mjs`);
  programs += 1;
  // `out` writes to the standard output; the program stays until it is killed
  writeFileSync(file, `const out = (text, then) => process.stdout.write(text, then);\nsetInterval(() => {}, 1000);\n${code}\n`);
  const seen: (Reading | null)[] = [];
  const watch = new ComputerWatch((reading) => seen.push(reading), { ...process.env, OFFICE_COMPUTER_WATCH: file });
  watches.push(watch);
  watch.start();
  return { watch, seen };
}

async function until(done: () => boolean): Promise<void> {
  const limit = Date.now() + 5000;
  while (!done()) {
    assert.ok(Date.now() < limit, 'timed out');
    await new Promise((resolve) => setTimeout(resolve, 10));
  }
}
const alive = (pid: number) => { try { return process.kill(pid, 0); } catch { return false; } };

describe('computer watch', () => {
  it('turns each line into a reading, and keeps the password field name of the first one', async () => {
    const first = JSON.stringify({ ...READING, secureName: 'champ de texte sécurisé' });
    const second = { ...READING, at: 1200, front: null };
    const output = [first, JSON.stringify(second), ''].join('\n');
    const { watch, seen } = watching(`out(${JSON.stringify(output)});`);
    await until(() => seen.length === 2);
    assert.deepEqual(seen, [READING, second]);
    assert.deepEqual(watch.last(), second);
    assert.equal(watch.secureName(), 'champ de texte sécurisé');
  });

  it('puts a line cut in two back together', async () => {
    const half = LINE.length / 2;
    const [start, rest] = [LINE.slice(0, half), `${LINE.slice(half)}\n`].map((part) => JSON.stringify(part));
    const { seen } = watching(`out(${start}); setTimeout(() => out(${rest}), 50);`);
    await until(() => seen.length === 1);
    assert.deepEqual(seen, [READING]);
  });

  it('gives null for a line it cannot read', async () => {
    const broken = [
      'not json', '{}', JSON.stringify({ ...READING, secure: 0 }), JSON.stringify({ ...READING, pointer: { x: 1 } }),
      JSON.stringify({ ...READING, front: { pid: 7 } }), JSON.stringify({ ...READING, windows: [{ pid: 7 }] }),
      JSON.stringify({ ...READING, usable: null }),
      JSON.stringify({ ...READING, windows: [{ ...READING.windows[0], id: undefined }] }),
    ];
    const { watch, seen } = watching(`out(${JSON.stringify([LINE, ...broken, ''].join('\n'))});`);
    await until(() => seen.length === broken.length + 1);
    assert.deepEqual(seen.slice(1), broken.map(() => null));
    assert.equal(watch.last(), null);
  });

  it('gives null once the process is dead', async () => {
    const output = JSON.stringify(`${LINE}\n`);
    const { watch, seen } = watching(`out(${output}, () => process.exit(1));`);
    await until(() => seen.length === 2);
    assert.deepEqual(seen, [READING, null]);
    assert.equal(watch.last(), null);
  });

  it('gives null when the program cannot be started', async () => {
    const seen: (Reading | null)[] = [];
    const watch = new ComputerWatch((reading) => seen.push(reading), { OFFICE_COMPUTER_WATCH: path.join(dir, 'absent') });
    watch.start();
    await until(() => seen.length === 1);
    assert.equal(watch.last(), null);
  });

  it('leaves no process once stopped, calls back no more, and starts again', async () => {
    const { watch, seen } = watching(
      `setInterval(() => out(JSON.stringify({ ...${LINE}, at: process.pid, secureName: 'secure' }) + '\\n'), 5);`,
    );
    watch.start(); // already running: no second process
    await until(() => seen.length > 2);
    assert.equal(new Set(seen.map((reading) => reading?.at)).size, 1);
    const pid = seen[0]!.at;
    watch.stop();
    const count = seen.length;
    assert.equal(watch.last(), null);
    assert.equal(watch.secureName(), '');
    await until(() => !alive(pid));
    assert.equal(seen.length, count);
    watch.start();
    await until(() => watch.last() !== null);
    assert.notEqual(watch.last()!.at, pid);
  });

  it('runs its script with osascript unless another program is named', () => {
    assert.deepEqual(watchCommand({}), ['/usr/bin/osascript', ['-l', 'JavaScript', '-e', WATCH_SCRIPT]]);
    assert.deepEqual(watchCommand({ OFFICE_COMPUTER_WATCH: '/x/fake' }), ['/x/fake', []]);
    assert.deepEqual(watchCommand({ OFFICE_COMPUTER_WATCH: '/x/fake.mjs' }), [process.execPath, ['/x/fake.mjs']]);
  });
});

// The script itself runs here against a made up macOS, under node: nothing on this computer is read.
describe('computer watch script', () => {
  const TITLE = 'a window title';

  /** What the script finds in place of macOS. It ends after `ticks` waits, and notes each app it looked up in `looked`. */
  const madeUpMac = (ticks: number, looked: string) => `
const { appendFileSync, writeSync } = process.getBuiltinModule('node:fs');
Date.now = () => 1000;
const appOf = (pid) => (pid === 7
  ? { isNil: () => false, processIdentifier: 7, bundleIdentifier: 'com.apple.TextEdit', localizedName: 'TextEdit' }
  : { isNil: () => true });
const rect = ([x, y, width, height]) => ({ origin: { x, y }, size: { width, height } });
const screen = (frame, visible) => ({ frame: rect(frame), visibleFrame: rect(visible) });
const screens = [screen([0, 0, 1800, 1169], [0, 80, 1800, 1050]), screen([1800, 169, 1000, 1000], [1800, 169, 1000, 975])];
const windowInfo = (pid, owner) => ({
  kCGWindowNumber: pid * 10, kCGWindowOwnerPID: pid, kCGWindowOwnerName: owner, kCGWindowName: ${JSON.stringify(TITLE)}, kCGWindowLayer: 0,
  kCGWindowBounds: { X: 1, Y: 2, Width: 3, Height: 4 },
});
let left = ${ticks};
// $('text') gives an object with NSString's methods
const $ = Object.assign((value = '') => ({ toString: () => value, dataUsingEncoding: () => value }), {
  NSFileHandle: { fileHandleWithStandardOutput: { writeData: (data) => writeSync(1, data) } },
  NSUTF8StringEncoding: 4,
  NSRunningApplication: {
    runningApplicationWithProcessIdentifier: (pid) => { appendFileSync(${JSON.stringify(looked)}, pid + ' '); return appOf(pid); },
  },
  NSWorkspace: { sharedWorkspace: { frontmostApplication: appOf(7) } },
  NSScreen: { screens: { count: screens.length, objectAtIndex: (index) => screens[index] } },
  NSAccessibilityRoleDescription: (role, subrole) => role + '/' + subrole,
  NSRunLoop: { currentRunLoop: { runUntilDate: () => { left -= 1; if (left === 0) process.exit(0); } } },
  NSDate: { dateWithTimeIntervalSinceNow: (seconds) => seconds },
  IsSecureEventInputEnabled: () => true,
  CGEventCreate: () => ({}),
  CGEventGetLocation: () => ({ x: 5, y: 6 }),
  CGWindowListCopyWindowInfo: () => [windowInfo(7, 'TextEdit'), windowInfo(9, 'Window Server')],
});
const same = (value) => value;
const ObjC = { import: same, bindFunction: same, unwrap: same, deepUnwrap: same, castRefToObject: same };
`;

  it('writes one reading a line, which the watch reads, and never a window title', async () => {
    const looked = path.join(dir, 'looked');
    // in a block: the script has names of its own
    const { seen } = watching(`${madeUpMac(3, looked)}{${WATCH_SCRIPT}}`);
    await until(() => seen.length === 4);
    assert.deepEqual(seen.slice(0, 3), Array(3).fill({
      at: 1000,
      pointer: { x: 5, y: 6 },
      front: { pid: 7, bundleId: 'com.apple.TextEdit', name: 'TextEdit' },
      windows: [
        { id: 70, pid: 7, bundleId: 'com.apple.TextEdit', owner: 'TextEdit', layer: 0, bounds: { x: 1, y: 2, width: 3, height: 4 } },
        { id: 90, pid: 9, bundleId: '', owner: 'Window Server', layer: 0, bounds: { x: 1, y: 2, width: 3, height: 4 } },
      ],
      // NSScreen counts from the bottom of the main screen, the windows from its top
      usable: [{ x: 0, y: 39, width: 1800, height: 1050 }, { x: 1800, y: 25, width: 1000, height: 975 }],
      secure: true,
    }));
    assert.doesNotMatch(WATCH_SCRIPT, /kCGWindowName/);
    assert.ok(!JSON.stringify(seen).includes(TITLE));
    // a bundle id is kept while the app is on screen; one macOS did not give is asked again
    assert.equal(readFileSync(looked, 'utf8'), '7 9 9 9 ');
  });

  it('gives the password field name of this Mac with its first line', async () => {
    const { watch, seen } = watching(`${madeUpMac(-1, path.join(dir, 'looked-again'))}
let written = 0;
$.NSRunLoop.currentRunLoop.runUntilDate = () => { written += 1; if (written === 2) for (;;); };
{${WATCH_SCRIPT}}`);
    await until(() => seen.length === 2);
    assert.equal(watch.secureName(), 'AXTextField/AXSecureTextField');
  });
});

describe('the name of an app on its card', () => {
  const slack = { bundleId: 'com.tinyspeck.slackmacgap', name: 'Slack' };
  it('is the one macOS opens, in the words of this Mac', () => {
    assert.equal(shownName({ bundleId: 'com.apple.calculator', name: 'Calculator' }, [['Calculatrice', 'Calculator']]), 'Calculatrice');
  });
  it('says every app that bears the same identifier', () => {
    assert.equal(shownName({ ...slack, name: 'Calculator' }, [['Slack', 'Slack']]), 'Slack / Calculator');
    assert.equal(shownName({ ...slack, name: 'Calculator' }, [['Calculator', 'Calculator'], ['Slack', 'Slack']]), 'Calculator / Slack');
    assert.equal(shownName(slack, ['a', 'b', 'c', 'd', 'e'].map((name) => [name, name] as const)), 'a / Slack / b / c…');
  });
  it('adds the identifier when macOS says nothing', () => {
    assert.equal(shownName(slack, []), 'Slack (com.tinyspeck.slackmacgap)');
  });
});
