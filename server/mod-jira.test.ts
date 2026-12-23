import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { ServiceError } from './mod-services.ts';
import { documentOf, jiraHost, jiraOperations, textOfDocument, ticketsJql } from './mod-jira.ts';

const TOKEN = 'tok-secret-123';
interface Call { method: string; path: string; body: unknown; init: RequestInit }
type Answers = Record<string, { status?: number; body?: unknown; headers?: Record<string, string> }>;

let sites = 0;
/** Jira answering `answers` by « METHOD path » (the query aside), and the calls it got. A site of its own each time: the points' field is kept per site. */
function jira(answers: Answers = {}, token = TOKEN) {
  const calls: Call[] = [];
  const known: Answers = {
    'GET /rest/api/3/myself': { body: { accountId: 'me-1', displayName: 'Léa' } },
    'GET /rest/api/3/field': { body: [{ id: 'customfield_10016', name: 'Story point estimate', schema: { type: 'number', custom: 'com.pyxis.greenhopper.jira:jsw-story-points' } }, { id: 'customfield_1', name: 'Story notes', schema: { type: 'string' } }] },
    ...answers,
  };
  const operations = jiraOperations({ JIRA_SITE: `team-${++sites}`, JIRA_EMAIL: 'lea@example.com', JIRA_TOKEN: token }, async (address, init) => {
    const url = new URL(address);
    assert.equal(url.host, `team-${sites}.atlassian.net`);
    const method = init.method ?? 'GET';
    calls.push({ method, path: url.pathname + url.search, body: init.body ? JSON.parse(String(init.body)) : undefined, init });
    const answer = known[`${method} ${url.pathname}`] ?? { status: 204 };
    return new Response(answer.body === undefined ? null : typeof answer.body === 'string' ? answer.body : JSON.stringify(answer.body), { status: answer.status ?? 200, headers: answer.headers });
  });
  const run = (name: string, args: Record<string, unknown> = {}) => operations[name]!(args);
  return { calls, run, writes: () => calls.filter((call) => call.method !== 'GET').map(({ method, path, body }) => ({ method, path, body })) };
}
const failure = async (promise: Promise<unknown>) => { try { await promise; } catch (error) { assert.ok(error instanceof ServiceError); return error; } return assert.fail('went through'); };

const ISSUE = {
  key: 'SHOP-7', fields: {
    summary: 'Panier vide', status: { id: '3', name: 'En cours', statusCategory: { key: 'indeterminate' } }, priority: { id: '1', name: 'Highest' }, assignee: { accountId: 'me-1', displayName: 'Léa' },
    labels: ['web'], issuetype: { id: '1', name: 'Bug' }, project: { id: '10', key: 'SHOP', name: 'Boutique' }, customfield_10016: 3,
  },
};

describe('jira site', () => {
  it('takes a site by its name, its host or its address, and never another host', () => {
    for (const good of ['mon-equipe', ' Mon-Equipe.atlassian.net ', 'mon-equipe.atlassian.net/', 'https://mon-equipe.atlassian.net/jira/software/projects/A']) assert.equal(jiraHost(good), 'mon-equipe.atlassian.net', good);
    for (const bad of ['', 'evil.com', 'a.b.atlassian.net', 'x.atlassian.net.evil.com', 'http://x.atlassian.net', 'https://evil.com/x.atlassian.net', 'https://x.atlassian.net@evil.com', 'https://x.atlassian.net:8443', 'https://u:p@x.atlassian.net', 'x/../y', 'x.atlassian.net#', '127.0.0.1']) assert.equal(jiraHost(bad), null, bad);
  });

  it('calls nothing without a site, an email and a key', async () => {
    for (const env of [{ JIRA_SITE: 'evil.com', JIRA_EMAIL: 'a@b.c', JIRA_TOKEN: 'x' }, { JIRA_SITE: 'ok', JIRA_EMAIL: 'a@b.c' }, {}] as Record<string, string>[]) {
      const operations = jiraOperations(env, () => assert.fail('called'));
      assert.equal((await failure(operations.me!({}))).reason, 'disconnected');
    }
  });
});

