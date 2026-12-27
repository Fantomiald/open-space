// What native/package/ci/windows.ts calls lost when the new installer has gone over the published app.
import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { type TestContext, test } from 'node:test';
import { carried, inUse, keep, lay, losses } from '../package/ci/windows.ts';

/** The folders of an installed app: what Electron writes, and what the server keeps. */
function installed(context: TestContext) {
  const root = mkdtempSync(path.join(os.tmpdir(), 'snowkite-ci-test-'));
  context.after(() => rmSync(root, { recursive: true, force: true }));
  const userData = path.join(root, 'open-space'), office = path.join(root, 'office');
  const write = (file: string, content: string) => {
    mkdirSync(path.dirname(path.join(root, file)), { recursive: true });
    writeFileSync(path.join(root, file), content);
  };
  write('open-space/window.json', '{"width":1280}');
  write('open-space/Local Storage/leveldb/000008.log', 'made up');
  write('open-space/keys-vault.json', '{}');
  write('office/sessions.json', JSON.stringify({ version: 1, sessions: [{ id: 'a' }, { id: 'b' }] }));
  write('office/logs/a.jsonl', '{"seq":1}\n');
  return { userData, office, write, remove: (file: string) => rmSync(path.join(root, file)) };
}

test('nothing is lost when the folders stay, the logs grow and the keys are sealed again', (context) => {
  const { userData, office, write } = installed(context);
  const kept = keep(userData, office);
  write('open-space/keys-vault.json', '{"sealed":true}');
  write('open-space/Local State', '{}');
  write('office/logs/a.jsonl', '{"seq":1}\n{"seq":2}\n');
  write('office/sessions.json', JSON.stringify({ version: 1, sessions: [{ id: 'b' }, { id: 'a' }, { id: 'c' }] }));
  assert.deepEqual(losses(kept, userData, office), []);
});

test('a file of the installed app that is changed or gone is told', (context) => {
  const { userData, office, write, remove } = installed(context);
  const kept = keep(userData, office);
  write('open-space/window.json', '{"width":1}');
  remove('open-space/Local Storage/leveldb/000008.log');
  remove('open-space/keys-vault.json');
  assert.deepEqual(losses(kept, userData, office).sort(), [
    "the installed app's folder: Local Storage/leveldb/000008.log is gone",
    "the installed app's folder: keys-vault.json is gone",
    "the installed app's folder: window.json was changed",
  ]);
});

test('a session or a line of a conversation that is gone is told', (context) => {
  const { userData, office, write } = installed(context);
  const kept = keep(userData, office);
  write('office/sessions.json', JSON.stringify({ version: 1, sessions: [{ id: 'a' }] }));
  write('office/logs/a.jsonl', '{"seq":9}\n{"seq":10}\n');
  assert.deepEqual(losses(kept, userData, office), ['the session b is gone', 'the conversation logs/a.jsonl no longer starts as it did']);
});

test('a folder that was emptied loses everything it had', (context) => {
  const { userData, office } = installed(context);
  const kept = keep(userData, office);
  rmSync(userData, { recursive: true });
  rmSync(office, { recursive: true });
  const told = losses(kept, userData, office);
  assert.equal(told.length, 6, told.join('\n'));
});

test('a made up folder with nothing in it is refused, so that an empty comparison never passes', (context) => {
  const { userData, office } = installed(context);
  rmSync(userData, { recursive: true });
  assert.throws(() => keep(userData, office), /nothing to compare/);
});

test('the published app is seen in its folder, whether it is the Electron one or the native one', (context) => {
  const { userData, write } = installed(context);
  const native = path.join(path.dirname(userData), 'Snowkite');
  assert.equal(inUse(userData, native), false, 'only what the step put there');
  write('Snowkite/preferences.json', JSON.stringify({ 'poste:listWidth': 320, 'poste:sound': false }));
  assert.equal(inUse(userData, native), true, 'the native app writes no Local State when it starts');
  rmSync(native, { recursive: true });
  write('open-space/Local State', '{}');
  assert.equal(inUse(userData, native), true);
});

test('what the new app did not carry over is told, a folder it never made included', (context) => {
  const { userData, write } = installed(context);
  const native = path.join(path.dirname(userData), 'Snowkite');
  assert.deepEqual(carried(native), [String.raw`nothing was carried over: no preferences.json in %APPDATA%\Snowkite`]);
  write('Snowkite/preferences.json', JSON.stringify({ 'poste:listWidth': 320 }));
  assert.deepEqual(carried(native), ['poste:sound is undefined, not false']);
});

test('the folder of the published app is laid from the made up data', (context) => {
  const root = mkdtempSync(path.join(os.tmpdir(), 'snowkite-ci-test-'));
  context.after(() => rmSync(root, { recursive: true, force: true }));
  lay(path.join(root, 'open-space'));
  const read = (file: string) => readFileSync(path.join(root, 'open-space', file), 'utf8');
  assert.match(read('Local Storage/leveldb/CURRENT'), /^MANIFEST-/);
  assert.equal(JSON.parse(read('window.json')).width, 1280);
});
