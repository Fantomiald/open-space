import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { nameOfAccount } from './account-names.ts';
import type { CliResult } from './forges.ts';
import type { Json } from './json.ts';
import { githubOperations, searchOf } from './mod-github.ts';
import { jiraAccountOperations } from './mod-jira-account.ts';
import { linearOperations } from './mod-linear.ts';
import type { ToolAccess } from './mod-sentry.ts';
import { plainText } from './tool-answers.ts';
import { ToolCallError } from './tool-calls.ts';

const STATUS = { id: '3', name: 'In progress', statusCategory: { id: 4, key: 'indeterminate', name: 'In Progress' } };
const PROJECT = { id: '10', key: 'WEB', name: 'Web' };
const NODE = {
  id: '100', key: 'WEB-12', webUrl: 'https://acme.atlassian.net/browse/WEB-12',
  fields: { summary: 'Fix the cart', status: STATUS, project: PROJECT, labels: ['front'], issuetype: { id: '1', name: 'Bug' }, priority: { id: '2', name: 'High' }, assignee: { accountId: 'me-1', displayName: 'Ana' }, description: '## Steps\n\n- **Open** the [cart](https://x.y)', customFields: { 'Story Points': { id: 'customfield_10073', value: 3 } } },
};
const JIRA: Record<string, Json> = {
  getAccessibleAtlassianResources: { data: { resources: [{ cloudId: 'wiki', url: 'https://docs.atlassian.net', products: [{ id: 'confluence' }] }, { cloudId: 'cloud', url: 'https://acme.atlassian.net', products: [{ id: 'jira-software' }] }] } },
  atlassianUserInfo: { data: { account_id: 'me-1', name: 'Ana' } },
  searchJiraIssuesUsingJql: { issues: { nodes: [NODE], pageInfo: { hasNextPage: true, endCursor: null } } },
  getJiraIssue: { issues: { nodes: [{ ...NODE, editableFields: { assignee: { name: 'Assignee' }, labels: {}, customfield_10073: { name: 'Story Points' }, priority: { allowedValues: [{ id: '1', name: 'Highest' }, { id: '4', name: 'Low' }] } } }] } },
  listJiraIssueComments: { data: { total: 2, comments: [{ id: '2', author: { displayName: 'Bo' }, created: '2026-12-02T00:00:00Z', body: 'two' }, { id: '1', author: { displayName: 'Ana' }, created: '2026-12-01T00:00:00Z', body: 'one' }] } },
  listJiraIssueTransitions: { transitions: [{ id: '31', name: 'Finish', to: { id: '9', name: 'Done', statusCategory: { key: 'done' } } }] },
  listJiraIssueAssignableUsers: { items: [{ accountId: 'me-1', displayName: 'Ana', active: true }, { accountId: 'old', displayName: 'Old', active: false }] },
  listJiraProjects: { values: [PROJECT] },
  listJiraProjectIssueTypesMetadata: { issueTypes: [{ id: '1', name: 'Bug', subtask: false }, { id: '5', name: 'Sub-task', subtask: true }] },
  createJiraIssue: { data: { id: '101', key: 'WEB-13' } },
};
const PRIMARY = ['getAccessibleAtlassianResources', 'atlassianUserInfo', 'getJiraIssue', 'listJiraIssueComments', 'searchJiraIssuesUsingJql', 'createJiraIssue', 'editJiraIssue', 'transitionJiraIssue', 'addOrEditJiraIssueComment', 'executeRead', 'executeWrite'];
const READ_ONLY = PRIMARY.filter((name) => !/^(create|edit|transition|add|executeWrite)/.test(name));

