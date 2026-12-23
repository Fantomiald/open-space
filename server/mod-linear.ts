import { st } from './i18n/index.ts';
import { asArray, asJson, asString, type Json } from './json.ts';
import type { ToolAccess } from './mod-sentry.ts';
import { ServiceError, type ServiceOperations } from './mod-services.ts';
import { asker, plainText, recordIn, rowsIn, unlessDisconnected } from './tool-answers.ts';

const ISSUE = /^[A-Za-z][A-Za-z0-9]{0,19}-\d{1,9}$/;
const ID = /^[\w-]{1,64}$/;
const LABEL = /^[^\n]{1,255}$/;
const MAX_QUERY = 100, MAX_TITLE = 255, MAX_TEXT = 20_000;
const TICKETS = 100, MANY = 250, COMMENTS = 50;
const DAY_MS = 24 * 3_600_000;
const DONE_SHOWN_DAYS = 14;
const DONE = ['completed', 'canceled', 'duplicate'];
const ORDER = ['triage', 'backlog', 'unstarted', 'started', ...DONE];
const LEVELS = ['none', 'urgent', 'high', 'normal', 'low'];
const PRIORITIES = ['No priority', 'Urgent', 'High', 'Medium', 'Low'];
const FIELDS = ['id', 'title', 'priority', 'estimate', 'url', 'updatedAt', 'status', 'statusType', 'labels', 'assignee', 'assigneeId', 'team', 'teamId'];

const refused = (argument: string): never => { throw new ServiceError('failed', `Linear: ${argument}?`); };

function matching(args: Json, name: string, pattern: RegExp): string {
  const value = args[name];
  return typeof value === 'string' && pattern.test(value) ? value : refused(name);
}

function written(args: Json, name: string, max: number): string {
  const value = args[name];
  return typeof value === 'string' && value.trim() && value.length <= max ? value.trim() : refused(name);
}

const keyOf = (args: Json) => matching(args, 'key', ISSUE).toUpperCase();
const nameOf = (value: unknown) => asString(value) || asString(asJson(value).displayName) || asString(asJson(value).name);
const idOf = (value: unknown) => asString(asJson(value).id);
const isIssue = (row: Json) => ISSUE.test(asString(row.identifier) || asString(row.id)) && !!asString(row.title);
const isNamed = (row: Json) => !!asString(row.id) && !!asString(row.name);

const categoryOf = (type: string) => (DONE.includes(type) ? 'done' : type === 'started' ? 'doing' : 'todo');
const statusOf = (id: string, name: string, type: string, position = 0) => ({ id, name, category: categoryOf(type), order: ORDER.indexOf(type) * 1000 + position });

function ticketOf(raw: Json, me: string) {
  const key = asString(raw.identifier) || asString(raw.id), state = raw.status ?? raw.state;
  const level = Number(asJson(raw.priority).value ?? raw.priority ?? 0), person = nameOf(raw.assignee), personId = asString(raw.assigneeId) || idOf(raw.assignee) || person;
  const estimate = asJson(raw.estimate).value ?? raw.estimate;
  return {
    id: key, key, title: asString(raw.title), url: asString(raw.url),
    status: statusOf(idOf(state) || nameOf(state), nameOf(state), asString(raw.statusType) || asString(asJson(state).type)),
    priority: { id: String(level), name: nameOf(raw.priority) || PRIORITIES[level] || '', level: LEVELS[level] ?? 'none' },
    person: person ? { id: personId, name: person, me: !!me && personId === me } : null,
    labels: asArray(raw.labels).map(nameOf).filter(Boolean).map((name) => ({ id: name, name })),
    points: typeof estimate === 'number' ? estimate : null, pointLabel: null, kind: null, place: { id: asString(raw.teamId) || idOf(raw.team), name: nameOf(raw.team) },
  };
}

