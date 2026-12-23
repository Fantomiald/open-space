import { st } from './i18n/index.ts';
import { asArray, asJson, asString, isJson, type Json } from './json.ts';
import { ACCOUNT_ID, ISSUE_KEY, LIST_FIELDS, levelOf, matching, MAX_QUERY, MAX_TEXT, MAX_TICKETS, MAX_TITLE, NUMERIC_ID, POINTS_NAME, refused, statusOf, ticketOf, ticketsJql, written } from './mod-jira.ts';
import type { ToolAccess } from './mod-sentry.ts';
import { ServiceError, type ServiceOperations } from './mod-services.ts';
import { fieldsOf, jiraValue, shownField, type LongText, type TicketField } from './ticket-fields.ts';
import { createWith, moveTicket, setField, type TicketService } from './ticket-moves.ts';
import { asker, plainText, recordIn, rowsIn, unlessDisconnected } from './tool-answers.ts';

const KEPT_MS = 5 * 60_000;
const CUSTOM_FIELD = /^customfield_\d{1,12}$/;
const PROJECT_KEY = /^[A-Za-z][A-Za-z0-9_]{0,19}$/;
const KIND = /^[^\n]{1,100}$/;
const LABEL = /^[^\s]{1,255}$/;
const EDITABLE = /editable.*fields|editmeta/i;
const COMMENTS = 50;
const PEOPLE = 100;

interface Place { site: string; host: string; me: string; points: string | null | undefined }
const places = new Map<string, { at: number; place: Promise<Place> }>();

const isIssue = (row: Json) => ISSUE_KEY.test(asString(row.key)) && isJson(row.fields);
const nodesOf = (answer: Json) => rowsIn(answer, isIssue);
const issueIn = (answer: Json) => recordIn(answer, isIssue);
const isSection = (key: string, value: unknown) => EDITABLE.test(key) && typeof value === 'object' && value !== null;

function pointsIn(answer: unknown, depth = 0): string | null {
  if (depth > 6 || typeof answer !== 'object' || answer === null) return null;
  for (const [key, value] of Object.entries(answer)) {
    const record = asJson(value);
    const ids = [key, asString(record.id), asString(record.key), asString(record.fieldId)];
    const names = [key, asString(value), asString(record.name)];
    const found = (names.some((name) => POINTS_NAME.test(name)) && ids.find((id) => CUSTOM_FIELD.test(id))) || pointsIn(value, depth + 1);
    if (found) return found;
  }
  return null;
}

function editableIn(answer: Json, field: string): Json | boolean | null {
  const holder = recordIn(answer, (record) => Object.entries(record).some(([key, value]) => isSection(key, value)));
  const section = holder && Object.entries(holder).find(([key, value]) => isSection(key, value))?.[1];
  if (!section) return null;
  const fields = isJson(section) && isJson(section.fields) ? section.fields : section;
  const found = Array.isArray(fields) ? fields.find((each) => each === field || (isJson(each) && [each.id, each.key, each.fieldId].includes(field))) : asJson(fields)[field];
  return isJson(found) ? found : !!found;
}

const prioritiesIn = (field: Json | boolean | null) => asArray(asJson(field).allowedValues)
  .map((each) => { const name = asString(each) || asString(asJson(each).name); return { id: asString(asJson(each).id) || name, name }; })
  .filter(({ name }) => name).map((priority) => ({ ...priority, level: levelOf(priority) }));

const markdown: LongText = (raw) => { const text = asString(raw); return { text: /<\/?[a-z]/i.test(text) ? plainText(text) : text, whole: !/<\/?[a-z]/i.test(text) }; };
const encode: TicketService['encode'] = (field, value) => jiraValue(field, value, (text) => text, (id) => ({ id }));
const listed = (values: Json) => Object.entries(values).map(([id, value]) => ({ id, value }));

function editableFields(answer: Json): unknown {
  const holder = recordIn(answer, (record) => Object.entries(record).some(([key, value]) => isSection(key, value)));
  const section = holder && Object.entries(holder).find(([key, value]) => isSection(key, value))?.[1];
  return isJson(section) && isJson(section.fields) ? section.fields : section ?? {};
}