function access(answers: Record<string, Json>, names: readonly string[], fails: Record<string, ToolCallError> = {}) {
  const calls: [string, Json][] = [];
  const answer = async (name: string, args: Json): Promise<Json> => {
    const through = name.startsWith('execute'), asked = through ? String(args.name) : name;
    calls.push([asked, through ? args.inputs as Json : args]);
    if (fails[asked]) throw fails[asked];
    return answers[asked] ?? {};
  };
  const tool: ToolAccess = { names: async () => new Set(names), takes: async () => true, forget: () => {}, call: answer, act: answer };
  return { tool, calls };
}
let accounts = 0;
function jira(names = PRIMARY, fails: Record<string, ToolCallError> = {}) {
  const { tool, calls } = access(JIRA, names, fails);
  return { operations: jiraAccountOperations(`account-${++accounts}`, tool), calls };
}

describe('a mod’s Jira through a connection', () => {
  it('lists the tickets of the site that has Jira, with their points', async () => {
    const { operations, calls } = jira();
    const { tickets, more } = await operations.tickets({ mine: true, query: '' }) as { tickets: Json[]; more: boolean };
    assert.equal(more, true);
    assert.deepEqual({ ...tickets[0], status: (tickets[0].status as Json).category, priority: (tickets[0].priority as Json).level }, {
      id: 'WEB-12', key: 'WEB-12', title: 'Fix the cart', url: 'https://acme.atlassian.net/browse/WEB-12', status: 'doing', priority: 'high', person: { id: 'me-1', name: 'Ana', me: true },
      labels: [{ id: 'front', name: 'front' }], points: 3, kind: 'Bug', place: { id: 'WEB', name: 'Web' },
    });
    const search = calls.filter(([name]) => name === 'searchJiraIssuesUsingJql').at(-1)?.[1];
    assert.equal(search?.cloudId, 'cloud');
    assert.match(String(search?.jql), /assignee = currentUser\(\)/);
    assert.ok(Array.isArray(search?.fields) && search.fields.includes('customfield_10073'));
  });

  it('tells the category of a status when the search gives only its name', async () => {
    const statuses = [['To Do', 'To Do'], ['Review', 'In Progress'], ['DONE', 'Done'], ['Recette', 'En cours'], ['Livré', 'Terminé']];
    const issues = statuses.map(([name, category], index) => ({ ...NODE, key: `WEB-${index + 1}`, fields: { ...NODE.fields, status: { name, statusCategory: { name: category } } } }));
    const { tool } = access({ ...JIRA, searchJiraIssuesUsingJql: { data: { isLast: true, issues } } }, PRIMARY);
    const { tickets } = await jiraAccountOperations(`account-${++accounts}`, tool).tickets({ mine: true }) as { tickets: Json[] };
    assert.deepEqual(tickets.map(({ status }) => [(status as Json).name, (status as Json).category]), [['To Do', 'todo'], ['Review', 'doing'], ['DONE', 'done'], ['Recette', 'doing'], ['Livré', 'done']]);
  });

  it('reads a ticket with what can be changed', async () => {
    const ticket = await jira().operations.ticket({ key: 'web-12' }) as Json;
    assert.equal(ticket.text, 'Steps\n\n- Open the cart');
    assert.deepEqual((ticket.comments as Json[]).map((each) => each.text), ['one', 'two']);
    assert.deepEqual((ticket.moves as Json[]).map((move) => [move.id, (move.status as Json).name, (move.status as Json).category]), [['31', 'Done', 'done']]);
    assert.deepEqual(ticket.can, { assign: true, label: true, estimate: true });
    assert.deepEqual((ticket.priorities as Json[]).map((each) => each.level), ['urgent', 'low']);
  });

  it('reads a ticket answered alone, whose priority and people come without an id', async () => {
    const parts = { status: { name: 'Review', statusCategory: { name: 'In Progress' } }, priority: { name: 'Low' }, subtasks: [{ key: 'WEB-99', fields: { summary: 'Not this one' } }] };
    const alone = { data: { editableFields: { priority: { allowedValues: [{ id: '1', name: 'Highest' }, { id: '4', name: 'Low' }] } }, key: 'WEB-12', fields: { ...NODE.fields, ...parts } } };
    const listed = { data: { isLast: true, issues: [{ ...NODE, fields: { ...NODE.fields, ...parts, assignee: { displayName: 'Ana' } } }] } };
    const { tool } = access({ ...JIRA, getJiraIssue: alone, searchJiraIssuesUsingJql: listed }, PRIMARY);
    const operations = jiraAccountOperations(`account-${++accounts}`, tool);
    const ticket = await operations.ticket({ key: 'WEB-12' }) as Json;
    assert.equal(ticket.title, 'Fix the cart');
    assert.deepEqual(ticket.priority, { id: '4', name: 'Low', level: 'low' });
    const { tickets } = await operations.tickets({ mine: true }) as { tickets: Json[] };
    assert.equal((tickets[0].priority as Json).name, 'Low');
    assert.equal((tickets[0].person as Json).name, 'Ana');
  });

  it('changes a ticket as the page asks', async () => {
    const { operations, calls } = jira();
    const last = () => { const [name, { cloudId, issueIdOrKey, ...sent }] = calls.at(-1) ?? ['', {}]; return [name, cloudId, issueIdOrKey, sent]; };
    await operations.move({ key: 'WEB-12', move: '31' });
    assert.deepEqual(last(), ['transitionJiraIssue', 'cloud', 'WEB-12', { transition: { id: '31' } }]);
    await operations.assign({ key: 'WEB-12', person: null });
    assert.deepEqual(last(), ['editJiraIssue', 'cloud', 'WEB-12', { fields: [{ id: 'assignee', value: null }] }]);
    await operations.label({ key: 'WEB-12', label: 'back', on: true });
    assert.deepEqual(last(), ['editJiraIssue', 'cloud', 'WEB-12', { fields: [{ id: 'labels', value: ['front', 'back'] }] }]);
    await operations.estimate({ key: 'WEB-12', points: 5 });
    assert.deepEqual(last(), ['editJiraIssue', 'cloud', 'WEB-12', { fields: [{ id: 'customfield_10073', value: 5 }] }]);
    await operations.comment({ key: 'WEB-12', text: 'ok' });
    assert.deepEqual(last(), ['addOrEditJiraIssueComment', 'cloud', 'WEB-12', { commentBody: 'ok' }]);
  });

  it('offers where to create, and creates', async () => {
    const { operations, calls } = jira();
    assert.deepEqual(await operations.projects({}), [{ id: 'WEB', key: 'WEB', name: 'Web' }]);
    assert.deepEqual(await operations.kinds({ project: 'WEB' }), [{ id: 'Bug', name: 'Bug' }]);
    assert.deepEqual(await operations.people({ key: 'WEB-12' }), [{ id: 'me-1', name: 'Ana' }]);
    assert.deepEqual(await operations.create({ project: 'WEB', kind: 'Bug', title: 'New one' }), { id: 'WEB-13', assigned: true });
    assert.deepEqual(calls.find(([name]) => name === 'createJiraIssue')?.[1], { cloudId: 'cloud', projectKey: 'WEB', issueType: 'Bug', summary: 'New one' });
  });

  it('says so when the connection only reads, is lost, or is refused', async () => {
    const reading = jira(READ_ONLY).operations;
    await assert.rejects(async () => reading.move({ key: 'WEB-12', move: '31' }), { reason: 'failed', message: /lire Jira|only read Jira/ });
    assert.deepEqual((await reading.ticket({ key: 'WEB-12' }) as Json).can, { assign: false, label: false, estimate: false });
    await assert.rejects(async () => jira(PRIMARY, { getAccessibleAtlassianResources: new ToolCallError('signedOut') }).operations.tickets({}), { reason: 'disconnected' });
    await assert.rejects(async () => jira(PRIMARY, { searchJiraIssuesUsingJql: new ToolCallError('refused', 'app not installed') }).operations.tickets({}), { reason: 'failed', message: /app not installed/ });
    assert.deepEqual(await jira(PRIMARY, { searchJiraIssuesUsingJql: new ToolCallError('refused', 'no') }).operations.tickets({ query: 'WEB-999' }), { tickets: [], more: false });
  });

  it('refuses what the page has no business asking, before anything is sent', async () => {
    const { operations, calls } = jira();
    for (const [name, args] of [['move', { key: '../x', move: '1' }], ['move', { key: 'WEB-1', move: '' }], ['create', { project: 'a/b', kind: 'Bug', title: 'x' }], ['comment', { key: 'WEB-1', text: ' ' }], ['estimate', { key: 'WEB-1', points: -1 }]] as const) {
      await assert.rejects(async () => operations[name](args), { reason: 'failed' }, name);
    }
    assert.equal(calls.length, 0);
  });
});

