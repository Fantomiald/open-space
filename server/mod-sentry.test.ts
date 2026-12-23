import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import type { Json } from './json.ts';
import { sentryOperations, type ToolAccess } from './mod-sentry.ts';
import { ToolCallError } from './tool-calls.ts';

const ISSUE = { shortId: 'WEB-12', title: 'TypeError: x is not a function', url: 'https://acme.sentry.io/issues/WEB-12', status: 'unresolved', substatus: 'new', occurrences: 40, usersImpacted: 7, assignedTo: 'Ana', firstSeen: '2026-12-01T10:00:00Z', lastSeen: '2026-12-23T10:00:00Z', culprit: 'cart.total', projectSlug: 'web' };
const EVENT = {
  occurredAt: '2026-12-23T10:00:10.000Z', message: null, tags: [{ key: 'level', value: 'warning' }, { key: 'environment', value: 'production' }], user: { id: null, username: 'ana' }, contexts: { browser: { name: 'Firefox', version: '140' } },
  exceptions: [{ type: 'Error', value: 'first', stacktrace: null }, { type: 'TypeError', value: 'x is not a function', stacktrace: { frames: [{ filename: 'app.js', lineNo: 1, inApp: false }, { filename: 'cart.js', function: 'total', lineNo: 12, inApp: true, context: [[11, 'a'], [12, 'x()']] }] } }],
};
const ANSWERS: Record<string, Json> = {
  find_organizations: { organizations: [{ slug: 'nova' }, { slug: 'acme' }], hasMore: false, nextCursor: null },
  whoami: { user: { id: '9', name: 'Ana' } },
  search_issues: { issues: [ISSUE] },
  get_issue_details: { issue: { ...ISSUE, projectSlug: undefined, project: 'web' }, event: EVENT },
  get_issue_breadcrumbs: { breadcrumbs: [{ timestamp: '2026-12-23T10:00:00.000Z', type: 'http', category: 'fetch', message: null, data: '{"method":"GET","url":"/api/cart","status_code":500}' }, { timestamp: null, category: 'ui.click', message: 'Pay', data: '{"cut":"sho…' }] },
  find_project_members: { members: [{ actor: 'user:9', name: 'Ana', email: 'ana@example.com' }], teams: [{ actor: 'team:3', slug: 'front' }] },
  get_issue_activity: { comments: [{ id: '2', author: 'Bo', dateCreated: '2026-12-02', text: 'two' }, { id: '1', author: 'Ana', dateCreated: '2026-12-01', text: 'one' }] },
};

function access(over: { names?: string[]; fails?: Record<string, ToolCallError> } = {}) {
  const calls: [string, Json][] = [];
  const names = new Set(over.names ?? [...Object.keys(ANSWERS), 'find_projects', 'update_issue', 'add_issue_note']);
  const answer = async (name: string, args: Json) => {
      calls.push([name, args]);
      const failure = over.fails?.[name];
      if (failure) throw failure;
      if (name === 'find_projects') return args.cursor ? { projects: [{ slug: 'api' }], hasMore: false, nextCursor: null } : { projects: [{ slug: 'web' }], hasMore: true, nextCursor: 'more' };
      return ANSWERS[name] ?? {};
  };
  const tool: ToolAccess = { takes: async () => true, names: async () => names, forget: () => {}, call: answer, act: answer };
  return { operations: sentryOperations(tool), calls };
}
const inAcme = { organization: 'acme' };