export function linearOperations(tool: ToolAccess): ServiceOperations {
  const { read, write } = asker('Linear', tool, st.mods.services.linearReads);
  const me = () => unlessDisconnected(read('get_user', { query: 'me' }).then((answer) => asString(recordIn(answer, isNamed)?.id)), '');
  const save = async (args: Json, change: Json) => { await write('save_issue', { id: keyOf(args), ...change }); };

  async function issueOf(key: string) {
    const issue = recordIn(await read('get_issue', { id: key }), isIssue);
    if (!issue) throw new ServiceError('failed', st.mods.services.unreachable);
    return issue;
  }

  async function movesFrom({ place, status }: ReturnType<typeof ticketOf>) {
    const found = await read('list_issue_statuses', { team: place.id || place.name });
    return rowsIn(found, (row) => isNamed(row) && !!row.type)
      .map((row, at) => ({ id: asString(row.id), name: asString(row.name), status: statusOf(asString(row.id), asString(row.name), asString(row.type), at) }))
      .filter((move) => move.name !== status.name).sort((a, b) => a.status.order - b.status.order);
  }

  return {
    async tickets(args) {
      const query = args.query === undefined ? '' : args.query, mine = args.mine === true;
      if (typeof query !== 'string' || query.length > MAX_QUERY) return refused('query');
      const asked = query.trim();
      if (ISSUE.test(asked)) {
        const [user, issue] = await Promise.all([me(), unlessDisconnected(issueOf(asked.toUpperCase()), null)]);
        return { tickets: issue ? [ticketOf(issue, user)] : [], more: false };
      }
      const scope = mine ? { assignee: 'me' } : { updatedAt: asked ? '-P365D' : '-P30D' };
      const [user, found] = await Promise.all([me(), read('list_issues', { limit: TICKETS, orderBy: 'updatedAt', fields: FIELDS, ...(asked ? { query: asked } : {}), ...scope })]);
      const since = Date.now() - DONE_SHOWN_DAYS * DAY_MS;
      const old = (row: Json) => DONE.includes(asString(row.statusType)) && Date.parse(asString(row.updatedAt)) < since;
      const rows = rowsIn(found, isIssue).filter((row) => !mine || !old(row));
      return { tickets: rows.map((row) => ticketOf(row, user)), more: recordIn(found, (record) => typeof record.hasNextPage === 'boolean')?.hasNextPage === true };
    },

    async ticket(args) {
      const key = keyOf(args);
      const [user, issue, said, names] = await Promise.all([me(), issueOf(key), read('list_comments', { issueId: key, limit: COMMENTS }), tool.names()]);
      const ticket = ticketOf(issue, user), team = ticket.place.id || ticket.place.name, writes = names.has('save_issue');
      const [moves, people, labels] = await Promise.all([
        movesFrom(ticket),
        writes ? unlessDisconnected(read('list_users', { team, limit: MANY }), {}) : {},
        writes ? unlessDisconnected(read('list_issue_labels', { team, limit: MANY }), {}) : {},
      ]);
      return {
        ...ticket, text: plainText(asString(issue.description)), moves,
        comments: rowsIn(said, (row) => !!row.id && typeof row.body === 'string')
          .map((row) => ({ id: asString(row.id), author: nameOf(row.author ?? row.user) || 'Linear', at: asString(row.createdAt), text: plainText(asString(row.body)) })).sort((a, b) => a.at.localeCompare(b.at)),
        people: writes ? rowsIn(people, isNamed).filter((row) => row.isActive !== false && row.active !== false).map(({ id, name }) => ({ id, name })) : null,
        priorities: writes ? PRIORITIES.map((name, level) => ({ id: String(level), name, level: LEVELS[level] })) : null,
        labelling: writes ? { options: rowsIn(labels, isNamed).filter((row) => row.isGroup !== true).map(({ name }) => ({ id: name, name })) } : null,
        estimating: writes ? { free: true } : null,
      };
    },

    async moves(args) { return movesFrom(ticketOf(await issueOf(keyOf(args)), '')); },
    async move(args) { await save(args, { state: matching(args, 'move', ID) }); },
    async assign(args) { await save(args, { assignee: args.person === null ? null : matching(args, 'person', ID) }); },
    async prioritize(args) { await save(args, { priority: Number(matching(args, 'priority', /^[0-4]$/)) }); },
    async label(args) { await save(args, { [args.on === true ? 'addLabels' : 'removeLabels']: [matching(args, 'label', LABEL)] }); },
    async estimate(args) {
      const { points } = args;
      if (points !== null && !(typeof points === 'number' && points >= 0 && points <= 10_000)) return refused('points');
      await save(args, { estimate: points });
      return null;
    },
    async comment(args) { await write('save_comment', { issueId: keyOf(args), body: written(args, 'text', MAX_TEXT) }); },
    async projects() { return rowsIn(await read('list_teams', { limit: MANY }), isNamed).map(({ id, name }) => ({ id, name })); },
    async kinds() { return []; },
    async create(args) {
      const text = args.text === undefined || args.text === '' ? '' : written(args, 'text', MAX_TEXT);
      const made = await write('save_issue', { team: matching(args, 'project', ID), title: written(args, 'title', MAX_TITLE), assignee: 'me', ...(text ? { description: text } : {}) });
      const issue = recordIn(made, isIssue);
      return { id: asString(issue?.identifier) || asString(issue?.id) || null, assigned: true };
    },
  };
}
