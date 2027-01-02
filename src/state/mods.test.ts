import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import type { ModFileAccess } from '../../shared/mods.ts';
import { NO_TOKENS } from '../../shared/usage.ts';
import type { SessionInfo } from '../../shared/protocol.ts';
import type { Team, TeamRun } from '../../shared/teams.ts';
import { costsForMods, filesToAsk, isModData, MOD_HEAD, modBox, NOT_PLACED, openingSpots, pipelineForMods, resizeMod, sessionsForMods } from './mods.ts';

const page = { width: 1440, height: 900 };

describe('mod windows', () => {
  it('opens at its own size under the header and clear of the rail, the next ones beside it, then on a new row', () => {
    const spots = openingSpots([{ width: 380, height: 320 }, { width: 420, height: 200 }, { width: 380, height: 300 }, { width: 380, height: 300 }], page);
    assert.deepEqual(spots.slice(0, 3), [{ left: 72, top: 72 }, { left: 464, top: 72 }, { left: 896, top: 72 }]);
    assert.deepEqual(spots[3], { left: 72, top: 72 + 320 + MOD_HEAD + 12 }, 'below the tallest of the row');
    assert.deepEqual(modBox({ width: 380, height: 320 }, NOT_PLACED, spots[0], page), { left: 72, top: 72, width: 380, height: 320 + MOD_HEAD });
    const huge = modBox({ width: 960, height: 900 }, NOT_PLACED, { left: 12, top: 72 }, { width: 500, height: 400 });
    assert.ok(huge.width <= 500 && huge.height <= 400 && huge.left >= 0 && huge.top >= 0);
  });

  it('stays under the header, even taller than the room left under it or with the header on several lines', () => {
    const short = { width: 1280, height: 800, top: 64 };
    const tall = modBox({ width: 420, height: 880 }, NOT_PLACED, { left: 12, top: 72 }, short);
    assert.equal(tall.top, 64, 'right under the header, not over it');
    assert.ok(tall.top + tall.height <= short.height - 12, 'shorter instead, its foot in the page');
    const wrapped = { width: 900, height: 800, top: 160 };
    assert.equal(openingSpots([{ width: 380, height: 320 }], wrapped)[0].top, 160);
    assert.equal(modBox({ width: 380, height: 320 }, { left: 40, top: 20, size: null, folded: false }, { left: 12, top: 72 }, wrapped).top, 160);
    assert.equal(resizeMod({ left: 40, top: 200, width: 380, height: 356 }, 'n', 0, -150, wrapped).top, 160);
  });

  it('stays where the user left it, at the size they gave it', () => {
    const box = modBox({ width: 380, height: 320 }, { left: 600, top: 300, size: { width: 500, height: 200 }, folded: false }, { left: 12, top: 72 }, page);
    assert.deepEqual(box, { left: 600, top: 300, width: 500, height: 200 + MOD_HEAD });
  });

  it('is never taller than its content, even at the size the user gave it or pulled to', () => {
    const placed = { left: 600, top: 300, size: { width: 500, height: 400 }, folded: false };
    assert.equal(modBox({ width: 380, height: 320 }, NOT_PLACED, { left: 12, top: 72 }, page, 180).height, 180 + MOD_HEAD);
    assert.equal(modBox({ width: 380, height: 320 }, placed, { left: 12, top: 72 }, page, 250).height, 250 + MOD_HEAD);
    assert.equal(modBox({ width: 380, height: 320 }, NOT_PLACED, { left: 12, top: 72 }, page, 60).height, 60 + MOD_HEAD, 'below the smallest size');
    assert.equal(resizeMod({ left: 100, top: 100, width: 400, height: 300 }, 's', 0, 200, page, 280).height, 280 + MOD_HEAD);
  });

  it('is resized from any side, the opposite one staying, never below its smallest size', () => {
    const start = { left: 100, top: 100, width: 400, height: 300 };
    assert.deepEqual(resizeMod(start, 'se', 50, 40, page), { left: 100, top: 100, width: 450, height: 340 });
    const fromLeft = resizeMod(start, 'w', -60, 0, page);
    assert.equal(fromLeft.left + fromLeft.width, 500, 'its right side stays');
    const tiny = resizeMod(start, 'nw', 1000, 1000, page);
    assert.ok(tiny.width >= 240 && tiny.height >= 120 + MOD_HEAD);
    assert.equal(tiny.left + tiny.width, 500);
    assert.equal(tiny.top + tiny.height, 400);
  });

  it('asks only for the files not answered for, and says beside them which are never opened', () => {
    const files = ['a', 'b', 'c', 'd', 'e'].map((name) => ({ name, path: `~/${name}.json`, label: `The ${name} file` }));
    const states = (...each: ModFileAccess[]) => ({ files, fileStates: each.map((state, at) => ({ name: files[at].name, real: `/home/${files[at].name}.json`, state })) });
    assert.deepEqual(filesToAsk(states('ask', 'allowed', 'denied', 'closed', 'missing')), [
      { name: 'a', real: '/home/a.json', label: 'The a file', state: 'ask' },
      { name: 'd', real: '/home/d.json', label: 'The d file', state: 'closed' },
      { name: 'e', real: '/home/e.json', label: 'The e file', state: 'missing' },
    ]);
    for (const answered of [states('allowed', 'denied', 'closed'), states('closed'), states()]) assert.deepEqual(filesToAsk(answered), [], 'no question');
  });

  it('only gives a mod what it may ask for', () => {
    for (const name of ['sessions', 'quota', 'costs']) assert.ok(isModData(name));
    for (const name of ['secrets', 'preferences', '__proto__', 1]) assert.ok(!isModData(name));
  });

  it('adds up the costs by day, model and project, every day there even an empty one', () => {
    const now = new Date(2026, 10, 10, 12).getTime();
    const tokens = { ...NO_TOKENS, output: 1_000_000 };
    const report = {
      generatedAt: now, scanning: false, hours: [], conversations: [],
      models: [{ day: '2026-11-10', model: 'claude-opus-5-5', tokens, turns: 3 }, { day: '2026-11-09', model: 'claude-haiku-5-5', tokens, turns: 1 }, { day: '2026-01-01', model: 'claude-opus-5-5', tokens, turns: 9 }],
      projects: [{ day: '2026-11-10', project: '/Users/me/Futur/office', model: 'claude-opus-5-5', tokens }, { day: '2026-11-09', project: '/Users/me/Futur/shop', model: 'claude-haiku-5-5', tokens }],
    };
    const costs = costsForMods(report, now, 7);
    assert.ok(costs);
    assert.equal(costs.days.length, 7);
    assert.equal(costs.days.at(-1)?.day, '2026-11-10');
    assert.equal(costs.today, 20);
    assert.equal(costs.total, 20.5, 'the day of January is not among the last 7');
    assert.deepEqual(costs.projects, [{ name: 'office', usd: 20 }, { name: 'shop', usd: 0.5 }]);
    assert.equal(costs.models[0].usd, 20);
    assert.equal(costsForMods(null, now), null);
  });
});