const ISSUE = { id: 'ENG-4', uuid: 'u', title: 'Slow list', url: 'https://linear.app/acme/issue/ENG-4/slow', priority: { value: 2, name: 'High' }, estimate: 3, status: 'In Progress', statusType: 'started', labels: ['bug'], assignee: 'Ana', assigneeId: 'user-1', team: 'Engineering', teamId: 'team-1', updatedAt: new Date().toISOString(), description: 'It **lags**' };
const LINEAR: Record<string, Json> = {
  get_user: { id: 'user-1', name: 'Ana', email: 'ana@example.com' },
  list_issues: { issues: [ISSUE, { ...ISSUE, id: 'ENG-2', status: 'Done', statusType: 'completed', updatedAt: '2020-01-01T00:00:00Z' }], hasNextPage: false },
  get_issue: ISSUE,
  list_comments: { comments: [{ id: 'c1', body: 'Seen', author: { name: 'Bo' }, createdAt: '2026-12-01' }] },
  list_issue_statuses: { items: [{ id: 's3', type: 'completed', name: 'Done' }, { id: 's1', type: 'unstarted', name: 'Todo' }, { id: 's2', type: 'started', name: 'In Progress' }] },
  list_users: { users: [{ id: 'user-1', name: 'Ana', isActive: true }, { id: 'user-2', name: 'Gone', isActive: false }] },
  list_issue_labels: { labels: [{ id: 'l1', name: 'bug' }] },
  list_teams: { teams: [{ id: 'team-1', name: 'Engineering' }] },
  save_issue: { ...ISSUE, id: 'ENG-5' },
};

