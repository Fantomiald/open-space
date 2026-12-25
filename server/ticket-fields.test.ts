import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import type { Json } from './json.ts';
import { SERVICE_ACTIONS } from './mod-actions.ts';
import { githubOperations } from './mod-github.ts';
import { jiraAccountOperations } from './mod-jira-account.ts';
import { documentOf, jiraOperations } from './mod-jira.ts';
import { linearOperations } from './mod-linear.ts';
import { sentryOperations, type ToolAccess } from './mod-sentry.ts';
import { ServiceError } from './mod-services.ts';
import { checkedValue, fieldsToFill, type TicketField } from './ticket-fields.ts';
import { refusalIn } from './tool-answers.ts';
import { ToolCallError } from './tool-calls.ts';

const CUSTOM = 'com.atlassian.jira.plugin.system.customfieldtypes';
const described = (name: string, inputType: string, fieldType: string, more: Json = {}) => ({ name, required: false, schema: { inputType, fieldType }, operations: ['set'], ...more });
// the shape of Atlassian's own answers
const EDITABLE = {
  summary: described('Summary', 'string', 'summary', { required: true }),
  issuetype: { ...described('Issue Type', 'issuetype', 'issuetype'), operations: [] },
  parent: described('Parent', 'issuelink', 'parent'),
  customfield_10010: described('Sprint', 'array', 'com.pyxis.greenhopper.jira:gh-sprint'),
  customfield_10000: described('Development', 'any', 'com.atlassian.jira.plugins.jira-development-integration-plugin:devsummarycf'),
  customfield_10011: described('Rank', 'any', 'com.pyxis.greenhopper.jira:gh-lexo-rank'),
  customfield_10202: described('Outcome', 'string', `${CUSTOM}:textfield`, { required: true }),
  customfield_10201: described('Deliverable URL', 'string', `${CUSTOM}:url`),
  customfield_10028: described('Story point estimate', 'number', 'com.pyxis.greenhopper.jira:jsw-story-points'),
  customfield_10018: described('Flagged', 'array', `${CUSTOM}:multicheckboxes`, { allowedValues: [{ id: '10003', value: 'Blocked' }] }),
  customfield_10040: described('Team size', 'option', `${CUSTOM}:select`, { allowedValues: [{ id: '1', value: 'Small' }, { id: '2', value: 'Big' }] }),
  duedate: described('Due date', 'date', 'duedate'),
  environment: described('Environment', 'string', 'environment'),
};
const ISSUE = {
  data: {
    editableFields: EDITABLE, id: '66', key: 'WEB-12',
    fields: {
      summary: 'Cart', status: { name: 'In Progress', statusCategory: { name: 'In Progress' } }, issuetype: { id: '1', name: 'Task' }, labels: [], duedate: '2027-01-08', reporter: { accountId: 'r', displayName: 'Bo' },
      parent: { key: 'WEB-1', fields: { summary: 'Audit' } },
      customFields: { Rank: { id: 'customfield_10011', value: '0|i' }, Outcome: { id: 'customfield_10202', value: 'It works' }, 'Story point estimate': { id: 'customfield_10028', value: 3 }, Sprint: { id: 'customfield_10010', value: [{ id: 1, name: 'S1', state: 'closed' }, { id: 2, name: 'S2', state: 'active' }] } },
    },
  },
};
const TRANSITIONS = { data: { transitions: [
  { id: '41', name: 'Review', to: { name: 'Review', statusCategory: { key: 'indeterminate' } }, hasScreen: false, isAvailable: true, fields: {} },
  { id: '61', name: 'Close', to: { name: 'DONE', statusCategory: { key: 'done' } }, hasScreen: true, fields: { resolution: { name: 'Reason', required: true, schema: { type: 'option' }, allowedValues: [{ id: '7', name: 'Fixed' }] } } },
] } };
const ANSWERS: Record<string, Json> = {
  getAccessibleAtlassianResources: { data: { resources: [{ cloudId: 'cloud', url: 'https://acme.atlassian.net', products: [{ id: 'jira' }] }] } },
  atlassianUserInfo: { data: { account_id: 'me-1' } }, getJiraIssue: ISSUE, listJiraIssueTransitions: TRANSITIONS, listJiraIssueComments: { data: { comments: [] } },
  listJiraProjectIssueTypesMetadata: { data: { issueTypes: [{ id: '10008', name: 'Task', subtask: false }] } },
  getJiraIssueTypeMetaWithFields: { data: { fields: [{ fieldId: 'customfield_10202', name: 'Outcome', required: true, schema: { type: 'string' } }, { fieldId: 'project', name: 'Project', required: true, schema: { type: 'project' } }, { fieldId: 'summary', name: 'Summary', required: true, schema: { type: 'string' } }] } },
  createJiraIssue: { data: { key: 'WEB-13' } },
};
let accounts = 0;
function jira(refusals: Record<string, string> = {}, names = ['getAccessibleAtlassianResources', 'atlassianUserInfo', 'getJiraIssue', 'listJiraIssueComments', 'createJiraIssue', 'editJiraIssue', 'transitionJiraIssue', 'executeRead']) {
  const writes: [string, Json][] = [];
  const answer = async (name: string, args: Json): Promise<Json> => {
    const asked = name === 'executeRead' ? String(args.name) : name;
    if (/^(edit|transition|create)/.test(asked)) { const { cloudId: _site, issueIdOrKey: _key, ...sent } = args; writes.push([asked, sent]); }
    if (refusals[asked]) throw new ToolCallError('refused', refusals[asked]);
    return ANSWERS[asked] ?? {};
  };
  const tool: ToolAccess = { names: async () => new Set(names), takes: async () => true, forget: () => {}, call: answer, act: answer };
  return { operations: jiraAccountOperations(`fields-${++accounts}`, tool), writes };
}
const refusal = async (asked: Promise<unknown>) => { try { await asked; } catch (error) { assert.ok(error instanceof ServiceError); return error; } return assert.fail('went through'); };
const GUARD = '{"error":true,"message":"Deliverable URL must be filled before a review","statusCode":400}';

