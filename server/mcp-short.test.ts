import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, realpathSync, symlinkSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { describe, it } from 'node:test';
import type { SessionInfo } from '../shared/protocol.ts';
import type { Team } from '../shared/teams.ts';
import type { Trigger } from '../shared/triggers.ts';
import { changedPipeline, listAnswer, shortPipeline, shortSession, shortTrigger, type Listing } from './mcp-short.ts';

interface Item { id: string; name: string; cwd: string; enabled: boolean; state: string }
const items: Item[] = [
  { id: 'a1', name: 'Nightly tests', cwd: '/work/app', enabled: true, state: 'wait' },
  { id: 'b2', name: 'Deploy', cwd: '/work/app/web', enabled: false, state: 'work' },
  { id: 'c3', name: 'Nightly report', cwd: '/work/apple', enabled: true, state: 'work' },
];
const list: Listing<Item> = { tool: 'list_things', leftOut: 'the rest', filter: 'enabled', short: ({ id }) => ({ id }), whole: (item) => item };

/** what an answer holds: its rows, its note, whether it failed, and whether the rows are indented */
function read(args: Record<string, unknown>, external = false, over: Listing<Item> = list) {
  const { content, isError } = listAnswer(items, args, external, over);
  const [first, second] = content.map((each) => each.text);
  if (isError) return { error: first };
  return { ids: (JSON.parse(first!) as Item[]).map((each) => each.id), note: second, indented: first!.includes('\n'), whole: first!.includes('cwd'), blocks: content.length };
}