/** A ticket's own fields with their values; those only read when the connection may not write. */
function ownFields(answer: Json, issue: Json, writes: boolean): TicketField[] {
  const fields = asJson(issue.fields), custom = new Map(Object.values(asJson(fields.customFields)).filter(isJson).map((each) => [asString(each.id), each.value]));
  const found = fieldsOf(editableFields(answer), (id) => custom.get(id) ?? fields[id], markdown), parent = asJson(fields.parent), title = asString(asJson(parent.fields).summary);
  return [
    ...(writes ? found : found.flatMap((field) => (typeof field.value === 'string' || typeof field.value === 'number' ? shownField(field.id, field.name, String(field.label ?? field.options?.find((option) => option.id === field.value)?.name ?? field.value)) : []))),
    ...shownField('parent', 'Parent', [asString(parent.key), title].filter(Boolean).join(' · ')), ...shownField('reporter', 'Reporter', asString(asJson(fields.reporter).displayName)),
  ];
}

export function jiraAccountOperations(account: string, tool: ToolAccess): ServiceOperations {
  const { read, write } = asker('Jira', tool, st.mods.services.jiraReads, {
    reads: 'executeRead', writes: 'executeWrite', wrap: (name, args) => ({ name, cloudId: args.cloudId, inputs: args }),
  });

  async function findPlace(): Promise<Place> {
    const [found, user] = await Promise.all([read('getAccessibleAtlassianResources', {}), read('atlassianUserInfo', {})]);
    const sites = rowsIn(found, (row) => !!asString(row.cloudId) || !!asString(row.id));
    const site = sites.find((each) => asArray(each.products).some((product) => /jira/i.test(asString(asJson(product).id)))) ?? sites.find((each) => asArray(each.scopes).some((scope) => /jira/.test(String(scope)))) ?? sites[0];
    if (!site) throw new ServiceError('failed', st.mods.services.jiraNoSite);
    const who = recordIn(user, (record) => !!asString(record.accountId) || !!asString(record.account_id));
    const address = asString(site.url);
    return { site: asString(site.cloudId) || asString(site.id), host: URL.canParse(address) ? new URL(address).hostname : '', me: asString(who?.accountId) || asString(who?.account_id), points: undefined };
  }

  function placeNow(): Promise<Place> {
    const kept = places.get(account);
    if (kept && Date.now() - kept.at < KEPT_MS) return kept.place;
    const place = findPlace();
    places.set(account, { at: Date.now(), place });
    place.catch(() => { if (places.get(account)?.place === place) places.delete(account); });
    return place;
  }

  const readIssue = async (key: string, extra: Json = {}) => read('getJiraIssue', { cloudId: (await placeNow()).site, issueIdOrKey: key, ...extra });
  const edit = async (key: string, fields: Json) => { await write('editJiraIssue', { cloudId: (await placeNow()).site, issueIdOrKey: key, fields: listed(fields) }); };
  const mayWrite = async () => { const names = await tool.names(); return names.has('editJiraIssue') || names.has('executeWrite'); };
  const keyOf = (args: Json) => matching(args, 'key', ISSUE_KEY).toUpperCase();

  async function pointsField(key: string): Promise<string | null> {
    const place = await placeNow();
    if (place.points === undefined) place.points = pointsIn(await unlessDisconnected(readIssue(key, { view: 'evidence', includeEditableFields: true }), {}));
    return place.points;
  }

  function ticketFrom(raw: Json, { host, me, points }: Place) {
    const fields = asJson(raw.fields), project = asJson(fields.project), key = asString(raw.key), link = asString(raw.webUrl);
    const custom = Object.entries(asJson(fields.customFields)).find(([name]) => POINTS_NAME.test(name))?.[1];
    const ticket = ticketOf({ ...raw, fields: { ...fields, points: asJson(custom).value ?? (points ? fields[points] : undefined) } }, host, me, ['points']);
    const prefix = key.split('-')[0];
    return { ...ticket, url: link.startsWith('https://') ? link : ticket.url, place: { id: asString(project.key) || prefix, name: asString(project.name) || prefix } };
  }

  async function movesOf(key: string) {
    const found = await read('listJiraIssueTransitions', { cloudId: (await placeNow()).site, issueIdOrKey: key, expand: 'transitions.fields' });
    return rowsIn(found, (row) => !!row.id && (!!row.to || !!row.toStatus)).map((row) => {
      const to = row.to ?? row.toStatus;
      const needs = fieldsOf(row.fields, () => null, markdown).filter((field) => field.required);
      return { id: String(row.id), name: asString(row.name), status: statusOf(typeof to === 'string' ? { id: to, name: to } : to), ...(needs.length ? { needs } : {}) };
    });
  }

  const serviceFor = (key: string): TicketService => ({
    async fields() {
      const found = await readIssue(key, { view: 'evidence', includeEditableFields: true });
      return ownFields(found, issueIn(found) ?? {}, true);
    },
    moves: () => movesOf(key),
    encode,
    edit: (values) => edit(key, values),
    go: async (id, values) => write('transitionJiraIssue', { cloudId: (await placeNow()).site, issueIdOrKey: key, transition: { id }, ...(Object.keys(values).length ? { fields: listed(values) } : {}) }),
  });

  async function kindsOf(projectIdOrKey: string) {
    const found = await read('listJiraProjectIssueTypesMetadata', { cloudId: (await placeNow()).site, projectIdOrKey });
    return rowsIn(found, (row) => !!row.id && !!asString(row.name)).filter((kind) => kind.subtask !== true);
  }
  async function needsOf(projectIdOrKey: string, kind: string): Promise<TicketField[]> {
    const issueTypeId = (await kindsOf(projectIdOrKey)).find((each) => each.name === kind)?.id;
    if (!issueTypeId) return refused('kind');
    const found = await read('getJiraIssueTypeMetaWithFields', { cloudId: (await placeNow()).site, projectIdOrKey, issueTypeId: String(issueTypeId) });
    return fieldsOf(rowsIn(found, (row) => !!asString(row.fieldId)), () => null, markdown).filter((field) => field.required);
  }

  return {
    async me() { return { id: (await placeNow()).me }; },

    async tickets(args) {
      const query = args.query === undefined ? '' : args.query;
      if (typeof query !== 'string' || query.length > MAX_QUERY) return refused('query');
      const place = await placeNow();
      const search = () => read('searchJiraIssuesUsingJql', { cloudId: place.site, jql: ticketsJql(args.mine === true, query), maxResults: MAX_TICKETS, fields: [...LIST_FIELDS, ...(place.points ? [place.points] : [])] })
        .catch((error: unknown): Json => { if (ISSUE_KEY.test(query.trim()) && error instanceof ServiceError && error.reason === 'failed') return {}; throw error; });
      let found = await search(), nodes = nodesOf(found);
      if (place.points === undefined && nodes.length && await pointsField(asString(nodes[0].key))) { found = await search(); nodes = nodesOf(found); }
      const page = recordIn(found, (record) => typeof record.hasNextPage === 'boolean');
      return { tickets: nodes.map((each) => ticketFrom(each, place)), more: page?.hasNextPage === true || (!!asString(found.nextPageToken) && found.isLast !== true) };
    },

    async ticket(args) {
      const key = keyOf(args), place = await placeNow(), writes = await mayWrite();
      const [found, moves, said] = await Promise.all([
        readIssue(key, { view: 'evidence', includeEditableFields: true }), movesOf(key),
        read('listJiraIssueComments', { cloudId: place.site, issueIdOrKey: key, orderBy: '-created', maxResults: COMMENTS }),
      ]);
      const issue = issueIn(found);
      if (!issue) throw new ServiceError('failed', st.mods.services.unreachable);
      place.points = pointsIn(found) ?? place.points;
      const can = (field: string) => writes && editableIn(found, field) !== false;
      const ticket = ticketFrom(issue, place), priorities = writes ? prioritiesIn(editableIn(found, 'priority')) : [];
      return {
        ...ticket, priority: priorities.find(({ name }) => name === ticket.priority?.name) ?? ticket.priority,
        text: plainText(asString(asJson(issue.fields).description)), moves,
        comments: rowsIn(said, (row) => 'body' in row && 'created' in row).map((comment) => ({
          id: String(comment.id ?? ''), author: asString(asJson(comment.author).displayName) || asString(comment.author), at: asString(comment.created), text: plainText(asString(comment.body)),
        })).sort((a, b) => Date.parse(a.at) - Date.parse(b.at)),
        priorities, fields: ownFields(found, issue, writes),
        can: { assign: can('assignee'), label: can('labels'), estimate: !!place.points && can(place.points) },
      };
    },

    moves: async (args) => movesOf(keyOf(args)),

    async people(args) {
      const found = await read('listJiraIssueAssignableUsers', { cloudId: (await placeNow()).site, issueKey: keyOf(args), maxResults: PEOPLE });
      return rowsIn(found, (row) => !!asString(row.accountId)).filter((user) => user.active !== false).map((user) => ({ id: asString(user.accountId), name: asString(user.displayName) || asString(user.name) }));
    },

    async move(args) {
      await moveTicket(args, NUMERIC_ID, serviceFor(keyOf(args)));
    },

    async set(args) { await setField(args, serviceFor(keyOf(args))); },

    async assign(args) { await edit(keyOf(args), { assignee: args.person === null ? null : { id: matching(args, 'person', ACCOUNT_ID) } }); },

    async prioritize(args) {
      const priority = matching(args, 'priority', KIND);
      await edit(keyOf(args), { priority: NUMERIC_ID.test(priority) ? { id: priority } : { name: priority } });
    },

    async label(args) {
      const key = keyOf(args), label = matching(args, 'label', LABEL);
      const issue = issueIn(await readIssue(key, { view: 'full' })), labels = asJson(issue?.fields).labels;
      if (!Array.isArray(labels)) throw new ServiceError('failed', st.mods.services.unreachable);
      const others = labels.filter((each) => typeof each === 'string' && each !== label);
      await edit(key, { labels: args.on === true ? [...others, label] : others });
    },

    async estimate(args) {
      const { points } = args, key = keyOf(args);
      if (points !== null && !(typeof points === 'number' && points >= 0 && points <= 10_000)) return refused('points');
      const field = await pointsField(key);
      if (!field) return refused('points');
      await edit(key, { [field]: points });
      return null;
    },

    async comment(args) {
      const key = keyOf(args), commentBody = written(args, 'text', MAX_TEXT);
      await write('addOrEditJiraIssueComment', { cloudId: (await placeNow()).site, issueIdOrKey: key, commentBody });
    },

    async projects() {
      const found = await read('listJiraProjects', { cloudId: (await placeNow()).site });
      return rowsIn(found, (row) => PROJECT_KEY.test(asString(row.key)) && !!asString(row.name)).map(({ key, name }) => ({ id: key, key, name }));
    },

    async kinds(args) {
      const projectIdOrKey = matching(args, 'project', PROJECT_KEY);
      return (await kindsOf(projectIdOrKey)).map(({ name }) => ({ id: name, name }));
    },

    needs: async (args) => needsOf(matching(args, 'project', PROJECT_KEY), matching(args, 'kind', KIND)),

    async create(args) {
      const text = args.text === undefined || args.text === '' ? '' : written(args, 'text', MAX_TEXT);
      const asked = { projectKey: matching(args, 'project', PROJECT_KEY), issueType: matching(args, 'kind', KIND), summary: written(args, 'title', MAX_TITLE).replace(/\s+/g, ' '), ...(text ? { description: text } : {}) };
      const { site, me } = await placeNow();
      const made = await createWith(args, () => needsOf(asked.projectKey, asked.issueType), encode, (values) => write('createJiraIssue', { cloudId: site, ...asked, ...(Object.keys(values).length ? { fields: listed(values) } : {}) }));
      const key = asString(recordIn(made, (record) => ISSUE_KEY.test(asString(record.key)))?.key);
      const assigned = !!key && !!me && await edit(key, { assignee: { id: me } }).then(() => true, () => false);
      return { id: key || null, assigned };
    },
  };
}
