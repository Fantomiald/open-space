// What a mod connected to Jira Cloud may do there (server/mod-services.ts): named operations over the REST API v3, on
// the one site the user gave, <name>.atlassian.net and nothing else. Jira refuses the calls of a browser, hence this
// relay. The page names an operation and its arguments, never a path nor a query: both are written here.
import { st } from './i18n/index.ts';
import { asArray, asJson, asString, isJson, type Json } from './json.ts';
import { ServiceError, type ServiceOperations } from './mod-services.ts';
import { fieldsOf, jiraValue, shownField, type LongText, type TicketField } from './ticket-fields.ts';
import { createWith, moveTicket, setField, type TicketService } from './ticket-moves.ts';

const SITE = /^[a-z0-9-]+\.atlassian\.net$/;
export const ISSUE_KEY = /^[A-Za-z][A-Za-z0-9_]{0,19}-\d{1,9}$/;
export const NUMERIC_ID = /^\d{1,19}$/;
export const ACCOUNT_ID = /^[\w:-]{1,128}$/;
const TIMEOUT_MS = 20_000;
const MAX_ANSWER_BYTES = 8 * 1024 * 1024;
export const MAX_TEXT = 20_000;
export const MAX_QUERY = 100;
export const MAX_TITLE = 255;
const MAX_MESSAGE = 240;
/** the tickets shown at most, whatever the pages Jira cuts them in */
export const MAX_TICKETS = 100;
const MAX_PAGES = 4;
const MAX_COMMENTS = 50;
const MAX_PEOPLE = 200;
/** the points of a ticket: Jira has no field of its own for them, only these two, made by Jira Software */
const POINTS_FIELD = /:jsw-story-points$/;
export const POINTS_NAME = /^story points?( estimate)?$/i;
const POINTS_KEPT_MS = 10 * 60_000;
export const LIST_FIELDS = ['summary', 'status', 'priority', 'assignee', 'labels', 'issuetype', 'project', 'updated'];

export type Fetcher = (url: string, init: RequestInit) => Promise<Response>;

/** The host of the site as the user may write it: its name, its host, or an https address on it; null for anything else. */
export function jiraHost(site: string): string | null {
  const given = site.trim().toLowerCase();
  if (given.includes('://')) {
    let url: URL;
    try { url = new URL(given); } catch { return null; }
    return url.protocol === 'https:' && !url.port && !url.username && !url.password && SITE.test(url.hostname) ? url.hostname : null;
  }
  const host = given.includes('.') ? given.replace(/\/$/, '') : `${given}.atlassian.net`;
  return SITE.test(host) ? host : null;
}

// ── what the page gives ──

export const refused = (argument: string): never => { throw new ServiceError('failed', `Jira: ${argument}?`); };

export function matching(args: Json, name: string, pattern: RegExp): string {
  const value = args[name];
  return typeof value === 'string' && pattern.test(value) ? value : refused(name);
}

export function written(args: Json, name: string, max: number): string {
  const value = args[name];
  return typeof value === 'string' && value.trim() && value.length <= max ? value.trim() : refused(name);
}

const issuePath = (args: Json) => `/rest/api/3/issue/${matching(args, 'key', ISSUE_KEY).toUpperCase()}`;

/** The JQL of a list: the user's tickets still open or done lately, or everyone's lately. The words searched are only ever letters and digits, inside quotes. */
export function ticketsJql(mine: boolean, query: string): string {
  const asked = query.trim();
  if (ISSUE_KEY.test(asked)) return `issuekey = "${asked.toUpperCase()}"`;
  const words = asked.match(/[\p{L}\p{N}]+/gu) ?? [];
  const scope = mine ? 'assignee = currentUser() AND (statusCategory != Done OR updated >= -14d)' : words.length ? 'updated >= -365d' : 'updated >= -30d';
  const search = words.length ? ` AND summary ~ "${words.map((word) => `${word}*`).join(' ')}"` : '';
  return `${scope}${search} ORDER BY updated DESC`;
}

// ── the Atlassian Document Format ──

const BLOCKS = new Set(['paragraph', 'heading', 'codeBlock', 'blockquote', 'bulletList', 'orderedList', 'listItem', 'taskList', 'taskItem', 'decisionList', 'decisionItem', 'panel', 'expand', 'nestedExpand', 'rule', 'table', 'tableRow', 'mediaSingle', 'mediaGroup', 'blockCard', 'embedCard']);
const MAX_DEPTH = 40;