describe('the fields of a Jira ticket', () => {
  it('are read whatever the project calls them, without the rows drawn apart nor what cannot be shown', async () => {
    const { fields } = await jira().operations.ticket!({ key: 'WEB-12' }) as { fields: TicketField[] };
    assert.deepEqual(fields.map(({ name, kind, value }) => [name, kind, value]), [
      ['Deliverable URL', 'url', null], ['Story point estimate', 'number', 3], ['Outcome', 'text', 'It works'], ['Flagged', 'choices', []], ['Team size', 'choice', null], ['Due date', 'date', '2027-01-08'],
      ['Sprint', 'shown', 'S2'], ['Parent', 'shown', 'WEB-1 · Audit'], ['Reporter', 'shown', 'Bo'],
    ]);
    assert.equal(fields[1]?.points, true);
    assert.equal(fields[2]?.required, true);
  });

  it('are only shown when the connection cannot write', async () => {
    const { fields } = await jira({}, ['getAccessibleAtlassianResources', 'atlassianUserInfo', 'getJiraIssue', 'listJiraIssueComments', 'executeRead']).operations.ticket!({ key: 'WEB-12' }) as { fields: TicketField[] };
    assert.ok(fields.every((field) => field.kind === 'shown'));
    assert.ok(fields.some((field) => field.name === 'Story point estimate' && field.value === '3'));
  });

  it('are set by name, in the format Atlassian documents', async () => {
    const cases: [string, unknown, unknown][] = [
      ['deliverable url', 'https://github.com/acme/site/pull/7', { id: 'customfield_10201', value: 'https://github.com/acme/site/pull/7' }], ['Story point estimate', '5', { id: 'customfield_10028', value: 5 }],
      ['Team size', 'big', { id: 'customfield_10040', value: { id: '2' } }], ['Flagged', ['Blocked'], { id: 'customfield_10018', value: [{ id: '10003' }] }], ['duedate', null, { id: 'duedate', value: null }],
    ];
    for (const [field, value, expected] of cases) {
      const { operations, writes } = jira();
      await operations.set!({ key: 'WEB-12', field, value });
      assert.deepEqual(writes, [['editJiraIssue', { fields: [expected] }]], field);
    }
  });

  it('refuse what does not fit before anything is written, and say what would', async () => {
    const { operations, writes } = jira();
    assert.match((await refusal(operations.set!({ key: 'WEB-12', field: 'Nope', value: 'x' }))).message, /Deliverable URL/);
    assert.match((await refusal(operations.set!({ key: 'WEB-12', field: 'Team size', value: 'Huge' }))).message, /Small, Big/);
    for (const [field, value] of [['Deliverable URL', 'javascript:alert(1)'], ['Due date', '8/1/27'], ['Story point estimate', 'x'], ['Sprint', 'S3'], ['Rank', '1']]) await refusal(operations.set!({ key: 'WEB-12', field, value }));
    assert.deepEqual(writes, []);
  });
});

