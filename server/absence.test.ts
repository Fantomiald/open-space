import assert from 'node:assert/strict';
import { mkdtempSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { describe, it } from 'node:test';
import { ABSENCE_MS } from '../shared/absence.ts';
import { AbsenceWatch } from './absence.ts';

const file = () => path.join(mkdtempSync(path.join(os.tmpdir(), 'absence-')), 'absence.json');
const log = () => {};

describe('the user away', () => {
  it('is an absence only after two hours without a sign', () => {
    const watch = new AbsenceWatch({ file: file(), log, now: 1000 });
    assert.equal(watch.active(1000 + ABSENCE_MS - 1), null);
    const from = watch.activeAt;
    assert.deepEqual(watch.active(from + ABSENCE_MS), { from, to: from + ABSENCE_MS });
    assert.equal(watch.active(from + ABSENCE_MS + 1), null);
    assert.deepEqual(watch.absence, { from, to: from + ABSENCE_MS });
  });

  it('is counted across a restart', () => {
    const kept = file();
    new AbsenceWatch({ file: kept, log, now: 1000 }).active(2000 + ABSENCE_MS);
    const again = new AbsenceWatch({ file: kept, log, now: 5 * ABSENCE_MS });
    assert.equal(again.activeAt, 2000 + ABSENCE_MS);
    assert.deepEqual(again.active(5 * ABSENCE_MS), { from: 2000 + ABSENCE_MS, to: 5 * ABSENCE_MS });
  });
});