describe('a mod’s Linear through a connection', () => {
  it('lists my tickets, but those done long ago', async () => {
    const { tool, calls } = access(LINEAR, Object.keys(LINEAR));
    const { tickets } = await linearOperations(tool).tickets({ mine: true, query: '' }) as { tickets: Json[] };
    assert.deepEqual(tickets.map((each) => each.key), ['ENG-4']);
    assert.deepEqual([tickets[0].points, (tickets[0].status as Json).category, (tickets[0].priority as Json).level, tickets[0].person], [3, 'doing', 'high', { id: 'user-1', name: 'Ana', me: true }]);
    assert.equal(calls.find(([name]) => name === 'list_issues')?.[1].assignee, 'me');
  });

  it('reads a ticket, its moves in order, and changes it', async () => {
    const { tool, calls } = access(LINEAR, [...Object.keys(LINEAR), 'save_comment']);
    const operations = linearOperations(tool), ticket = await operations.ticket({ key: 'ENG-4' }) as Json;
    assert.deepEqual((ticket.moves as Json[]).map((move) => move.name), ['Todo', 'Done']);
    assert.deepEqual([ticket.text, ticket.people, ticket.labelling], ['It lags', [{ id: 'user-1', name: 'Ana' }], { options: [{ id: 'bug', name: 'bug' }] }]);
    await operations.move({ key: 'ENG-4', move: 's3' });
    assert.deepEqual(calls.at(-1), ['save_issue', { id: 'ENG-4', state: 's3' }]);
    await operations.label({ key: 'ENG-4', label: 'bug', on: false });
    assert.deepEqual(calls.at(-1), ['save_issue', { id: 'ENG-4', removeLabels: ['bug'] }]);
    assert.deepEqual(await operations.create({ project: 'team-1', title: 'New' }), { id: 'ENG-5', assigned: true });
  });

  it('says so when the connection only reads', async () => {
    const { tool } = access(LINEAR, Object.keys(LINEAR).filter((name) => name !== 'save_issue'));
    await assert.rejects(async () => linearOperations(tool).move({ key: 'ENG-4', move: 's3' }), { reason: 'failed', message: /lire Linear|only read Linear/ });
    assert.equal((await linearOperations(tool).ticket({ key: 'ENG-4' }) as Json).people, null);
  });
});