describe('a mod’s Sentry through a connection', () => {
  it('starts on the organization last shown, with every page of its projects', async () => {
    const { operations } = access();
    assert.deepEqual(await operations.setup({ organization: 'nova' }), { organization: 'nova', organizations: ['acme', 'nova'], projects: [{ id: 'api', slug: 'api' }, { id: 'web', slug: 'web' }], me: 'user:9', writes: true });
    assert.equal((await operations.setup({ organization: 'gone' }) as Json).organization, 'acme');
  });

  it('searches with the page’s filters, and reads the issues', async () => {
    const { operations, calls } = access();
    const [found] = await operations.issues({ ...inAcme, status: 'open', project: 'web', sort: 'freq', mine: true, text: 'WEB-12' }) as Json[];
    assert.deepEqual(calls[0], ['search_issues', { organizationSlug: 'acme', projectSlugOrId: 'web', query: 'is:unresolved assigned:me issue:WEB-12', sort: 'freq', limit: 50 }]);
    assert.equal(found.type, 'TypeError');
    assert.equal(found.message, 'x is not a function');
    assert.equal(found.status, 'open');
    assert.deepEqual(found.assignee, { key: null, name: 'Ana' });
    assert.deepEqual(found.project, { id: 'web', slug: 'web' });
  });

  it('reads the latest event: the last exception, its stack from the top, what came before', async () => {
    const { event } = await access().operations.issue({ ...inAcme, id: 'WEB-12' }) as { event: Json };
    assert.equal(event.type, 'TypeError');
    assert.equal(event.level, 'warning');
    assert.equal(event.browser, 'Firefox 140');
    assert.equal(event.person, 'ana');
    assert.deepEqual((event.frames as Json[])[0], { file: 'cart.js', line: 12, name: 'total', own: true, code: 'x()' });
    assert.deepEqual(event.crumbs, [{ kind: 'call', title: 'GET /api/cart', text: '500', seconds: 10 }, { kind: 'click', title: 'Pay', text: 'ui.click', seconds: null }]);
  });

  it('shows the event even when what came before cannot be read', async () => {
    const { event } = await access({ fails: { get_issue_breadcrumbs: new ToolCallError('refused', 'no') } }).operations.issue({ ...inAcme, id: 'WEB-12' }) as { event: Json };
    assert.deepEqual(event.crumbs, []);
  });

  it('gives who can be assigned, and the notes from the oldest', async () => {
    const { operations } = access();
    assert.deepEqual(await operations.members({ ...inAcme, project: 'web' }), [{ key: 'user:9', name: 'Ana' }, { key: 'team:3', name: '#front' }]);
    assert.deepEqual((await operations.notes({ ...inAcme, id: 'WEB-12' }) as Json[]).map((each) => each.text), ['one', 'two']);
  });

  it('changes an issue as the page asks', async () => {
    const { operations, calls } = access();
    for (const [kind, value, sent] of [
      ['resolve', 'now', { status: 'resolved' }], ['resolve', 'next', { status: 'resolvedInNextRelease' }], ['reopen', undefined, { status: 'unresolved' }],
      ['ignore', 'forever', { status: 'ignored', ignoreMode: 'forever' }], ['ignore', 'day', { status: 'ignored', ignoreMode: 'forDuration', ignoreDurationMinutes: 1440 }],
      ['assign', '', { assignedTo: null }], ['assign', 'user:9', { assignedTo: 'user:9' }], ['prioritize', 'high', { priority: 'high' }],
    ] as const) {
      await operations.change({ ...inAcme, id: 'WEB-12', kind, value });
      assert.deepEqual(calls.at(-1), ['update_issue', { organizationSlug: 'acme', issueId: 'WEB-12', ...sent }]);
    }
  });

  it('refuses what the page has no business asking, before anything is sent', async () => {
    const { operations, calls } = access();
    for (const args of [{ kind: 'constructor' }, { kind: 'delete' }, { kind: 'assign', value: 'everyone' }, { kind: 'resolve', id: '../x' }, { kind: 'resolve', organization: 'a/b' }]) {
      await assert.rejects(async () => operations.change({ ...inAcme, id: 'WEB-12', ...args }), { reason: 'failed' });
    }
    await assert.rejects(async () => operations.note({ ...inAcme, id: 'WEB-12', text: '  ' }), { reason: 'failed' });
    assert.equal(calls.length, 0);
  });

  it('goes through Sentry’s gateway for a tool it does not list, and says when the connection only reads', async () => {
    const through = access({ names: ['execute_sentry_tool'] });
    await through.operations.notes({ ...inAcme, id: 'WEB-12' }).catch(() => {});
    assert.deepEqual(through.calls[0], ['execute_sentry_tool', { name: 'get_issue_activity', arguments: { organizationSlug: 'acme', issueId: 'WEB-12' } }]);
    const { operations } = access({ names: Object.keys(ANSWERS).concat('find_projects') });
    assert.equal((await operations.setup({}) as Json).writes, false);
    await assert.rejects(async () => operations.change({ ...inAcme, id: 'WEB-12', kind: 'reopen' }), /Triage Issues/);
  });

  it('tells a lost connection from a refusal', async () => {
    const asked = { ...inAcme, status: 'open' };
    await assert.rejects(async () => access({ fails: { search_issues: new ToolCallError('signedOut') } }).operations.issues(asked), { reason: 'disconnected' });
    await assert.rejects(async () => access({ fails: { search_issues: new ToolCallError('refused', '**Bad** query') } }).operations.issues(asked), { reason: 'failed', message: /Bad query/ });
  });
});