function inlineText(node: Json): string {
  const attrs = asJson(node.attrs);
  switch (node.type) {
    case 'text': return asString(node.text);
    case 'hardBreak': return '\n';
    case 'mention': case 'status': return asString(attrs.text);
    case 'emoji': return asString(attrs.text) || asString(attrs.shortName);
    case 'inlineCard': case 'blockCard': case 'embedCard': return asString(attrs.url);
    case 'date': { const at = Number(attrs.timestamp); return Number.isFinite(at) && Math.abs(at) < 8.64e15 ? new Date(at).toISOString().slice(0, 10) : ''; }
    default: return '';
  }
}

/** The plain text of a document: its blocks on lines of their own, its list items behind a dash or their number. */
export function textOfDocument(raw: unknown, depth = 0): string {
  if (!isJson(raw) || depth > MAX_DEPTH) return '';
  const own = inlineText(raw);
  const children = asArray(raw.content).filter(isJson);
  let inside = '';
  children.forEach((child, index) => {
    let part = textOfDocument(child, depth + 1);
    if (child.type === 'listItem') part = `${raw.type === 'orderedList' ? `${index + 1}.` : '-'} ${part.replaceAll('\n', '\n  ')}`;
    else if (child.type === 'taskItem') part = `${asJson(child.attrs).state === 'DONE' ? '[x]' : '[ ]'} ${part}`;
    else if (child.type === 'tableCell' || child.type === 'tableHeader') part = `${index ? ' | ' : ''}${part.replaceAll('\n', ' ')}`;
    const block = BLOCKS.has(asString(child.type));
    if (block && inside && !inside.endsWith('\n')) inside += raw.type === 'doc' ? '\n\n' : '\n';
    inside += part;
  });
  const text = own + inside;
  return depth ? text : text.replace(/\n{3,}/g, '\n\n').trim();
}

/** A document out of plain text: a paragraph per block of lines, a break per line. */
export function documentOf(text: string) {
  const paragraphs = text.replace(/\r\n?/g, '\n').split(/\n{2,}/).filter((each) => each.trim());
  return {
    type: 'doc', version: 1,
    content: paragraphs.map((paragraph) => ({
      type: 'paragraph',
      content: paragraph.split('\n').flatMap((line, index) => [...(index ? [{ type: 'hardBreak' }] : []), ...(line ? [{ type: 'text', text: line }] : [])]),
    })),
  };
}

// ── what Jira answers ──

const named = (raw: unknown) => ({ id: asString(asJson(raw).id), name: asString(asJson(raw).name) });
const personOf = (raw: unknown, me: string) => {
  const user = asJson(raw), id = asString(user.accountId) || asString(user.displayName);
  return id ? { id, name: asString(user.displayName) || id, me: id === me } : null;
};

const DOING_NAME = /^(in progress|en cours|en curso|in arbeit|em andamento|in corso)$/i;
const DONE_NAME = /^(done|complete|terminée?s?|listo|finalizado|fertig|erledigt|concluído|itens concluídos|completato)$/i;
function categoryOf(status: unknown): 'todo' | 'doing' | 'done' {
  const { key, name } = asJson(asJson(status).statusCategory);
  if (key === 'done' || (!key && DONE_NAME.test(asString(name)))) return 'done';
  return key === 'indeterminate' || (!key && DOING_NAME.test(asString(name))) ? 'doing' : 'todo';
}
export const statusOf = (raw: unknown) => ({ ...named(raw), category: categoryOf(raw) });

/** How high a priority is: by its name, else by the id Jira gives its own five. */
export function levelOf({ id, name }: { id: string; name: string }): 'urgent' | 'high' | 'normal' | 'low' {
  if (/highest|urgent|critical|blocker|plus (élevée|haute)|critique|bloquant/i.test(name)) return 'urgent';
  if (/^(high|major|élevée|haute|majeure)$/i.test(name)) return 'high';
  if (/lowest|^(low|minor|trivial|faible|basse|mineure)$|plus (faible|basse)/i.test(name)) return 'low';
  return ({ 1: 'urgent', 2: 'high', 4: 'low', 5: 'low' } as const)[id] ?? 'normal';
}
const priorityOf = (raw: unknown) => { const priority = named(raw); return priority.id || priority.name ? { ...priority, id: priority.id || priority.name, level: levelOf(priority) } : null; };