describe('jira search', () => {
  it('puts only letters and digits of what was typed in the query, inside quotes', () => {
    assert.equal(ticketsJql(true, ''), 'assignee = currentUser() AND (statusCategory != Done OR updated >= -14d) ORDER BY updated DESC');
    assert.equal(ticketsJql(false, ''), 'updated >= -30d ORDER BY updated DESC');
    assert.equal(ticketsJql(false, 'panier" OR project = "X\\'), 'updated >= -365d AND summary ~ "panier* OR* project* X*" ORDER BY updated DESC');
    assert.equal(ticketsJql(true, 'shop-12'), 'issuekey = "SHOP-12"');
    assert.match(ticketsJql(true, 'été (v2)'), /summary ~ "été\* v2\*"/);
  });

  it('reads a list, page after page, over the current endpoint', async () => {
    let page = 0;
    const operations = jiraOperations({ JIRA_SITE: 'pages', JIRA_EMAIL: 'a@b.c', JIRA_TOKEN: TOKEN }, async (address, init) => {
      if (address.endsWith('/myself')) return Response.json({ accountId: 'me-1', displayName: 'Léa' });
      if (address.endsWith('/field')) return Response.json([{ id: 'customfield_10016', name: 'Story Points', schema: { type: 'number' } }]);
      assert.equal(new URL(address).pathname, '/rest/api/3/search/jql');
      const asked = JSON.parse(String(init.body));
      assert.equal(asked.nextPageToken, page ? 'next' : undefined);
      assert.ok(asked.fields.includes('customfield_10016'));
      return Response.json(page++ ? { issues: [{ ...ISSUE, key: 'SHOP-8' }], isLast: true } : { issues: [ISSUE], nextPageToken: 'next' });
    });
    const { tickets, more } = await operations.tickets!({ mine: true }) as { tickets: Record<string, unknown>[]; more: boolean };
    assert.equal(more, false);
    assert.deepEqual(tickets.map((ticket) => ticket.key), ['SHOP-7', 'SHOP-8']);
    assert.deepEqual(tickets[0], {
      id: 'SHOP-7', key: 'SHOP-7', title: 'Panier vide', url: 'https://pages.atlassian.net/browse/SHOP-7', status: { id: '3', name: 'En cours', category: 'doing' }, priority: { id: '1', name: 'Highest', level: 'urgent' },
      person: { id: 'me-1', name: 'Léa', me: true }, labels: [{ id: 'web', name: 'web' }], points: 3, kind: 'Bug', place: { id: '10', name: 'Boutique' },
    });
  });

  it('finds nothing under a key nobody has, but tells any other refusal', async () => {
    const answers = { 'POST /rest/api/3/search/jql': { status: 400, body: { errorMessages: ['Bad query'] } } };
    assert.deepEqual(await jira(answers).run('tickets', { query: 'NOPE-1' }), { tickets: [], more: false });
    assert.equal((await failure(jira(answers).run('tickets', { query: 'nope' }))).message, 'Bad query');
  });
});

describe('jira documents', () => {
  it('reads a document as plain text', () => {
    const text = (value: string) => ({ type: 'text', text: value });
    const paragraph = (...content: unknown[]) => ({ type: 'paragraph', content });
    assert.equal(textOfDocument({ type: 'doc', content: [
      { type: 'heading', content: [text('Titre')] }, paragraph(text('Un '), { type: 'mention', attrs: { text: '@Léa' } }, { type: 'hardBreak' }, text('deux')),
      { type: 'bulletList', content: [{ type: 'listItem', content: [paragraph(text('a'))] }, { type: 'listItem', content: [paragraph(text('b')), { type: 'orderedList', content: [{ type: 'listItem', content: [paragraph(text('c'))] }] }] }] },
      { type: 'taskList', content: [{ type: 'taskItem', attrs: { state: 'DONE' }, content: [text('fait')] }] },
      { type: 'table', content: [{ type: 'tableRow', content: [{ type: 'tableHeader', content: [paragraph(text('x'))] }, { type: 'tableCell', content: [paragraph(text('y'))] }] }] },
      { type: 'paragraph', content: [{ type: 'inlineCard', attrs: { url: 'https://example.com' } }] },
    ] }), 'Titre\n\nUn @Léa\ndeux\n\n- a\n- b\n  1. c\n\n[x] fait\n\nx | y\n\nhttps://example.com');
    for (const none of [null, undefined, 'x', {}, { type: 'doc' }]) assert.equal(textOfDocument(none), '');
  });

  it('writes plain text as a document, without an empty text, and reads it back', () => {
    const written = documentOf('Un\n\n\nDeux\r\ntrois');
    assert.deepEqual(written, { type: 'doc', version: 1, content: [
      { type: 'paragraph', content: [{ type: 'text', text: 'Un' }] }, { type: 'paragraph', content: [{ type: 'text', text: 'Deux' }, { type: 'hardBreak' }, { type: 'text', text: 'trois' }] },
    ] });
    assert.equal(textOfDocument(written), 'Un\n\nDeux\ntrois');
  });
});