describe('moving a Jira ticket', () => {
  it('goes to a status by its name, the fields given filled first', async () => {
    const { operations, writes } = jira();
    await operations.move!({ key: 'WEB-12', move: 'review', set: { 'Deliverable URL': 'https://x.y/7' } });
    assert.deepEqual(writes, [['editJiraIssue', { fields: [{ id: 'customfield_10201', value: 'https://x.y/7' }] }], ['transitionJiraIssue', { transition: { id: '41' } }]]);
    assert.match((await refusal(operations.move!({ key: 'WEB-12', move: 'Shipped' }))).message, /Review, DONE/);
  });

  it('says in plain words why the workflow refuses, with the field to fill', async () => {
    const error = await refusal(jira({ transitionJiraIssue: GUARD }).operations.move!({ key: 'WEB-12', move: '41' }));
    assert.match(error.message, /: Deliverable URL must be filled before a review$/);
    assert.deepEqual(error.fields.map((field) => field.id), ['customfield_10201']);
    const unnamed = await refusal(jira({ transitionJiraIssue: 'Ask your lead' }).operations.move!({ key: 'WEB-12', move: '41' }));
    assert.match(unnamed.message, /Ask your lead$/);
    assert.deepEqual(unnamed.fields, []);
  });

  it('knows what the move itself asks for, and gives it with the move', async () => {
    const { operations, writes } = jira();
    const moves = await operations.moves!({ key: 'WEB-12' }) as { needs?: TicketField[] }[];
    assert.deepEqual(moves.map(({ needs }) => needs?.map((field) => field.name)), [undefined, ['Reason']]);
    await operations.move!({ key: 'WEB-12', move: '61', set: { Reason: 'Fixed' } });
    assert.deepEqual(writes, [['transitionJiraIssue', { transition: { id: '61' }, fields: [{ id: 'resolution', value: { id: '7' } }] }]]);
  });
});

describe('creating a Jira ticket', () => {
  it('asks for the fields its project requires', async () => {
    const { operations, writes } = jira();
    assert.deepEqual((await operations.needs!({ project: 'WEB', kind: 'Task' }) as TicketField[]).map((field) => field.name), ['Outcome']);
    await operations.create!({ project: 'WEB', kind: 'Task', title: 'New', set: { customfield_10202: 'Done well' } });
    assert.deepEqual(writes[0], ['createJiraIssue', { projectKey: 'WEB', issueType: 'Task', summary: 'New', fields: [{ id: 'customfield_10202', value: 'Done well' }] }]);
    const refused = await refusal(jira({ createJiraIssue: '{"errors":{"customfield_10202":"Required"}}' }).operations.create!({ project: 'WEB', kind: 'Task', title: 'New' }));
    assert.deepEqual(refused.fields.map((field) => field.name), ['Outcome']);
  });
});

