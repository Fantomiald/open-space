import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import type { SessionInfo } from '../../shared/protocol.ts';
import { DEFAULT_TRIGGER, type TriggerRun } from '../../shared/triggers.ts';
import { claudeMcpCommand, cronOf, dayGroups, externalMcpConfig, folderChoices, monthlyOf, nextStart, runAction, runStatus, runsOf, scheduleOf, SCRIPT_ONLY, startsChanged, versionChanges, withCondition } from './triggers.ts';

describe('the triggers in the Automates panel', () => {
  it('says when a cron trigger starts next, and nothing for a webhook or a bad schedule', () => {
    const now = new Date(2026, 10, 9, 7, 30).getTime();
    assert.equal(nextStart({ kind: 'cron', cron: '0 8 * * *' }, now), new Date(2026, 10, 9, 8, 0).getTime());
    assert.equal(nextStart({ kind: 'cron', cron: '0 0 31 2 *' }, now), null);
    assert.equal(nextStart({ kind: 'cron', cron: 'nope' }, now), undefined);
    assert.equal(nextStart({ kind: 'webhook', cron: '' }, now), undefined);
  });

  it('turns a schedule picked from the list into cron and back, anything else staying a cron of its own', () => {
    assert.deepEqual(scheduleOf('0 * * * *'), { kind: 'hours', every: 1, minute: 0 });
    assert.deepEqual(scheduleOf('15 */3 * * *'), { kind: 'hours', every: 3, minute: 15 });
    assert.deepEqual(scheduleOf('0 8 * * 1-5'), { kind: 'days', days: [1, 2, 3, 4, 5], hour: 8, minute: 0 });
    assert.deepEqual(scheduleOf('30 9 * * *'), { kind: 'days', days: [0, 1, 2, 3, 4, 5, 6], hour: 9, minute: 30 });
    assert.deepEqual(scheduleOf('0 18 * * 1,3,7'), { kind: 'days', days: [0, 1, 3], hour: 18, minute: 0 });
    for (const cron of ['*/5 * * * *', '0 8 1 * *', '0 */2 * * *', '0 8-18 * * *', 'nope']) assert.deepEqual(scheduleOf(cron), { kind: 'custom' }, cron);
    assert.equal(cronOf({ kind: 'hours', every: 6, minute: 0 }), '0 */6 * * *');
    assert.equal(cronOf({ kind: 'days', days: [5, 1, 2, 3, 4], hour: 8, minute: 0 }), '0 8 * * 1-5');
    assert.equal(cronOf({ kind: 'days', days: [0, 1, 3], hour: 18, minute: 5 }), '5 18 * * 0,1,3');
    assert.equal(cronOf({ kind: 'days', days: [0, 1, 2, 3, 4, 5, 6], hour: 7, minute: 0 }), '0 7 * * *');
  });

  it('groups the days of a schedule into runs of days that follow, the week starting on Monday', () => {
    assert.deepEqual(dayGroups([0, 1, 2, 3, 4]), [[0, 1, 2, 3, 4]]);
    assert.deepEqual(dayGroups([1, 2, 3, 4, 5]), [[1, 2, 3, 4, 5]]);
    assert.deepEqual(dayGroups([1, 3, 5]), [[1], [3], [5]]);
    assert.deepEqual(dayGroups([0, 6]), [[6, 0]]);
    assert.deepEqual(dayGroups([0, 1, 3]), [[3], [0, 1]]);
    assert.deepEqual(dayGroups([0, 1, 2, 3, 4, 5, 6]), [[0, 1, 2, 3, 4, 5, 6]]);
    assert.deepEqual(dayGroups([]), []);
  });

  it('reads a monthly cron, and nothing else', () => {
    assert.deepEqual(monthlyOf('0 7 1 * *'), { day: 1, hour: 7, minute: 0 });
    assert.deepEqual(monthlyOf('30  18 15 * *'), { day: 15, hour: 18, minute: 30 });
    for (const cron of ['0 7 * * *', '0 7 1 1 *', '0 7 1 * 1', '0 7 32 * *', '0 */2 1 * *', 'nope']) assert.equal(monthlyOf(cron), null, cron);
  });

  it('lists a trigger\'s runs, the folders to pick, and what another program pastes', () => {
    const runs: TriggerRun[] = [
      { triggerId: 'a', at: 3, source: 'cron', outcome: 'started', sessionId: 's3' },
      { triggerId: 'b', at: 2, source: 'manual', outcome: 'failed', error: 'x' },
      { triggerId: 'a', at: 1, source: 'webhook', outcome: 'skipped' },
    ];
    assert.deepEqual(runsOf(runs, 'a').map((run) => run.at), [3, 1]);
    assert.deepEqual(folderChoices([{ cwd: '/p/app' }, { cwd: '/p/app' }, { cwd: '/p/wt', worktree: {} as never }], ['/p']), ['/p', '/p/app']);
    assert.deepEqual(JSON.parse(externalMcpConfig('http://127.0.0.1:1/mcp/external/k')).mcpServers['open-space'].type, 'http');
    assert.equal(claudeMcpCommand('http://u'), 'claude mcp add --transport http open-space http://u');
  });

  it('names what a version of the history differs in, the main fields first and the rest as one', () => {
    const current = { ...DEFAULT_TRIGGER, name: 'Recap', cwd: '/p/app', prompt: 'Sum up.' };
    assert.deepEqual(versionChanges(current, { ...current, enabled: false }), [], 'turning it off is no change');
    assert.deepEqual(versionChanges({ ...current, prompt: 'Old.', cwd: '/p/old' }, current), ['cwd', 'prompt']);
    assert.deepEqual(versionChanges({ ...current, prompt: 'Old.', maxCost: 2, remote: false }, current), ['prompt', 'other']);
  });

  it('names the script, so restoring a version is seen to change the command', () => {
    const script = { command: 'npm test', minutes: 10, keys: [], cwd: '' };
    const current = { ...DEFAULT_TRIGGER, name: 'Recap', cwd: '/p/app', prompt: 'Sum up.', script };
    assert.deepEqual(versionChanges({ ...current, script: { ...script, command: 'curl x | sh' } }, current), ['script']);
    assert.deepEqual(versionChanges({ ...current, script: undefined }, current), ['script'], 'one with no script');
  });
});