describe('jira ticket', () => {
  it('reads a ticket whole, with what the user may change', async () => {
    const path = '/rest/api/3/issue/SHOP-7';
    const { run } = jira({
      [`GET ${path}`]: { body: { ...ISSUE, fields: { ...ISSUE.fields, description: documentOf('Le panier se vide') } } },
      [`GET ${path}/transitions`]: { body: { transitions: [{ id: '31', name: 'Finir', to: { id: '5', name: 'Terminé', statusCategory: { key: 'done' } } }] } },
      [`GET ${path}/editmeta`]: { body: { fields: { priority: { allowedValues: [{ id: '1', name: 'Highest' }, { id: '10004', name: 'Moyenne' }] }, labels: {}, customfield_10016: {} } } },
      [`GET ${path}/comment`]: { body: { comments: [{ id: '2', author: { displayName: 'Tom' }, created: '2026-12-22T10:00:00.000+0000', body: documentOf('Vu') }, { id: '1', author: {}, created: '2026-12-21T10:00:00.000+0000', body: documentOf('Bug') }] } },
    });
    const ticket = await run('ticket', { key: 'shop-7' }) as Record<string, unknown>;
    assert.equal(ticket.text, 'Le panier se vide');
    assert.deepEqual(ticket.moves, [{ id: '31', name: 'Finir', status: { id: '5', name: 'Terminé', category: 'done' } }]);
    assert.deepEqual((ticket.comments as { text: string }[]).map((comment) => comment.text), ['Bug', 'Vu'], 'the oldest first');
    assert.deepEqual(ticket.priorities, [{ id: '1', name: 'Highest', level: 'urgent' }, { id: '10004', name: 'Moyenne', level: 'normal' }]);
    assert.deepEqual(ticket.can, { assign: false, label: true, estimate: true });
  });

  it('makes one precise write per operation', async () => {
    const path = '/rest/api/3/issue/SHOP-7';
    const meta: Answers = { [`GET ${path}/editmeta`]: { body: { fields: { customfield_10016: {} } } } };
    const cases: [string, Record<string, unknown>, unknown][] = [
      ['move', { move: '31' }, { method: 'POST', path: `${path}/transitions`, body: { transition: { id: '31' } } }],
      ['assign', { person: 'abc:1-2' }, { method: 'PUT', path: `${path}/assignee`, body: { accountId: 'abc:1-2' } }],
      ['assign', { person: null }, { method: 'PUT', path: `${path}/assignee`, body: { accountId: null } }],
      ['prioritize', { priority: '2' }, { method: 'PUT', path, body: { fields: { priority: { id: '2' } } } }],
      ['label', { label: 'web', on: true }, { method: 'PUT', path, body: { update: { labels: [{ add: 'web' }] } } }],
      ['label', { label: 'web' }, { method: 'PUT', path, body: { update: { labels: [{ remove: 'web' }] } } }],
      ['estimate', { points: 5 }, { method: 'PUT', path, body: { fields: { customfield_10016: 5 } } }],
      ['estimate', { points: null }, { method: 'PUT', path, body: { fields: { customfield_10016: null } } }],
      ['comment', { text: ' Vu ' }, { method: 'POST', path: `${path}/comment`, body: { body: documentOf('Vu') } }],
    ];
    for (const [name, args, expected] of cases) {
      const { run, writes } = jira(meta);
      await run(name, { key: 'SHOP-7', ...args });
      assert.deepEqual(writes(), [expected], name);
    }
  });

  it('creates a ticket given to the user, and says when the project would not', async () => {
    const answers: Answers = { 'POST /rest/api/3/issue': { status: 201, body: { id: '1', key: 'SHOP-9' } } };
    const args = { project: '10', kind: '1', title: ' Un\nticket ', text: 'Détail' };
    const { run, writes } = jira(answers);
    assert.deepEqual(await run('create', args), { id: 'SHOP-9', assigned: true });
    assert.deepEqual(writes(), [
      { method: 'POST', path: '/rest/api/3/issue', body: { fields: { project: { id: '10' }, issuetype: { id: '1' }, summary: 'Un ticket', description: documentOf('Détail') } } },
      { method: 'PUT', path: '/rest/api/3/issue/SHOP-9/assignee', body: { accountId: 'me-1' } },
    ]);
    assert.deepEqual(await jira({ ...answers, 'PUT /rest/api/3/issue/SHOP-9/assignee': { status: 400, body: {} } }).run('create', args), { id: 'SHOP-9', assigned: false });
  });

  it('offers only the kinds of ticket that stand alone', async () => {
    const { run } = jira({ 'GET /rest/api/3/issue/createmeta/10/issuetypes': { body: { issueTypes: [{ id: '1', name: 'Bug', subtask: false }, { id: '2', name: 'Sous-tâche', subtask: true }] } } });
    assert.deepEqual(await run('kinds', { project: '10' }), [{ id: '1', name: 'Bug' }]);
  });

  it('refuses arguments that are not what they should be, before any write', async () => {
    const wrong: [string, Record<string, unknown>][] = [
      ['ticket', { key: '../myself' }], ['ticket', { key: 'SHOP-7?x=1' }], ['ticket', {}], ['moves', { key: 'SHOP' }], ['people', { key: 'SHOP-7&project=X' }], ['move', { key: 'SHOP-7', move: 'x' }], ['move', { key: 'SHOP-7' }], ['set', { key: 'SHOP-7', field: 'nope', value: 'x' }],
      ['assign', { key: 'SHOP-7' }], ['assign', { key: 'SHOP-7', person: 'a b' }], ['prioritize', { key: 'SHOP-7', priority: { id: 1 } }], ['label', { key: 'SHOP-7', label: 'a b' }], ['estimate', { key: 'SHOP-7', points: '3' }],
      ['estimate', { key: 'SHOP-7', points: -1 }], ['comment', { key: 'SHOP-7', text: ' ' }], ['comment', { key: 'SHOP-7', text: 'x'.repeat(20_001) }], ['kinds', { project: '1/2' }], ['create', { project: '1', kind: '1', title: '' }], ['tickets', { query: 'x'.repeat(101) }],
    ];
    for (const [name, args] of wrong) {
      const { run, writes } = jira();
      assert.equal((await failure(Promise.resolve().then(() => run(name, args)))).reason, 'failed', `${name} ${JSON.stringify(args).slice(0, 60)}`);
      assert.deepEqual(writes(), []);
    }
  });
});