describe('a mod’s GitHub through gh', () => {
  it('writes the search itself, from what the page may ask', () => {
    assert.equal(searchOf('pr', {}), 'is:pr archived:false is:open author:@me sort:updated-desc');
    assert.equal(searchOf('pr', { role: 'all', state: 'merged', repos: ['acme/site'], owners: ['nova'] }), 'is:pr archived:false is:merged repo:acme/site user:nova sort:updated-desc');
    for (const args of [{ role: 'toString' }, { role: 'all' }, { state: 'x' }, { repos: ['acme/site is:public'] }, { owners: 'acme' }]) assert.throws(() => searchOf('pr', args as Json), { reason: 'failed' });
    assert.throws(() => searchOf('issue', { state: 'merged' }), { reason: 'failed' });
  });

  it('reads the pull requests, and says what gh said', async () => {
    const pull = { number: 7, title: 'Cart', url: 'https://github.com/acme/site/pull/7', state: 'OPEN', isDraft: false, repository: { nameWithOwner: 'acme/site' }, reviewDecision: 'CHANGES_REQUESTED', mergeable: 'CONFLICTING', labels: { nodes: [{ name: 'ui', color: 'ff0000' }] }, commits: { nodes: [{ commit: { statusCheckRollup: { state: 'FAILURE' } } }] } };
    const gh = (result: Partial<CliResult>) => githubOperations(async () => ({ code: 0, stdout: '', stderr: '', ...result }));
    const { pulls, total } = await gh({ stdout: JSON.stringify({ data: { search: { issueCount: 1, nodes: [pull, {}] } } }) }).pulls({}) as { pulls: Json[]; total: number };
    assert.equal(total, 1);
    assert.equal(pulls.length, 1);
    assert.deepEqual([pulls[0].repo, pulls[0].checks, pulls[0].review, pulls[0].conflicts, pulls[0].state], ['acme/site', 'failed', 'changes', true, 'open']);
    await assert.rejects(async () => gh({ code: 1, stderr: 'gh: not logged in' }).pulls({}), { message: /not logged in/ });
    await assert.rejects(async () => gh({ code: 127, missing: true }).pulls({}), { message: /gh/ });
  });
});

describe('the name of an account', () => {
  it('is its site or its workspace', async () => {
    assert.equal(await nameOfAccount('atlassian', async () => JIRA.getAccessibleAtlassianResources), 'Acme');
    assert.equal(await nameOfAccount('linear', async () => LINEAR.list_issues), 'Acme');
    assert.equal(await nameOfAccount('sentry', async () => ({ organizations: [{ slug: 'nova' }] })), 'Nova');
    assert.equal(await nameOfAccount('sentry', async () => ({ organizations: [{ slug: 'nova' }, { slug: 'acme' }] })), '');
    assert.equal(await nameOfAccount('notion', async () => ({})), '');
    assert.equal(await nameOfAccount('linear', async () => { throw new Error('down'); }), '');
  });
});

it('keeps only the words of a text written in Markdown or HTML', () => {
  assert.equal(plainText('<p>One &amp; two</p><ul><li>three</li></ul>'), 'One & two\n- three');
  assert.equal(plainText('a < b and b > c'), 'a < b and b > c');
});
