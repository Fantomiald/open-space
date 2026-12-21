import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import type { SessionInfo } from '../../shared/protocol.ts';
import { listGroups } from './list-groups.ts';

const session = (id: string, cwd: string, extra: Partial<SessionInfo> = {}) =>
  ({ id, name: id, cwd, state: 'wait', turns: 1, permissions: [], subagents: [], createdAt: 0, stateSince: 0, lastSeq: 1, ...extra }) as unknown as SessionInfo;

const keys = (groups: ReturnType<typeof listGroups>) => groups.map((group) => [group.key, group.sessions.map((each) => each.id)]);

describe('the list in groups', () => {
  const unseen = session('a', '/code/app', { tags: ['pipou'] });
  const read = session('b', '/code/app', { tags: ['pipou'], stateSince: 5 });
  const other = session('c', '/code/site', { tags: ['blog'] });
  const resting = session('d', '/code/site', { resting: true } as Partial<SessionInfo>);
  const seen = { b: 1, c: 1, d: 1 };

  it('by state: what waits for the user, then who is ready, then who rests', () => {
    assert.deepEqual(keys(listGroups([unseen, read, other, resting], seen, 'state')), [['waiting', ['a']], ['ready', ['b', 'c']], ['resting', ['d']]]);
  });

  it('by project: what waits first, the states in order inside', () => {
    const byProject = listGroups([unseen, read, other, resting], seen, 'project');
    assert.deepEqual(keys(byProject), [['project:/code/app', ['a', 'b']], ['project:/code/site', ['c', 'd']]]);
    assert.deepEqual(byProject.map((group) => group.waiting), [1, 0]);
    assert.deepEqual(byProject.map((group) => group.folder), ['/code/app', '/code/site']);
  });

  it('by the user\'s sections: unplaced ones to sort first, every section in its order even empty, the states in order inside', () => {
    const sections = { sections: [{ id: 'mep', name: 'À MEP' }, { id: 'review', name: 'En review' }, { id: 'empty', name: 'Vide' }], placed: { b: 'review', c: 'mep', d: 'review', a: 'gone' } };
    const bySection = listGroups([unseen, read, other, resting], seen, 'sections', null, {}, sections);
    assert.deepEqual(keys(bySection), [['section:', ['a']], ['section:mep', ['c']], ['section:review', ['b', 'd']], ['section:empty', []]]);
    assert.deepEqual(bySection.map((group) => group.section), [null, 'mep', 'review', 'empty']);
    assert.deepEqual(keys(listGroups([read], seen, 'sections', null, {}, { sections: [{ id: 'review', name: 'En review' }], placed: { b: 'review' } })), [['section:review', ['b']]]);
  });

  it('inside a section, the latest first whatever is left to finish, the resting ones last', () => {
    const leftover = session('e', '/code/app', { stateSince: 3, pending: [{ id: 'p', text: 'Mettre la clé', since: 1 }] } as Partial<SessionInfo>);
    const fresh = session('f', '/code/app', { stateSince: 9 });
    const sections = { sections: [{ id: 'mine', name: 'Moi' }], placed: { e: 'mine', f: 'mine', d: 'mine' } };
    assert.deepEqual(keys(listGroups([leftover, resting, fresh], { e: 1, f: 1, d: 1 }, 'sections', null, {}, sections)), [['section:mine', ['f', 'e', 'd']]]);
  });

  it('by the user\'s sections, filed by tag: a session goes where its tag is, wherever it was put', () => {
    const sections = { sections: [{ id: 'blog', name: 'Blog' }, { id: 'app', name: 'Pipou' }], placed: { a: 'blog', d: 'blog' } };
    assert.deepEqual(keys(listGroups([unseen, read, other, resting], seen, 'sections', null, {}, sections, new Map(), new Set(), true)), [['section:blog', ['c', 'd']], ['section:app', ['a', 'b']]]);
    assert.deepEqual(keys(listGroups([unseen, read, other, resting], seen, 'sections', null, {}, sections)), [['section:', ['b', 'c']], ['section:blog', ['a', 'd']], ['section:app', []]], 'the setting off: by hand only');
  });

  it('by state: who works first, and a read session that left something to do goes to finish until put off', () => {
    const working = session('w', '/code/app', { state: 'work' });
    const leftover = session('f', '/code/app', { stateSince: 3, pending: [{ id: 'p', text: 'Mettre la clé', since: 1 }] } as Partial<SessionInfo>);
    const all = [unseen, read, working, leftover];
    assert.deepEqual(keys(listGroups(all, { ...seen, f: 1 }, 'state')), [['working', ['w']], ['waiting', ['a']], ['finish', ['f']], ['ready', ['b']]]);
    const later = { f: JSON.stringify([['p'], null]) };
    assert.deepEqual(keys(listGroups(all, { ...seen, f: 1 }, 'state', null, later)), [['working', ['w']], ['waiting', ['a']], ['ready', ['b', 'f']]]);
  });

  it('keeps the session just opened where it was, until another is opened', () => {
    const first = session('e', '/code/app');
    const opened = { ...unseen, stateSince: 9 };
    // seen now: it would move to the ready ones
    assert.deepEqual(keys(listGroups([first, opened], { a: 1 }, 'state'))[0], ['waiting', ['e']]);
    assert.deepEqual(keys(listGroups([first, opened], { a: 1 }, 'state', { id: 'a', index: 0 })), [['waiting', ['a', 'e']]]);
  });

  it('shows the latest waiting first, a blocked session still on top', () => {
    const old = session('o', '/code/app', { stateSince: 1 });
    const recent = session('r', '/code/app', { stateSince: 9 });
    const asking = session('p', '/code/app', { state: 'perm', permissions: [{}], stateSince: 0 } as unknown as Partial<SessionInfo>);
    assert.deepEqual(keys(listGroups([old, recent, asking], {}, 'state')), [['waiting', ['p', 'r', 'o']]]);
  });

  it('keeps a pipeline run in its section whoever fronts it', () => {
    const team = (member: string) => ({ team: { runId: 'abcdefgh12', teamId: 'team1234', name: 'Ship', member } });
    const lead = session('lead1', '/code/app', { ...team('lead'), stateSince: 9 } as Partial<SessionInfo>);
    const quiet = session('m1', '/code/app', team('m1') as Partial<SessionInfo>);
    const asking = session('m1', '/code/app', { ...team('m1'), state: 'perm', permissions: [{ requestId: 'r1', who: 'm1', tool: 'AskUserQuestion', detail: '', canAlways: false }] } as Partial<SessionInfo>);
    const sections = { sections: [{ id: 'mep', name: 'À MEP' }], placed: { 'run:abcdefgh12': 'mep', lead1: 'gone' } };
    const all = { lead1: 1, m1: 1 };
    assert.deepEqual(keys(listGroups([lead, quiet], all, 'sections', null, {}, sections)), [['section:mep', ['lead1']]]);
    assert.deepEqual(keys(listGroups([lead, asking], all, 'sections', null, {}, sections)), [['section:mep', ['m1']]], 'a member asks: it fronts the run, still there');
  });

  it('places a pipeline run by its own status, not by the agent that just finished', () => {
    const team = (member: string) => ({ team: { runId: 'abcdefgh12', teamId: 'team1234', name: 'Ship', member } });
    const finished = session('m1', '/code/app', team('m1') as Partial<SessionInfo>);
    const groups = (status: 'working' | 'question' | 'paused' | 'finished' | null) => keys(listGroups([finished], {}, 'state', null, {}, undefined, new Map([['abcdefgh12', status]])));
    assert.deepEqual([groups('working'), groups('paused'), groups('question'), groups('finished'), groups(null)].map((each) => each[0][0]), ['working', 'working', 'waiting', 'waiting', 'ready']);
  });

  it('shows an ended run filed in a section, its sessions closed, only when given as filed', () => {
    const team = (member: string) => ({ team: { runId: 'abcdefgh12', teamId: 'team1234', name: 'Ship', member } });
    const lead = session('lead1', '/code/app', { ...team('lead'), state: 'closed' } as Partial<SessionInfo>);
    const member = session('m1', '/code/app', { ...team('m1'), state: 'closed' } as Partial<SessionInfo>);
    const sections = { sections: [{ id: 'prod', name: 'À déployer' }], placed: { 'run:abcdefgh12': 'prod' } };
    assert.deepEqual(keys(listGroups([lead, member], {}, 'sections', null, {}, sections)), [['section:prod', []]], 'not filed: gone as before');
    assert.deepEqual(keys(listGroups([lead, member], {}, 'sections', null, {}, sections, new Map(), new Set(['abcdefgh12']))), [['section:prod', ['lead1']]]);
  });
});

