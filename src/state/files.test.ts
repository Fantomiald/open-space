import assert from 'node:assert/strict';
import { beforeEach, describe, it } from 'node:test';
import type { ClientMessage } from '../../shared/protocol.ts';
import { EMPTY_EXPLORER, fileAfter, fileKind, movePaths, previewOf, previewUrl, treeRows, useFiles, type OpenFile } from './files.ts';
import { useSessions } from './sessions.ts';

const opened = (over: Partial<OpenFile> = {}): OpenFile => ({ path: 'a.ts', text: 'one', version: 'v1', draft: null, conflict: null, loaded: 1, saving: false, loading: false, ...over });

describe('the file explorer', () => {
  it('shows the unfolded folders’ contents under them', () => {
    const explorer = { ...EMPTY_EXPLORER, folders: { '': [{ name: 'src', folder: true }, { name: 'a.ts', folder: false }], src: [{ name: 'b.ts', folder: false }], lib: [] }, expanded: ['src'] };
    assert.deepEqual(treeRows(explorer).map((row) => `${row.depth}:${row.path}`), ['0:src', '1:src/b.ts', '0:a.ts']);
    assert.deepEqual(treeRows({ ...explorer, expanded: [] }).map((row) => row.path), ['src', 'a.ts']);
  });

  it('opens a file at a line, asked again too, and never over changes not saved', () => {
    useSessions.setState({ send: () => true });
    const { openAt } = useFiles.getState(), shown = () => useFiles.getState().explorers.s9;
    assert.equal(openAt('s9', 'src/a.swift', 24), true);
    assert.equal(openAt('s9', 'src/a.swift', 24), true);
    const first = shown().goTo;
    assert.deepEqual([shown().file?.path, first?.path, first?.line], ['src/a.swift', 'src/a.swift', 24]);
    useFiles.getState().lineShown('s9');
    assert.equal(shown().goTo, undefined, 'a file read again later does not go back to it');
    assert.equal(openAt('s9', 'src/a.swift', 24), true);
    assert.notEqual(shown().goTo?.asked, first?.asked);
    useFiles.setState({ explorers: { s9: { ...shown(), file: opened({ path: 'src/a.swift', draft: 'typed' }) } } });
    assert.equal(openAt('s9', 'src/b.swift', 1), false);
    assert.equal(shown().file?.draft, 'typed');
    assert.equal(openAt('s9', 'src/a.swift', 30), true, 'the one being changed itself');
    assert.equal(shown().file?.draft, 'typed');
  });

  it('tells a file’s kind from its name', () => {
    assert.deepEqual(['index.ts', 'README.md', 'package.json', 'package-lock.json', '.env', 'vite.config.ts', 'logo.PNG', 'notes'].map(fileKind), ['code', 'text', 'data', 'lock', 'config', 'config', 'image', 'other']);
  });

  it('previews pictures, PDFs, videos and sounds, from a link to the session’s folder', () => {
    assert.deepEqual(['shot.PNG', 'logo.svg', 'spec.pdf', 'demo.mov', 'jingle.mp3', 'data.zip', 'index.ts'].map(previewOf), ['image', 'image', 'pdf', 'video', 'audio', null, null]);
    assert.equal(previewUrl('s1', 'assets/mon logo#2.png', 3), '/files/s1/assets/mon%20logo%232.png?v=3');
  });

  it('follows a renamed or deleted folder', () => {
    assert.deepEqual(movePaths(['src', 'src/lib', 'srcs', 'docs'], 'src', 'app'), ['app', 'app/lib', 'srcs', 'docs']);
    assert.deepEqual(movePaths(['src', 'src/lib', 'docs'], 'src', null), ['docs']);
  });

  it('keeps the user’s draft over a file read again, and asks when a save meets the session’s change', () => {
    const typed = opened({ draft: 'mine' });
    assert.equal(fileAfter(typed, { path: 'a.ts', text: 'theirs', version: 'v2' }, 'read'), typed);
    const replaced = fileAfter(opened(), { path: 'a.ts', text: 'theirs', version: 'v2' }, 'read');
    assert.equal(replaced?.text, 'theirs');
    assert.equal(replaced?.loaded, 2, 'the editor starts over on the new text');
    const refused = fileAfter(opened({ draft: 'mine', saving: true }), { path: 'a.ts', text: 'theirs', version: 'v2' }, 'conflict');
    assert.equal(refused?.conflict?.text, 'theirs');
    assert.equal(refused?.draft, 'mine');
    const saved = fileAfter(opened({ draft: 'mine', saving: true }), { path: 'a.ts', text: 'mine', version: 'v3' }, 'saved');
    assert.deepEqual([saved?.draft, saved?.version, saved?.saving, saved?.loaded], [null, 'v3', false, 1]);
    assert.equal(fileAfter(opened(), { path: 'b.ts', text: 'x', version: 'v9' }, 'read')?.path, 'a.ts', 'another file’s answer changes nothing');
  });
});

describe('the files of a session of a machine', () => {
  const M = 'abcd1234', THERE = `${M}_s1`;
  const sent: ClientMessage[] = [];
  let takes = true;
  const machine = (state: 'online' | 'offline') => useSessions.setState({ machines: { [M]: { id: M, name: 'Studio', state, heard: 1 } } });
  const file = () => useFiles.getState().explorers[THERE]?.file;

  beforeEach(() => {
    sent.length = 0;
    takes = true;
    useSessions.setState({ connection: 'live', send: (message) => { sent.push(message); return takes; } });
    useFiles.setState({ explorers: {} });
    machine('online');
  });

  it('are previewed through this computer', () => {
    assert.equal(previewUrl(THERE, 'a b.png', 2), `/machines/${M}/files/${THERE}/a%20b.png?v=2`);
  });

  it('are not shown as being read when nothing could be asked', () => {
    takes = false;
    useFiles.getState().open(THERE, 'a.ts');
    assert.equal(file() ?? null, null);
  });

  it('are asked again when the answer of a read never came', () => {
    useFiles.getState().open(THERE, 'a.ts');
    sent.length = 0;
    useFiles.getState().refresh(THERE);
    assert.ok(sent.some((message) => message.t === 'readFile'));
  });

  it('can be saved again once the machine is lost in the middle of a save, the text kept', () => {
    useFiles.setState({ explorers: { [THERE]: { ...EMPTY_EXPLORER, file: opened({ draft: 'mine', saving: true }) } } });
    machine('offline');
    assert.deepEqual([file()?.saving, file()?.draft], [false, 'mine']);
  });
});
