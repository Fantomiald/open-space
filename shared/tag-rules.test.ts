import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { homeRelativePath, NO_RULES, parseTagRules, repoMatches, ruleOutcome, ruleReach, seenRepos, statusRows, type RuleSubject, type TagRules } from './tag-rules.ts';

const home = '/Users/me';
const relative = homeRelativePath(home);
const acme = { root: `${home}/work/acme-api`, main: `${home}/work/acme-api`, branch: 'PROJ-1371-export' };
const subject = (changes: Partial<RuleSubject> = {}): RuleSubject => ({ name: 'Ada', title: 'Export CSV', state: 'wait', repo: acme, ...changes });
const status = (withSections = true): TagRules => ({ rules: [], status: { on: true, repos: [], rows: statusRows(withSections) } });

describe('the tag rules', () => {
  it('match a repository by its path, a parent folder, its main checkout or a pattern, from the home too', () => {
    const copy = { root: `${home}/work/acme-api-copy`, main: `${home}/work/acme-api` };
    assert.equal(repoMatches('~/work', acme, relative), true);
    assert.equal(repoMatches(`${home}/work/acme-api`, copy, relative), true, 'a worktree is covered by its repository');
    assert.equal(repoMatches('~/work/acme', acme, relative), false, 'a prefix of a name is not its folder');
    assert.equal(repoMatches('~/work/*', acme, relative), true);
    assert.equal(repoMatches('~/work', undefined, relative), false);
  });

  it('put tags and a section when every condition holds, and change nothing otherwise', () => {
    const rules: TagRules = { rules: [{ id: 'a', on: true, when: [{ kind: 'text', text: 'proj-', fields: ['branch'] }, { kind: 'repo', repos: ['~/work'] }], actions: [{ kind: 'add', value: 'Acme' }, { kind: 'section', value: 'Work' }] }] };
    assert.deepEqual(ruleOutcome(rules, subject(), ['old'], relative), { tags: ['old', 'Acme'], section: 'Work' });
    assert.deepEqual(ruleOutcome(rules, subject({ repo: { ...acme, branch: 'main' } }), ['old'], relative), { tags: ['old'] });
    assert.deepEqual(ruleOutcome({ ...rules, rules: rules.rules.map((rule) => ({ ...rule, on: false })) }, subject(), [], relative), { tags: [] });
  });

  it('give one section only: the highest rule wins', () => {
    const rules: TagRules = { rules: [
      { id: 'a', on: true, when: [{ kind: 'repo', repos: ['~/work'] }], actions: [{ kind: 'section', value: 'Work' }] },
      { id: 'b', on: true, when: [{ kind: 'run', state: 'waiting' }], actions: [{ kind: 'section', value: 'Later' }, { kind: 'remove', value: 'old' }] },
    ] };
    assert.deepEqual(ruleOutcome(rules, subject(), ['old'], relative), { tags: [], section: 'Work' });
  });

  it('keep one PR status at a time: the first row that holds replaces the tags of the others', () => {
    const open = subject({ pullRequests: [{ state: 'open', review: 'none', base: 'main' }] });
    assert.deepEqual(ruleOutcome(status(), open, ['In progress', 'Acme'], relative), { tags: ['Acme', 'To MEP'], section: 'To MEP' });
    const staging = subject({ pullRequests: [{ state: 'draft', review: 'none', base: 'staging' }] });
    assert.deepEqual(ruleOutcome(status(false), staging, ['To MEP'], relative), { tags: ['To staging'] });
    const merged = subject({ pullRequests: [{ state: 'merged', review: 'approved', base: 'main' }] });
    assert.deepEqual(ruleOutcome(status(), merged, ['To MEP'], relative).tags, ['Done']);
    const waiting = subject({ pullRequests: [{ state: 'merged', review: 'approved', base: 'staging' }] });
    assert.deepEqual(ruleOutcome(status(), waiting, ['To staging'], relative), { tags: ['To staging'] }, 'not in production yet');
    const shipped = { state: 'merged' as const, review: 'none' as const, base: 'dev', shipped: true };
    assert.deepEqual(ruleOutcome(status(), subject({ pullRequests: [shipped] }), [], relative).tags, ['Done']);
    const going = { state: 'open' as const, review: 'none' as const, base: 'staging' };
    for (const pullRequests of [[going, shipped], [shipped, going]]) assert.deepEqual(ruleOutcome(status(), subject({ pullRequests }), [], relative).tags, ['To staging'], 'the least advanced one decides');
    assert.deepEqual(ruleOutcome(status(), subject(), [], relative).tags, ['In progress']);
    assert.deepEqual(ruleOutcome(status(), subject({ repo: undefined }), [], relative), { tags: [] }, 'a chat without code gets no status');
    const closed = subject({ pullRequests: [{ state: 'closed', review: 'none', base: 'main' }] });
    assert.deepEqual(ruleOutcome(status(), closed, ['To MEP'], relative), { tags: ['To MEP'] }, 'no row holds: nothing changes');
  });

  it('never put back a tag taken off by hand, nor take off one added by hand, and go on with the others', () => {
    const none = subject({ manual: { tags: true, removed: ['In progress'] } });
    assert.deepEqual(ruleOutcome(status(), none, ['Acme'], relative).tags, ['Acme']);
    const open = subject({ manual: { tags: true, removed: ['In progress'] }, pullRequests: [{ state: 'open', review: 'none', base: 'main' }] });
    assert.deepEqual(ruleOutcome(status(), open, ['Acme'], relative).tags, ['Acme', 'To MEP']);
    const added = subject({ manual: { tags: true, added: ['Done'] }, pullRequests: [{ state: 'open', review: 'none', base: 'main' }] });
    assert.deepEqual(ruleOutcome(status(), added, ['Done', 'In progress'], relative).tags, ['Done', 'To MEP']);
  });

  it('apply the PR status only on the repositories chosen', () => {
    const rules = status();
    if (rules.status) rules.status.repos = ['~/other'];
    assert.deepEqual(ruleOutcome(rules, subject(), [], relative), { tags: [] });
  });

  it('read a PR review, leave the sessions changed by hand to them and give the section to the highest rule', () => {
    const rule = { when: [{ kind: 'pr' as const, state: 'changes' as const, target: 'any' as const }], actions: [{ kind: 'add' as const, value: 'Fix' }] };
    const asked = subject({ pullRequests: [{ state: 'open', review: 'changes_requested' }] });
    assert.equal(ruleReach(NO_RULES, rule, asked, relative), 'yes');
    assert.equal(ruleReach(NO_RULES, rule, { ...asked, manual: { tags: true, removed: ['fix'] } }, relative), 'manual');
    assert.equal(ruleReach(NO_RULES, rule, { ...asked, manual: { tags: true, removed: ['Other'] } }, relative), 'yes');
    assert.equal(ruleReach(NO_RULES, rule, subject(), relative), 'no');
    const filing = { id: 'b', on: true, when: [{ kind: 'repo' as const, repos: ['~/work'] }], actions: [{ kind: 'section' as const, value: 'Later' }] };
    const rules: TagRules = { rules: [{ ...filing, id: 'a', actions: [{ kind: 'section', value: 'Work' }] }, filing] };
    assert.equal(ruleReach(rules, filing, subject(), relative), 'above', 'a higher rule gives the section');
    assert.equal(ruleReach(rules, rules.rules[0], subject(), relative), 'yes');
  });

  it('read saved rules, leaving out what is not valid', () => {
    const parsed = parseTagRules({
      rules: [
        { id: 'r1', when: [{ kind: 'text', text: ' PROJ- ' }], actions: [{ kind: 'add', value: 'a,b' }, { kind: 'nope', value: 'x' }] },
        { id: 'r1', when: [{ kind: 'repo', repos: [] }], actions: [{ kind: 'add', value: 'x' }] },
        { when: [{ kind: 'pr', state: 'weird' }], actions: [{ kind: 'section', value: '  Work  ' }], on: false },
      ],
      status: { repos: ['~/work', 3], rows: [{ when: [{ kind: 'run', state: 'idle' }], actions: [{ kind: 'add', value: 'Idle' }] }] },
    });
    assert.equal(parsed?.rules.length, 2);
    assert.deepEqual(parsed?.rules[0], { id: 'r1', on: true, when: [{ kind: 'text', text: 'PROJ-', fields: ['title', 'branch', 'message'] }], actions: [{ kind: 'add', value: 'a b' }] });
    assert.deepEqual(parsed?.rules[1].when, [{ kind: 'pr', state: 'open', target: 'any' }]);
    assert.equal(parsed?.rules[1].on, false);
    assert.deepEqual(parsed?.status?.repos, ['~/work']);
    assert.equal(parseTagRules('nope'), undefined);
  });

  it('list the repositories seen, by folder, with their sessions and working copies', () => {
    const copy = { root: `${home}/work/acme-api/.claude/worktrees/x`, main: acme.main };
    const web = { root: `${home}/work/acme-web`, main: `${home}/work/acme-web` };
    assert.deepEqual(seenRepos([{ repo: acme }, { repo: copy }, { repo: web }, {}]), [
      { folder: `${home}/work`, count: 3, repos: [{ main: acme.main, count: 2, copies: 1 }, { main: web.main, count: 1, copies: 0 }] },
    ]);
  });
});