export function ticketOf(raw: unknown, host: string, me: string, pointsFields: readonly string[]) {
  const issue = asJson(raw), fields = asJson(issue.fields), key = asString(issue.key);
  const points = pointsFields.map((id) => fields[id]).find((value) => typeof value === 'number');
  return {
    id: key, key, title: asString(fields.summary), url: `https://${host}/browse/${key}`,
    status: statusOf(fields.status), priority: priorityOf(fields.priority), person: personOf(fields.assignee, me),
    labels: asArray(fields.labels).filter((label) => typeof label === 'string').map((label) => ({ id: label, name: label })),
    points: typeof points === 'number' ? points : null,
    kind: asString(asJson(fields.issuetype).name) || null, place: named(fields.project),
  };
}

const isPlain = (raw: unknown, depth = 0): boolean => isJson(raw) && !raw.marks && ['doc', 'paragraph', 'text', 'hardBreak'].includes(asString(raw.type)) && depth < MAX_DEPTH && asArray(raw.content).every((each) => isPlain(each, depth + 1));
const documentText: LongText = (raw) => ({ text: textOfDocument(raw), whole: !raw || isPlain(raw) });
const encode: TicketService['encode'] = (field, value) => jiraValue(field, value, documentOf, (accountId) => ({ accountId }));

const movesOf = (raw: unknown) => asArray(asJson(raw).transitions).filter(isJson).map((transition) => {
  const needs = fieldsOf(transition.fields, () => null, documentText).filter((field) => field.required);
  return { id: asString(transition.id), name: asString(transition.name), status: statusOf(transition.to), ...(needs.length ? { needs } : {}) };
}).filter((move) => move.id);

function ownFields(editable: Json, values: Json): TicketField[] {
  const parent = asJson(values.parent), title = asString(asJson(parent.fields).summary);
  return [...fieldsOf(editable, (id) => values[id], documentText), ...shownField('parent', 'Parent', [asString(parent.key), title].filter(Boolean).join(' · ')), ...shownField('reporter', 'Reporter', asString(asJson(values.reporter).displayName))];
}

/** The first thing Jira says is wrong, short enough for a line. */
function complaintOf(raw: unknown): string {
  const answer = asJson(raw);
  const said = [...asArray(answer.errorMessages), ...Object.values(asJson(answer.errors))].find((each) => typeof each === 'string' && each.trim());
  return asString(said).replace(/\s+/g, ' ').trim().slice(0, MAX_MESSAGE);
}

/** The body of an answer, given up past MAX_ANSWER_BYTES. */
async function bodyOf(response: Response): Promise<string> {
  if (!response.body) return '';
  const chunks: Uint8Array[] = [];
  let size = 0;
  for await (const chunk of response.body as unknown as AsyncIterable<Uint8Array>) {
    size += chunk.byteLength;
    if (size > MAX_ANSWER_BYTES) throw new ServiceError('failed', st.mods.services.unreachable);
    chunks.push(chunk);
  }
  return Buffer.concat(chunks).toString('utf8');
}

/** the fields that hold a ticket's points on each site, read again now and then */
const pointsKept = new Map<string, { at: number; ids: string[] }>();

