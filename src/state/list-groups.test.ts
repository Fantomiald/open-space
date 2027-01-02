import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import type { SessionInfo } from '../../shared/protocol.ts';
import type { TeamRun } from '../../shared/teams.ts';
import { listedCount, listGroups, listRank, type ListSort } from './list-groups.ts';

const session = (id: string, extra: object = {}) =>
  ({ id, name: id, cwd: '/code/app', state: 'wait', turns: 1, permissions: [], subagents: [], createdAt: 0, stateSince: 0, lastSeq: 1, ...extra }) as unknown as SessionInfo;

const keys = (groups: ReturnType<typeof listGroups>) => groups.map((group) => [group.key, group.sessions.map((each) => each.id)]);
const team = (member: string) => ({ team: { runId: 'abcdefgh12', teamId: 'team1234', name: 'Ship', member } });
const asks = { state: 'perm', permissions: [{ requestId: 'r1', who: 'm1', tool: 'AskUserQuestion', detail: '', canAlways: false }] };

describe('the list in groups', () => {
  const unseen = session('a', { tags: ['shop'] });
  const read = session('b', { tags: ['shop'], stateSince: 5 });
  const other = session('c', { tags: ['blog'] });
  const seen = { b: 1, c: 1, d: 1 };

  it('puts the sessions in no section first, then every section in its order, even empty', () => {
    const sections = { sections: [{ id: 'one', name: 'One' }, { id: 'two', name: 'Two' }, { id: 'none', name: 'None' }], placed: { b: 'two', c: 'one', a: 'gone' } };
    assert.deepEqual(keys(listGroups([unseen, read, other], seen, { sections })), [['section:', ['a']], ['section:one', ['c']], ['section:two', ['b']], ['section:none', []]]);
    assert.deepEqual(keys(listGroups([read], seen)), [['section:', ['b']]]);
  });

  it('orders each: questions, finished to read, errors, at work, then the others, the latest first', () => {
    const all = [
      session('idle', { stateSince: 9 }), session('older', { stateSince: 2 }), session('work', { state: 'work' }), session('error', { state: 'error' }),
      session('done', { stateSince: 1 }), session('fresh', { stateSince: 7 }), session('ask', asks),
    ];
    const [group] = listGroups(all, { idle: 1, older: 1 });
    assert.deepEqual(group.sessions.map(({ id }) => id), ['ask', 'fresh', 'done', 'error', 'work', 'idle', 'older']);
    assert.equal(group.waiting, 4);
    assert.equal(group.need, 'ask');
  });

  it('says the most urgent need: a question, else an error, else something finished, else nothing', () => {
    const need = (...all: SessionInfo[]) => listGroups(all, { b: 1 })[0].need;
    assert.equal(need(unseen, session('e', { state: 'error' })), 'error');
    assert.equal(need(unseen, read), 'finished');
    assert.equal(need(read), null);
  });

  it('keeps the pinned ones at the top of their section', () => {
    const sections = { sections: [{ id: 'one', name: 'One' }], placed: { b: 'one', a: 'one' }, pinned: ['b'] };
    assert.deepEqual(keys(listGroups([unseen, read, other], seen, { sections })), [['section:', ['c']], ['section:one', ['b', 'a']]]);
  });

  it('leaves the resting ones out of their section', () => {
    const sections = { sections: [{ id: 'one', name: 'One' }], placed: { d: 'one' } };
    assert.deepEqual(keys(listGroups([session('d', { resting: true })], seen, { sections })), [['section:one', []]]);
    assert.deepEqual(keys(listGroups([session('d')], seen, { sections })), [['section:one', ['d']]], 'back in it once awake');
  });

  it('files by tag when asked, wherever it was put', () => {
    const sections = { sections: [{ id: 'blog', name: 'Blog' }, { id: 'shop', name: 'Shop' }], placed: { a: 'blog' } };
    assert.deepEqual(keys(listGroups([unseen, read, other], seen, { sections, byTag: true })), [['section:blog', ['c']], ['section:shop', ['a', 'b']]]);
    assert.deepEqual(keys(listGroups([unseen, read, other], seen, { sections })), [['section:', ['b', 'c']], ['section:blog', ['a']], ['section:shop', []]], 'by hand only');
  });

  it('keeps the session just opened where it was', () => {
    const busy = session('w', { state: 'work' });
    const all = [unseen, busy];
    const rank = listRank(unseen, {});
    assert.deepEqual(keys(listGroups(all, { a: 1 })), [['section:', ['w', 'a']]]);
    assert.deepEqual(keys(listGroups(all, { a: 1 }, { kept: [{ id: 'a', rank }] })), [['section:', ['a', 'w']]]);
  });

  it('sorts inside each section by tag, name or creation, the pinned ones still on top', () => {
    const all = [
      session('a', { name: 'Zoo', tags: ['shop', 'web'], stateSince: 1, createdAt: 9 }), session('b', { name: 'écran', stateSince: 3, createdAt: 2 }),
      session('c', { name: 'Page 10', tags: ['Shop', 'api'], stateSince: 2, createdAt: 5 }), session('d', { name: 'Page 2', tags: ['web'], stateSince: 4, createdAt: 1 }),
    ];
    const placed = { a: 's', b: 's', c: 's', d: 's' }, read = { a: 1, b: 1, c: 1, d: 1 };
    const sections = { sections: [{ id: 's', name: 'Shop' }], placed };
    const order = (sort: ListSort, pinned: string[] = []) => listGroups(all, read, { sections: { ...sections, pinned }, sort })[0].sessions.map(({ id }) => id).join('');
    assert.deepEqual((['tag', 'name', 'created'] as const).map((sort) => order(sort)), ['cdab', 'bdca', 'acbd']);
    assert.equal(order('name', ['a']), 'abdc');
  });

  it('sorts a section its own way, the others like the list', () => {
    const all = ['a', 'b', 'c', 'd', 'e'].map((id, createdAt) => session(id, { name: id, createdAt }));
    const sections = { sections: [{ id: 'one', name: 'One' }, { id: 'two', name: 'Two' }], placed: { a: 'one', b: 'one', c: 'two', d: 'two' } };
    assert.deepEqual(keys(listGroups(all, { a: 1, b: 1, c: 1, d: 1, e: 1 }, { sections, sort: 'created', sectionSorts: { one: 'name' } })), [['section:', ['e']], ['section:one', ['a', 'b']], ['section:two', ['d', 'c']]]);
  });

  it('sorts by tag in the order of the saved tags, then the other tags by name, then no tag', () => {
    const all = [session('a', { tags: ['CV'] }), session('b'), session('c', { tags: ['zed'] }), session('d', { tags: ['global', 'CV'] }), session('e', { tags: ['api'] })];
    const savedTags = ['Global', 'CV'].map((name) => ({ name, hint: '' }));
    assert.deepEqual(listGroups(all, { a: 1, b: 1, c: 1, d: 1, e: 1 }, { sort: 'tag', savedTags })[0].sessions.map(({ id }) => id), ['d', 'a', 'e', 'c', 'b']);
  });

  it('sorts a pipeline run by its own name and tags', () => {
    const all = [session('m1', { ...team('m1'), name: 'Aaa', tags: ['aaa'] }), session('z', { name: 'Middle', tags: ['middle'] })];
    const faces = new Map([['abcdefgh12', { name: 'Zeta', tags: ['zeta'] }]]);
    for (const sort of ['name', 'tag'] as const) assert.deepEqual(listGroups(all, { m1: 1, z: 1 }, { sort, faces })[0].sessions.map(({ id }) => id), ['z', 'm1']);
  });

  it('puts the runs of triggers last, apart', () => {
    const run = session('t', { trigger: { id: 'x', name: 'Daily' } });
    assert.deepEqual(keys(listGroups([run, read], { ...seen, t: 1 })), [['section:', ['b']], ['automata', ['t']]]);
  });

  it('keeps a pipeline run in its section whoever fronts it', () => {
    const lead = session('lead1', { ...team('lead'), stateSince: 9 });
    const sections = { sections: [{ id: 'one', name: 'One' }], placed: { 'run:abcdefgh12': 'one' } };
    const all = { lead1: 1, m1: 1 };
    assert.deepEqual(keys(listGroups([lead, session('m1', team('m1'))], all, { sections })), [['section:one', ['lead1']]]);
    assert.deepEqual(keys(listGroups([lead, session('m1', { ...team('m1'), ...asks })], all, { sections })), [['section:one', ['m1']]]);
  });

  it('places a pipeline run by its own status, not by the agent that just finished', () => {
    const finished = session('m1', team('m1')), idle = session('i', { stateSince: 5 });
    const list = (status: 'working' | 'question' | 'paused' | 'finished' | null) => listGroups([finished, idle], { i: 1 }, { runs: new Map([['abcdefgh12', status]]) })[0];
    assert.deepEqual((['working', 'paused', 'question', 'finished', null] as const).map((status) => list(status).need), [null, null, 'ask', 'finished', null]);
    assert.deepEqual([list('working'), list(null)].map((group) => group.sessions[0].id), ['m1', 'i']);
  });

  it('counts a pipeline run once, without the ended runs nor the triggers', () => {
    const run = { id: 'abcdefgh12', leadSessionId: 'lead', members: [] } as unknown as TeamRun;
    const agents = ['lead', 'm1', 'm2'].map((member) => session(member, team(member)));
    const all = [unseen, read, ...agents, session('t', { trigger: { id: 't1', name: 'Night' } })];
    assert.equal(listedCount(all, [run], seen), 3);
    assert.equal(listedCount(all, [{ ...run, ended: true }], seen), 2);
  });
});