describe('a Jira connected by a key', () => {
  const path = '/rest/api/3/issue/WEB-12';
  function rest(answers: Record<string, { status?: number; body: unknown }>) {
    const writes: [string, string, unknown][] = [];
    const operations = jiraOperations({ JIRA_SITE: 'acme', JIRA_EMAIL: 'a@example.com', JIRA_TOKEN: 'tok' }, async (address, init) => {
      const { pathname } = new URL(address), method = init.method ?? 'GET';
      if (method !== 'GET') writes.push([method, pathname, JSON.parse(String(init.body))]);
      const answer = answers[`${method} ${pathname}`];
      return answer ? Response.json(answer.body, { status: answer.status ?? 200 }) : new Response(null, { status: 204 });
    });
    return { operations, writes };
  }
  const editmeta = { fields: {
    customfield_1: { name: 'Deliverable URL', required: false, schema: { type: 'string', custom: `${CUSTOM}:url` }, operations: ['set'] },
    customfield_2: { name: 'Notes', required: false, schema: { type: 'string', custom: `${CUSTOM}:textarea` }, operations: ['set'] },
    customfield_3: { name: 'Owner', required: false, schema: { type: 'user', custom: `${CUSTOM}:userpicker` }, operations: ['set'] },
  } };
  const answers = { [`GET ${path}/editmeta`]: { body: editmeta }, [`GET ${path}`]: { body: { key: 'WEB-12', fields: { customfield_2: documentOf('Plain') } } } };

  it('fills a field as its API takes it', async () => {
    const { operations, writes } = rest(answers);
    await operations.set!({ key: 'WEB-12', field: 'Owner', value: 'abc:1' });
    await operations.set!({ key: 'WEB-12', field: 'Notes', value: 'Hi' });
    assert.deepEqual(writes, [['PUT', path, { fields: { customfield_3: { accountId: 'abc:1' } } }], ['PUT', path, { fields: { customfield_2: documentOf('Hi') } }]]);
  });

  it('never offers to rewrite a text whose layout would be lost', async () => {
    const rich = { type: 'doc', version: 1, content: [{ type: 'bulletList', content: [{ type: 'listItem', content: [{ type: 'paragraph', content: [{ type: 'text', text: 'a' }] }] }] }] };
    const { operations, writes } = rest({ ...answers, [`GET ${path}`]: { body: { key: 'WEB-12', fields: { customfield_2: rich } } } });
    await refusal(operations.set!({ key: 'WEB-12', field: 'Notes', value: 'Hi' }));
    assert.deepEqual(writes, []);
  });

  it('names the field a refused move is about', async () => {
    const { operations } = rest({ ...answers, [`POST ${path}/transitions`]: { status: 400, body: { errorMessages: [], errors: { customfield_1: 'Needed' } } } });
    const error = await refusal(operations.move!({ key: 'WEB-12', move: '41' }));
    assert.deepEqual([error.message, error.fields.map((field) => field.name)], ['Needed', ['Deliverable URL']]);
  });
});

