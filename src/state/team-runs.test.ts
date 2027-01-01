import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import type { TeamRun } from '../../shared/teams.ts';
import { t } from '../i18n/index.ts';
import { runDays, runKind, runStage } from './team-runs.ts';

const members = (...steps: [string, string]) => ({ members: steps.map((step, at) => ({ memberId: ['dev', 'qa'][at], name: ['Dev', 'Kiki'][at], step })) });
const run = (id: string, at: number, more: object = {}) => ({ id, teamId: 't', teamName: 'Release', at, task: id, ...members('started', 'waiting'), ...more }) as TeamRun;
const kindOf = (each: TeamRun) => runKind(each, {}, {});

describe('the runs as a list', () => {
  it('says where a run stands', () => {
    const all = [members('ready', 'waiting'), { ...members('done', 'done'), ended: true }, { ...members('done', 'started'), ended: true }, { error: 'No folder' }, { halted: true }, members('done', 'done'), members('done', 'waiting')];
    assert.deepEqual(all.map((more) => kindOf(run('a', 1, more))), ['ask', 'done', 'halted', 'failed', 'halted', 'done', 'work']);
  });

  it('puts those that wait for the user first, then the days', () => {
    const noon = (day: number) => new Date(2026, 11, day, 12).getTime();
    const runs = [run('old', noon(1), { ended: true }), run('new', noon(2), { ended: true }), run('newer', noon(2) + 5, { ended: true }), run('work', noon(9)), run('asks', noon(3), members('ready', 'waiting'))];
    const shown = (query = '') => runDays(runs, kindOf, query).map(({ day, runs: own }) => [day, own.map(({ id }) => id).join(' ')]);
    assert.deepEqual(shown(), [[null, 'asks work'], ['2026-12-02', 'newer new'], ['2026-12-01', 'old']]);
    assert.deepEqual(shown(' NEWER '), [['2026-12-02', 'newer']]);
    assert.equal(shown('kiki').length, 3, 'an agent finds its runs');
  });

  it('says what a run is at', () => {
    const stage = (more: object) => runStage(run('a', 1, more), {}, {});
    const crew = { members: [{ id: 'dev', name: 'Dev', after: [], wait: { kind: 'you', label: 'Ship it?' } }] };
    assert.match(stage({ ...members('ready', 'waiting'), crew }), /^Dev: Ship it\?$/);
    assert.equal(stage({ error: 'No folder' }), 'No folder');
    assert.equal(stage({ ...members('done', 'waiting'), ended: true }), t.teams.pipes.progress(1, 2), 'never said to be over when it is not');
  });
});