export function jiraOperations(credentials: Readonly<Record<string, string>>, fetcher: Fetcher = fetch): ServiceOperations {
  const host = jiraHost(credentials.JIRA_SITE ?? '');
  const email = (credentials.JIRA_EMAIL ?? '').trim(), token = (credentials.JIRA_TOKEN ?? '').trim();
  const authorization = `Basic ${Buffer.from(`${email}:${token}`).toString('base64')}`;
  const disconnected = () => new ServiceError('disconnected', st.mods.services.disconnected);

  async function ask(method: 'GET' | 'POST' | 'PUT', address: string, body?: unknown): Promise<unknown> {
    if (!host || !email || !token) throw disconnected();
    let response: Response, text: string;
    try {
      response = await fetcher(`https://${host}${address}`, {
        method, redirect: 'error', signal: AbortSignal.timeout(TIMEOUT_MS),
        headers: { Authorization: authorization, Accept: 'application/json', ...(body === undefined ? {} : { 'Content-Type': 'application/json' }) },
        ...(body === undefined ? {} : { body: JSON.stringify(body) }),
      });
      text = await bodyOf(response);
    } catch { throw new ServiceError('failed', st.mods.services.unreachable); }
    // a 403 is a right the user lacks on this ticket, unless Jira says it refused the sign-in itself
    if (response.status === 401 || (response.status === 403 && /AUTHENTICATION_DENIED|AUTHENTICATED_FAILED/.test(response.headers.get('x-seraph-loginreason') ?? ''))) throw disconnected();
    let answer: unknown = null;
    try { answer = text ? JSON.parse(text) : null; } catch { if (response.ok) throw new ServiceError('failed', st.mods.services.unreachable); }
    if (response.ok) return answer;
    throw Object.assign(new ServiceError('failed', complaintOf(answer).replaceAll(token, '…') || `${st.mods.services.unreachable} (${response.status})`, { named: Object.keys(asJson(asJson(answer).errors)) }), { status: response.status });
  }

  /** Who the key belongs to. Jira answers some reads to a stranger, with nothing in them: this one tells a key that no longer works. */
  async function me(): Promise<{ id: string; name: string }> {
    let user: Json;
    try { user = asJson(await ask('GET', '/rest/api/3/myself')); } catch (error) {
      // no Jira at this name: the site is wrong, and the user gives it again where they gave the key
      if ((error as { status?: number }).status === 404) throw disconnected();
      throw error;
    }
    const id = asString(user.accountId);
    if (!id) throw disconnected();
    return { id, name: asString(user.displayName) || id };
  }

  async function pointsFields(): Promise<string[]> {
    const owner = `${host} ${email}`, kept = pointsKept.get(owner);
    if (kept && Date.now() - kept.at < POINTS_KEPT_MS) return kept.ids;
    const fields = asArray(await ask('GET', '/rest/api/3/field').catch((error: unknown) => { if ((error as ServiceError).reason === 'disconnected') throw error; return []; })).filter(isJson);
    const ids = fields.filter((field) => {
      const schema = asJson(field.schema);
      return schema.type === 'number' && (POINTS_FIELD.test(asString(schema.custom)) || POINTS_NAME.test(asString(field.name)));
    }).map((field) => asString(field.id)).filter((id) => /^customfield_\d{1,12}$/.test(id));
    pointsKept.set(owner, { at: Date.now(), ids });
    return ids;
  }

  const editable = async (path: string) => asJson(asJson(await ask('GET', `${path}/editmeta`)).fields);
  const WHOLE = 'fields=*all,-comment,-worklog,-attachment';
  const serviceFor = (path: string): TicketService => ({
    async fields() {
      const [about, issue] = await Promise.all([editable(path), ask('GET', `${path}?${WHOLE}`)]);
      return ownFields(about, asJson(asJson(issue).fields));
    },
    moves: async () => movesOf(await ask('GET', `${path}/transitions?expand=transitions.fields`)),
    encode,
    edit: (fields) => ask('PUT', path, { fields }),
    go: (id, fields) => ask('POST', `${path}/transitions`, { transition: { id }, ...(Object.keys(fields).length ? { fields } : {}) }),
  });
  async function needsOf(project: string, kind: string) {
    const answer = asJson(await ask('GET', `/rest/api/3/issue/createmeta/${project}/issuetypes/${kind}?maxResults=200`));
    return fieldsOf(answer.fields ?? answer.results, () => null, documentText).filter((field) => field.required);
  }

  return {
    me: () => me(),

    async tickets(args) {
      const query = args.query === undefined ? '' : args.query;
      if (typeof query !== 'string' || query.length > MAX_QUERY) return refused('query');
      const [user, points] = await Promise.all([me(), pointsFields()]);
      const jql = ticketsJql(args.mine === true, query);
      const found: unknown[] = [];
      let next: string | null = null, more = false;
      try {
        for (let page = 0; page < MAX_PAGES; page++) {
          const answer = asJson(await ask('POST', '/rest/api/3/search/jql', { jql, maxResults: MAX_TICKETS - found.length, fields: [...LIST_FIELDS, ...points], ...(next ? { nextPageToken: next } : {}) }));
          found.push(...asArray(answer.issues));
          next = asString(answer.nextPageToken) || null;
          more = next !== null && answer.isLast !== true;
          if (!more || found.length >= MAX_TICKETS) break;
        }
      } catch (error) {
        // a key nobody has is a mistake in the query for Jira, an empty list for the user
        if (!ISSUE_KEY.test(query.trim()) || (error as { status?: number }).status !== 400) throw error;
      }
      return { tickets: found.slice(0, MAX_TICKETS).map((issue) => ticketOf(issue, host ?? '', user.id, points)), more };
    },

    async ticket(args) {
      const path = issuePath(args);
      const [user, points] = await Promise.all([me(), pointsFields()]);
      const [issue, moves, fields, comments] = await Promise.all([
        ask('GET', `${path}?${WHOLE}`),
        ask('GET', `${path}/transitions?expand=transitions.fields`),
        editable(path),
        ask('GET', `${path}/comment?orderBy=-created&maxResults=${MAX_COMMENTS}`),
      ]);
      return {
        ...ticketOf(issue, host ?? '', user.id, points),
        text: textOfDocument(asJson(asJson(issue).fields).description),
        moves: movesOf(moves),
        comments: asArray(asJson(comments).comments).filter(isJson).map((comment) => ({
          id: asString(comment.id), author: asString(asJson(comment.author).displayName), at: asString(comment.created), text: textOfDocument(comment.body),
        })).reverse(),
        priorities: asArray(asJson(fields.priority).allowedValues).map(priorityOf).filter((priority) => priority !== null),
        fields: ownFields(fields, asJson(asJson(issue).fields)),
        can: { assign: isJson(fields.assignee), label: isJson(fields.labels), estimate: points.some((id) => isJson(fields[id])) },
      };
    },

    async moves(args) { return serviceFor(issuePath(args)).moves(); },

    async people(args) {
      const key = matching(args, 'key', ISSUE_KEY).toUpperCase();
      const users = asArray(await ask('GET', `/rest/api/3/user/assignable/search?issueKey=${key}&maxResults=${MAX_PEOPLE}`)).filter(isJson);
      return users.filter((user) => user.active !== false).map((user) => ({ id: asString(user.accountId), name: asString(user.displayName) })).filter((user) => user.id);
    },

    async move(args) { await moveTicket(args, NUMERIC_ID, serviceFor(issuePath(args))); },

    async set(args) { await setField(args, serviceFor(issuePath(args))); },

    async assign(args) {
      const accountId = args.person === null ? null : matching(args, 'person', ACCOUNT_ID);
      await ask('PUT', `${issuePath(args)}/assignee`, { accountId });
    },

    async prioritize(args) { await ask('PUT', issuePath(args), { fields: { priority: { id: matching(args, 'priority', NUMERIC_ID) } } }); },

    async label(args) {
      const label = matching(args, 'label', /^[^\s]{1,255}$/);
      await ask('PUT', issuePath(args), { update: { labels: [args.on === true ? { add: label } : { remove: label }] } });
    },

    async estimate(args) {
      const { points } = args;
      if (points !== null && !(typeof points === 'number' && points >= 0 && points <= 10_000)) return refused('points');
      const path = issuePath(args);
      const [known, fields] = await Promise.all([pointsFields(), editable(path)]);
      const field = known.find((id) => isJson(fields[id]));
      if (!field) return refused('points');
      await ask('PUT', path, { fields: { [field]: points } });
      return null;
    },

    async comment(args) { await ask('POST', `${issuePath(args)}/comment`, { body: documentOf(written(args, 'text', MAX_TEXT)) }); },

    async projects() {
      return asArray(asJson(await ask('GET', '/rest/api/3/project/search?action=create&orderBy=-lastIssueUpdatedDate&maxResults=100')).values)
        .map((project) => ({ ...named(project), key: asString(asJson(project).key) })).filter((project) => project.id);
    },

    async kinds(args) {
      const answer = asJson(await ask('GET', `/rest/api/3/issue/createmeta/${matching(args, 'project', NUMERIC_ID)}/issuetypes?maxResults=100`));
      // a sub-task needs a parent, which this form does not ask for
      return asArray(answer.issueTypes).filter((kind) => asJson(kind).subtask !== true).map(named).filter((kind) => kind.id);
    },

    needs: async (args) => needsOf(matching(args, 'project', NUMERIC_ID), matching(args, 'kind', NUMERIC_ID)),

    /** Creates a ticket, then gives it to the user; `assigned` is false when the project would not have it. */
    async create(args) {
      const text = args.text === undefined || args.text === '' ? '' : written(args, 'text', MAX_TEXT);
      const fields = {
        project: { id: matching(args, 'project', NUMERIC_ID) }, issuetype: { id: matching(args, 'kind', NUMERIC_ID) },
        summary: written(args, 'title', MAX_TITLE).replace(/\s+/g, ' '), ...(text ? { description: documentOf(text) } : {}),
      };
      const user = await me();
      const made = await createWith(args, () => needsOf(fields.project.id, fields.issuetype.id), encode, (values) => ask('POST', '/rest/api/3/issue', { fields: { ...values, ...fields } }));
      const key = asString(asJson(made).key);
      if (!ISSUE_KEY.test(key)) throw new ServiceError('failed', st.mods.services.unreachable);
      const assigned = await ask('PUT', `/rest/api/3/issue/${key}/assignee`, { accountId: user.id }).then(() => true, () => false);
      return { id: key, assigned };
    },
  };
}