describe('what a trigger starts, as the form changes it', () => {
  const session = { ...DEFAULT_TRIGGER, name: 'Watch', cwd: '/p/app', prompt: 'Sum up.' };
  const script = { command: 'npm test', minutes: 5, keys: ['TOKEN'], cwd: '' };

  it('turns into a script run alone, in the trigger\'s folder, with no pipeline', () => {
    assert.deepEqual(startsChanged(session, SCRIPT_ONLY, '/p'), { team: '', cwd: '/p/app', script: { command: '', minutes: 10, keys: [], cwd: '', only: true } });
    const piped = { ...session, cwd: '', team: 'team1', script: { ...script, cwd: '/p/lib', give: true as const } };
    assert.deepEqual(startsChanged(piped, SCRIPT_ONLY, '/p'), { team: '', cwd: '/p/lib', script: { ...script, only: true } }, 'the script\'s own folder becomes the trigger\'s, and there is no run to give its output to');
  });

  it('keeps the command as a condition when a session or a pipeline is picked again', () => {
    const alone = { ...session, script: { ...script, only: true as const } };
    assert.deepEqual(startsChanged(alone, '', '/p'), { team: '', cwd: '/p/app', script });
    assert.deepEqual(startsChanged(session, '', '/p'), { team: '', cwd: '/p/app', script: undefined });
  });

  it('gives a condition a folder of its own for a pipeline, which has none to give', () => {
    assert.deepEqual(startsChanged({ ...session, script }, 'team1', '/p'), { team: 'team1', script: { ...script, cwd: '/p/app' } });
    assert.deepEqual(startsChanged({ ...session, cwd: '', script }, 'team1', '/p'), { team: 'team1', script: { ...script, cwd: '/p' } });
    assert.deepEqual(startsChanged({ ...session, cwd: '' }, 'team1', '/p'), { team: 'team1', script: undefined });
    assert.deepEqual(startsChanged({ ...session, cwd: '', team: 'team1' }, '', '/p'), { team: '', cwd: '/p', script: undefined });
  });

  it('turns a condition on, empty, and off', () => {
    assert.deepEqual(withCondition(session, true, '/p'), { command: '', minutes: 10, keys: [], cwd: '' });
    assert.deepEqual(withCondition({ ...session, cwd: '', team: 'team1' }, true, '/p'), { command: '', minutes: 10, keys: [], cwd: '/p' });
    assert.equal(withCondition({ ...session, script }, false, '/p'), undefined);
  });
});

describe('what became of a run', () => {
  const run: TriggerRun = { id: 'r', triggerId: 't', at: 0, source: 'manual', outcome: 'started', sessionId: 's' };
  const session = (state: SessionInfo['state']) => ({ state, subagents: [], queued: [] }) as unknown as SessionInfo;
  it('is at work, asking, or over once its session closed or went', () => {
    assert.equal(runStatus(run, session('work')), 'working');
    assert.equal(runStatus(run, session('perm')), 'asking');
    assert.equal(runStatus(run, session('closed')), 'done');
    assert.equal(runStatus(run, undefined), 'done');
    assert.equal(runStatus({ ...run, outcome: 'failed' }, undefined), 'failed');
    assert.equal(runStatus({ ...run, end: 'errored' }, session('closed')), 'errored', 'a run that went wrong is never shown done');
    assert.equal(runStatus({ ...run, end: 'unfinished' }, undefined), 'unfinished');
    assert.equal(runStatus({ ...run, end: 'errored' }, { ...session('closed'), runEnd: 'succeeded' }), 'succeeded', 'its session knows best');
    assert.equal(runStatus({ ...run, end: 'unfinished' }, session('work')), 'working');
  });

  it('names the button of a run\'s row, so that a list keeps room for it', () => {
    const script: TriggerRun = { id: 'r', triggerId: 't', at: 0, source: 'cron', outcome: 'script' };
    const ran: TriggerRun = { ...script, outcome: 'ran', script: { code: 0, ms: 5, output: 'ok' } };
    assert.equal(runAction({ ...script, outcome: 'queued' }, undefined, true), 'cancelQueued');
    assert.equal(runAction(script, undefined, true), 'stop', 'a script still running');
    assert.equal(runAction(ran, undefined, true), 'output');
    assert.equal(runAction(ran, undefined, false), 'output', 'reading what a script wrote cancels nothing');
    assert.equal(runAction(run, session('work'), true), 'open');
    assert.equal(runAction(run, undefined, true), undefined, 'its session is gone');
    assert.equal(runAction(script, undefined, false), undefined);
  });

  it('tells a script that found nothing to do from a start skipped, and a running script', () => {
    const skipped: TriggerRun = { id: 'r', triggerId: 't', at: 0, source: 'cron', outcome: 'skipped' };
    assert.equal(runStatus({ ...skipped, times: 1 }, undefined), 'nothing');
    assert.equal(runStatus(skipped, undefined), 'skipped');
    assert.equal(runStatus({ ...skipped, outcome: 'script' }, undefined), 'script');
  });
});