describe('the short lists of the MCP server', () => {
  it('gives a short row each, not indented, and says what is left out and how to get it', () => {
    assert.deepEqual(read({}), { ids: ['a1', 'b2', 'c3'], note: '3 of 3 shown. Left out: the rest. ids: ["<id or name>"] gives those whole; name, cwd or enabled filter.', indented: false, whole: false, blocks: 2 });
    assert.match(read({}, false, { ...list, filter: undefined }).note!, /; name or cwd filter\.$/);
  });

  it('gives whole the ones asked by id or by name in any case, with no note', () => {
    assert.deepEqual(read({ ids: ['b2'] }), { ids: ['b2'], note: undefined, indented: false, whole: true, blocks: 1 });
    assert.deepEqual(read({ ids: ['NIGHTLY TESTS'] }).ids, ['a1']);
    assert.deepEqual(read({ ids: ['c3', 'Deploy'] }).ids, ['b2', 'c3']);
  });

  it('names the ids it does not know, and fails when it knows none', () => {
    const some = read({ ids: ['b2', 'nope'] });
    assert.deepEqual([some.ids, some.note, some.whole], [['b2'], 'Not found: nope.', true]);
    assert.deepEqual(read({ ids: ['nope', 'gone'] }), { error: 'Not found: nope, gone. Call list_things without ids to see them all.' });
    // part of a name is not a name
    assert.ok('error' in read({ ids: ['Nightly'] }));
  });

  it('filters by part of the name, by folder and below, and by its own filter, alone and together', () => {
    assert.deepEqual(read({ name: 'NIGHT' }).ids, ['a1', 'c3']);
    assert.deepEqual(read({ cwd: '/work/app' }).ids, ['a1', 'b2']);
    assert.deepEqual(read({ enabled: false }).ids, ['b2']);
    assert.deepEqual(read({ enabled: 'false' }).ids, ['b2']);
    assert.deepEqual(read({ state: 'work' }, false, { ...list, filter: 'state' }).ids, ['b2', 'c3']);
    assert.deepEqual(read({ name: 'night', cwd: '/work/app', enabled: true }).ids, ['a1']);
    assert.match(read({ name: 'night', cwd: '/work/app' }).note!, /^1 of 3 shown\./);
    const none = read({ name: 'zzz' });
    assert.deepEqual(none.ids, []);
    assert.match(none.note!, /^0 of 3 shown\./);
  });

  // a small model took full: true to read one item and got the whole list with it
  it('keeps a session on short rows whatever full says: whole ones are asked by ids', () => {
    assert.deepEqual(read({ full: true }), read({}));
    assert.deepEqual(read({ full: true, name: 'deploy' }), read({ name: 'deploy' }));
  });

  it('matches a folder through a symlink, on the side asked and on the side saved', () => {
    const root = realpathSync(mkdtempSync(path.join(os.tmpdir(), 'mcp-short-')));
    const real = path.join(root, 'app');
    const link = path.join(root, 'link');
    mkdirSync(path.join(real, 'web'), { recursive: true });
    symlinkSync(real, link);
    const ids = (saved: string, asked: string) => {
      const item = { id: 'a1', name: 'Nightly', cwd: saved, enabled: true, state: 'wait' };
      return (JSON.parse(listAnswer([item], { cwd: asked }, false, list).content[0]!.text) as Item[]).map((each) => each.id);
    };
    assert.deepEqual(ids(path.join(real, 'web'), link), ['a1']);
    assert.deepEqual(ids(path.join(link, 'web'), real), ['a1']);
    // a folder since deleted is still found by its own path
    assert.deepEqual(ids(path.join(root, 'gone'), path.join(root, 'gone')), ['a1']);
    assert.deepEqual(ids(real, path.join(root, 'other')), []);
  });

  it('keeps the external program on whole indented rows, one block, unless full is false', () => {
    assert.deepEqual(listAnswer(items, {}, true, list), { content: [{ type: 'text', text: JSON.stringify(items, null, 2) }] });
    assert.deepEqual(read({ full: false }, true), read({}));
    assert.equal(read({ ids: ['a1'] }, true).indented, true);
  });

  it('keeps in a trigger\'s row what tells it apart', () => {
    const trigger = { id: 't1', name: 'Push', enabled: true, kind: 'cron', cron: '0 8 * * *', mayStart: [], prompt: 'Go', token: 'secret' } as unknown as Trigger;
    assert.deepEqual(shortTrigger(trigger, false), { id: 't1', name: 'Push', enabled: true, kind: 'cron', cron: '0 8 * * *' });
    assert.deepEqual(shortTrigger({ ...trigger, kind: 'webhook', mayStart: ['t2'] }, true), { id: 't1', name: 'Push', enabled: true, kind: 'webhook', atOnce: 3, mayStart: ['t2'], needsApproval: true });
    assert.equal((shortTrigger({ ...trigger, kind: 'webhook', atOnce: 8 }, false) as { atOnce?: number }).atOnce, 8);
  });

  it('keeps in a pipeline\'s row its name and note', () => {
    const team = { id: 'p1', name: 'Release', note: '', members: [] } as unknown as Team;
    assert.deepEqual(shortPipeline(team, false), { id: 'p1', name: 'Release' });
    assert.deepEqual(shortPipeline({ ...team, note: 'back, QA' }, true), { id: 'p1', name: 'Release', note: 'back, QA', needsApproval: true });
  });

  it('keeps in a session\'s row its address, state, folder and the kinds it waits for', () => {
    const session = { id: 's1', name: 'Hugo', state: 'wait', cwd: '/w' } as unknown as SessionInfo;
    assert.deepEqual(shortSession(session, undefined, []), { id: 's1', name: 'Hugo', state: 'wait', cwd: '/w' });
    assert.deepEqual(shortSession(session, 'Hugo 2', ['permission', 'question', 'permission']), { id: 's1', name: 'Hugo', address: 'Hugo 2', state: 'wait', cwd: '/w', waitsFor: ['permission', 'question'] });
  });

  it('says the new order of the agents when those who stay changed places, and only then', () => {
    const [scout, dev, qa] = ['Scout', 'Dev', 'QA'].map((name) => ({ name }));
    const was = { members: [scout!, dev!, qa!] };
    assert.deepEqual(changedPipeline(was, { members: [qa!, dev!, scout!] }), { members: { added: [], removed: [], changed: {}, order: ['QA', 'Dev', 'Scout'] } });
    assert.deepEqual(changedPipeline(was, { members: [scout!, qa!] }), { members: { added: [], removed: ['Dev'], changed: {} } });
    assert.deepEqual(changedPipeline(was, { members: [{ name: 'Lea' }, ...was.members] }), { members: { added: ['Lea'], removed: [], changed: {} } });
  });

  it('says a changed value whole up to 200 characters of JSON, by its length beyond', () => {
    const was = { note: '', cwd: '/w', members: [] };
    assert.deepEqual(changedPipeline(was, { ...was, note: 'x'.repeat(198) }), { note: 'x'.repeat(198) });
    assert.deepEqual(changedPipeline(was, { ...was, note: 'x'.repeat(3412) }), { note: '(3,412 characters)' });
  });
});