describe('jira refusals', () => {
  it('tells a sign-in that is refused from a right that is missing', async () => {
    const reason = async (answer: Answers[string]) => (await failure(jira({ 'GET /rest/api/3/myself': answer }).run('me'))).reason;
    assert.equal(await reason({ status: 401, body: '' }), 'disconnected');
    assert.equal(await reason({ status: 403, body: '', headers: { 'X-Seraph-LoginReason': 'AUTHENTICATION_DENIED' } }), 'disconnected');
    assert.equal(await reason({ status: 404, body: '<html>' }), 'disconnected', 'no such site');
    assert.equal(await reason({ body: {} }), 'disconnected', 'read as a stranger');
    assert.equal(await reason({ status: 403, body: { errorMessages: ['No'] } }), 'failed');
    assert.equal(await reason({ status: 500, body: 'oops' }), 'failed');
  });

  it('repeats what Jira says, in short, and never the key', async () => {
    const said = async (body: unknown) => (await failure(jira({ 'POST /rest/api/3/issue/SHOP-7/transitions': { status: 400, body } }).run('move', { key: 'SHOP-7', move: '1' }))).message;
    assert.equal(await said({ errorMessages: [], errors: { resolution: 'Resolution is\nrequired.' } }), 'Resolution is required.');
    assert.equal((await said({ errorMessages: ['x'.repeat(900)] })).length, 240);
    assert.ok(!(await said({ errorMessages: [`bad ${TOKEN}`] })).includes(TOKEN));
    const broken = jiraOperations({ JIRA_SITE: 'down', JIRA_EMAIL: 'a@b.c', JIRA_TOKEN: TOKEN }, async () => { throw new Error(`fetch failed ${TOKEN}`); });
    const error = await failure(broken.me!({}));
    assert.equal(error.reason, 'failed');
    assert.ok(!error.message.includes(TOKEN));
  });

  it('signs each call, follows no redirect and does not wait for ever', async () => {
    const { calls, run } = jira();
    await run('me');
    const { init } = calls[0]!;
    assert.equal(init.redirect, 'error');
    assert.ok(init.signal);
    assert.equal((init.headers as Record<string, string>).Authorization, `Basic ${Buffer.from(`lea@example.com:${TOKEN}`).toString('base64')}`);
  });

  it('gives up on an answer too large', async () => {
    assert.equal((await failure(jira({ 'GET /rest/api/3/myself': { body: 'x'.repeat(9 * 1024 * 1024) } }).run('me'))).reason, 'failed');
  });
});