describe('the sessions a mod sees', () => {
  it('names once each ticket and pull request they are on', () => {
    const url = 'https://github.com/acme/shop/issues/3', pull = 'https://github.com/acme/shop/pull/4';
    const session = { id: 'a', name: 'A', cwd: '/w/shop', model: 'claude-opus-5-5', subagents: [] };
    const sessions = [{ ...session, ticket: { key: '#3', title: '', url }, pullRequests: [{ url: pull }, { url }] }, session] as unknown as SessionInfo[];
    assert.deepEqual(sessionsForMods(sessions).map(({ links }) => links), [[url, pull], []]);
  });
});

describe('the pipeline a mod follows', () => {
  const team = { id: 'ticket01', name: 'Ticket', members: [{ id: 'm1', name: 'Dev', job: 'Code' }, { id: 'm2', name: 'QA', job: '' }] } as Team;
  const run = (id: string, at: number, steps: ['started' | 'waiting' | 'done' | 'blocked' | 'interrupted', 'started' | 'waiting' | 'done' | 'blocked' | 'interrupted'], teamId = 'ticket01') =>
    ({ id, teamId, teamName: 'Ticket', at, task: `task ${id}`, members: [{ memberId: 'm1', step: steps[0] }, { memberId: 'm2', step: steps[1] }] }) as TeamRun;

  it('tells its own runs only, the latest first, each step by its state', () => {
    const seen = pipelineForMods({ teams: [team], runs: [run('a', 1, ['done', 'started']), run('b', 2, ['blocked', 'waiting']), run('c', 3, ['done', 'done'], 'other001')] }, 'ticket01');
    assert.deepEqual(seen?.runs.map((each) => each.task), ['task b', 'task a']);
    assert.deepEqual(seen?.runs[0].steps.map(({ name, state, blocked }) => [name, state, blocked]), [['Dev', 'now', true], ['QA', 'next', false]]);
    assert.deepEqual(seen?.runs[1].steps.map((step) => step.state), ['done', 'now']);
  });

  it('tells nothing to a mod that names no pipeline, or one that is gone', () => {
    assert.equal(pipelineForMods({ teams: [team], runs: [] }, null), null);
    assert.equal(pipelineForMods({ teams: [], runs: [run('a', 1, ['done', 'done'])] }, 'ticket01'), null);
  });
});
