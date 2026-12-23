import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { type AppLog, MAX_APP_LOGS } from '../../shared/simulator-app.ts';
import { type Dropped, filesOf, mayHoldApp, mergeLogs, roundLeft, shownLogs, troubleOf } from './simulator-app.ts';

const line = (n: number, text = `ligne ${n}`, level: AppLog['level'] = 'info'): AppLog => ({ n, at: n, level, text });

describe('the log of the simulator’s app', () => {
  it('puts a line sent again in its own place, and keeps the last ones', () => {
    const merged = mergeLogs([line(1), line(2)], [line(1, 'image absente', 'warn'), line(3)]);
    assert.deepEqual(merged.map((entry) => [entry.n, entry.level]), [[1, 'warn'], [2, 'info'], [3, 'info']]);
    const many = mergeLogs([line(0)], Array.from({ length: MAX_APP_LOGS }, (_, at) => line(at + 1)));
    assert.equal(many.length, MAX_APP_LOGS);
    assert.equal(many[0].n, 1);
  });

  it('narrows to a level and to what is searched', () => {
    const logs = [line(1, 'GET /randos'), line(2, 'Rando absente', 'error'), line(3, 'image', 'warn')];
    assert.deepEqual(shownLogs(logs, 'all', ' RANDO ').map((entry) => entry.n), [1, 2]);
    assert.deepEqual(shownLogs(logs, 'error', '').map((entry) => entry.n), [2]);
  });
});

it('tells the time left no closer than an estimate can', () => {
  assert.deepEqual([0, 2400, 9900, 10_000, 12_000, 54_000, 56_000, 80_000, 108_000, 290_000].map(roundLeft), [1, 3, 10, 10, 20, 60, 60, 90, 120, 300]);
});

describe('what the session is told of a failure', () => {
  it('gives the compiler’s errors, else the output, else the log’s errors', () => {
    const errors = [{ file: 'App.swift', line: 15, message: 'Cannot find x', code: '' }, { file: '', line: 0, message: 'No profile', code: '' }];
    assert.equal(troubleOf({ phase: 'failed', errors, output: 'long' }, []), 'App.swift:15 Cannot find x\nNo profile');
    assert.equal(troubleOf({ phase: 'failed', errors: [], output: ' pod: not found\n' }, [line(1, 'old', 'error')]), 'pod: not found');
    assert.equal(troubleOf({ phase: 'crashed', errors: [], output: 'printed' }, [line(1), line(2, 'Fatal error', 'error')]), 'Fatal error');
    assert.equal(troubleOf({ phase: 'crashed', errors: [], output: 'printed' }, []), 'printed');
  });
});

describe('an app dropped on the screen', () => {
  const file = (name: string) => ({ name, isFile: true, isDirectory: false, file: (done: (value: File) => void) => done(new File(['x'], name)) }) as Dropped;
  const folder = (name: string, ...parts: Dropped[][]) => ({ name, isFile: false, isDirectory: true, createReader: () => { const left = [...parts]; return { readEntries: (done: (value: Dropped[]) => void) => done(left.shift() ?? []) }; } }) as Dropped;

  it('is told from a picture', () => {
    assert.equal(mayHoldApp([{ kind: 'file', type: '' }]), true);
    assert.equal(mayHoldApp([{ kind: 'file', type: 'image/png' }, { kind: 'string', type: '' }]), false);
  });

  it('is read whole, a folder giving its files a part at a time', async () => {
    const files = await filesOf(folder('Randos.app', [file('Info.plist'), folder('fr.lproj', [file('a.strings')])], [file('Randos')]));
    assert.deepEqual(files.map((each) => each.path), ['Randos.app/Info.plist', 'Randos.app/fr.lproj/a.strings', 'Randos.app/Randos']);
  });
});