describe('the fields of a Linear ticket', () => {
  const issue = { id: 'ENG-4', title: 'Slow', status: 'Todo', statusType: 'unstarted', team: 'Eng', teamId: 'team-1', dueDate: '2027-01-08', project: 'Cart', attachments: [{ title: 'PR', url: 'https://x.y/1' }] };
  function linear(takes: (argument: string) => boolean) {
    const writes: Json[] = [];
    const answers: Record<string, Json> = { get_issue: issue, list_issue_statuses: { items: [{ id: 's3', type: 'completed', name: 'Done' }] }, list_projects: { projects: [{ id: 'p1', name: 'Cart' }, { id: 'p2', name: 'Pay' }] }, list_cycles: { cycles: [{ id: 'c1', number: 4 }] } };
    const answer = async (name: string, args: Json) => { if (name === 'save_issue') writes.push(args); return answers[name] ?? {}; };
    const tool: ToolAccess = { names: async () => new Set([...Object.keys(answers), 'save_issue', 'list_comments', 'get_user']), takes: async (_name, argument) => takes(argument), forget: () => {}, call: answer, act: answer };
    return { operations: linearOperations(tool), writes };
  }

  it('are its links, due date, project and cycle, when its server takes them', async () => {
    const { operations, writes } = linear(() => true);
    const { fields } = await operations.ticket!({ key: 'ENG-4' }) as { fields: TicketField[] };
    assert.deepEqual(fields.map(({ id, value }) => [id, value]), [['links', [{ title: 'PR', url: 'https://x.y/1' }]], ['dueDate', '2027-01-08'], ['project', 'p1'], ['cycle', null]]);
    await operations.set!({ key: 'ENG-4', field: 'Links', value: 'https://x.y/2' });
    await operations.set!({ key: 'ENG-4', field: 'Cycle', value: 'Cycle 4' });
    await operations.move!({ key: 'ENG-4', move: 'done', set: { project: 'Pay' } });
    assert.deepEqual(writes, [{ id: 'ENG-4', links: [{ url: 'https://x.y/2', title: 'https://x.y/2' }] }, { id: 'ENG-4', cycle: 'c1' }, { id: 'ENG-4', project: 'p2' }, { id: 'ENG-4', state: 's3' }]);
    assert.deepEqual((await linear(() => false).operations.ticket!({ key: 'ENG-4' }) as { fields: TicketField[] }).fields, []);
  });
});

describe('fields and refusals', () => {
  const field = (id: string, name: string): TicketField => ({ id, name, kind: 'text', value: null, required: false });

  it('finds a field in a refusal by its whole name only', () => {
    const fields = [field('1', 'URL'), field('2', 'Deliverable URL'), field('3', 'Team')];
    assert.deepEqual(fieldsToFill(fields, 'Teams must agree on the curls').map(({ id }) => id), []);
    assert.deepEqual(fieldsToFill(fields, 'The team is missing').map(({ id }) => id), ['3']);
    assert.deepEqual(fieldsToFill(fields, 'x', ['2']).map(({ id }) => id), ['2']);
  });

  it('empties a list with a list and anything else with null', () => {
    assert.equal(checkedValue(field('1', 'A'), ''), null);
    assert.deepEqual(checkedValue({ ...field('1', 'A'), kind: 'words' }, null), []);
  });

  it('reads the words of a refusal out of its JSON', () => {
    assert.deepEqual(refusalIn(GUARD), { said: 'Deliverable URL must be filled before a review', named: [] });
    assert.deepEqual(refusalIn('Bad Request: {"errorMessages":["No"],"errors":{"a":"Fill it"}}'), { said: 'No Fill it', named: ['a'] });
    assert.deepEqual(refusalIn('plain {words}'), { said: 'plain {words}', named: [] });
  });
});

describe('what an agent is told of each service', () => {
  it('names every operation there is, and no other', () => {
    const tool: ToolAccess = { names: async () => new Set(), takes: async () => false, forget: () => {}, call: async () => ({}), act: async () => ({}) };
    const services = { jira: [jiraAccountOperations('told', tool), jiraOperations({})], linear: [linearOperations(tool)], sentry: [sentryOperations(tool)], github: [githubOperations(async () => ({ code: 0, stdout: '', stderr: '' }))] };
    for (const [name, all] of Object.entries(services)) for (const operations of all) assert.deepEqual(SERVICE_ACTIONS[name as keyof typeof services].map((each) => each.name).sort(), Object.keys(operations).sort(), name);
  });
});
