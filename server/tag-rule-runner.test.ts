import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import type { SessionInfo } from '../shared/protocol.ts';
import type { ListSections } from '../shared/list-sections.ts';
import type { TagRules } from '../shared/tag-rules.ts';
import { TagRuleRunner, usesPullRequests } from './tag-rule-runner.ts';

const settle = () => new Promise((resolve) => setTimeout(resolve, 5));

function runner(rules: TagRules, list: SessionInfo[]) {
  let sections: ListSections = { sections: [{ id: 'w1', name: 'Work' }], placed: {} };
  const tagged: string[] = [];
  const run = new TagRuleRunner({
    rules: () => rules,
    sessions: () => list,
    setTags: (id, tags) => { tagged.push(`${id} ${tags.join('|')}`); const found = list.find((each) => each.id === id); if (found) found.tags = tags; },
    sections: () => sections,
    saveSections: async (next) => { sections = next; },
    relative: (folder) => folder,
    log: () => {},
  });
  return { run, tagged, sections: () => sections };
}

const session = (id: string, changes: Partial<SessionInfo> = {}) => ({ id, name: id, cwd: '/w', state: 'wait', permissions: [], repo: { root: '/w/acme', main: '/w/acme' }, ...changes }) as unknown as SessionInfo;
const rules: TagRules = { rules: [{ id: 'r', on: true, when: [{ kind: 'repo', repos: ['/w'] }], actions: [{ kind: 'add', value: 'Acme' }, { kind: 'section', value: 'Clients' }] }] };

describe('the tag rules at work', () => {
  it('tag and file the sessions, making the section, and leave what was changed by hand', async () => {
    const list = [session('a'), session('b', { manual: { tags: true, removed: ['Acme'] } }), session('c', { manual: { section: true } }), session('d', { repo: undefined })];
    const { run, tagged, sections } = runner(rules, list);
    run.all();
    await settle();
    assert.deepEqual(tagged, ['a Acme', 'c Acme']);
    const made = sections().sections.find((each) => each.name === 'Clients');
    assert.ok(made);
    assert.deepEqual(sections().placed, { a: made.id, b: made.id });
  });

  it('look again only when what the rules read changed', async () => {
    const list = [session('a')];
    const { run, tagged } = runner(rules, list);
    run.consider(list[0]);
    await settle();
    list[0].tags = [];
    run.consider(list[0]);
    await settle();
    assert.deepEqual(tagged, ['a Acme']);
    run.consider({ ...list[0], title: 'New name' });
    await settle();
    assert.deepEqual(tagged, ['a Acme', 'a Acme']);
  });

  it('follow every pull request only when a rule reads them', () => {
    assert.equal(usesPullRequests(rules), false);
    assert.equal(usesPullRequests({ rules: [{ ...rules.rules[0], when: [{ kind: 'pr', state: 'merged', target: 'any' }] }] }), true);
    assert.equal(usesPullRequests({ rules: [], status: { on: false, repos: [], rows: [] } }), false);
  });
});
