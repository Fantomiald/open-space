// What a mod connected to Sentry may do there through the connection the user made on the Tools page (server/mod-services.ts):
// named operations over Sentry's MCP server, whose answers are turned into what the mod's page draws. The page names an
// operation and its arguments, never a tool. A mod given a key of its own talks to Sentry directly instead (its source.js).
import { st } from './i18n/index.ts';
import { asArray, asJson, asNumber, asString, isJson, type Json } from './json.ts';
import { ServiceError, type ServiceOperations } from './mod-services.ts';
import { ToolCallError } from './tool-calls.ts';

/** The connection's calls to its tool (server/tool-calls.ts). */
export interface ToolAccess {
  names: () => Promise<ReadonlySet<string>>;
  /** whether its tool `name` takes this argument */
  takes: (name: string, argument: string) => Promise<boolean>;
  call: (name: string, args: Json) => Promise<Json>;
  act: (name: string, args: Json) => Promise<Json>;
  /** what the tool allows is read again: the user may have signed in again since */
  forget: () => void;
}

const SLUG = /^[a-z0-9][a-z0-9_-]{0,99}$/i;
const SHORT_ID = /^[A-Z0-9][A-Z0-9_]*(?:-[A-Z0-9_]+)+$/i;
/** what is typed in the search as an issue's own name */
const NAMED = /^[A-Z][A-Z0-9_]*(?:-[A-Z0-9_]+)+$/;
const ACTOR =/^(?:user|team):\d{1,19}$/;
const STATUSES: Record<string, string> = { open: 'is:unresolved', resolved: 'is:resolved', ignored: 'is:ignored' };
const SORTS = ['date', 'new', 'freq', 'user'];
const PRIORITIES = ['high', 'medium', 'low'];
const MAX_SEARCH = 200;
const MAX_NOTE = 4000;
/** the most one search gives: a count that reaches it is « 100+ » */
const MOST = 100;
const SHOWN = 50;
const MAX_PAGES = 8;
const CRUMBS = 8;
const DAY_MINUTES = 24 * 60;
/** Sentry's tools reached by name through this one, when it does not list them itself */
const GATEWAY = 'execute_sentry_tool';
/** what an allowed sign-in may do on an issue */
const UPDATE = 'update_issue';

/** Each change the page may ask of an issue, as Sentry's tool takes it. */
const CHANGES: Record<string, (value: unknown) => Json | null> = {
  resolve: (when) => ({ status: when === 'next' ? 'resolvedInNextRelease' : 'resolved' }),
  reopen: () => ({ status: 'unresolved' }),
  ignore: (until) => ({
    status: 'ignored',
    ...(until === 'day' ? { ignoreMode: 'forDuration', ignoreDurationMinutes: DAY_MINUTES } : until === 'count' ? { ignoreMode: 'untilOccurrenceCount', ignoreCount: 100 } : { ignoreMode: 'forever' }),
  }),
  assign: (actor) => (actor === '' ? { assignedTo: null } : typeof actor === 'string' && ACTOR.test(actor) ? { assignedTo: actor } : null),
  prioritize: (priority) => (PRIORITIES.includes(String(priority)) ? { priority } : null),
};

const refused = (what: string): never => { throw new ServiceError('failed', `Sentry: ${what}?`); };
const taken = (value: unknown, pattern: RegExp, what: string): string => (typeof value === 'string' && pattern.test(value) ? value : refused(what));
const orNull = (value: unknown) => asString(value) || null;

/** « TypeError: x is not a function »: the type and what it says; a title that names no type is all type. */
function titleParts(title: string): { type: string; message: string } {
  const [, type, message] = /^([\w.$]{1,80}): (.+)$/s.exec(title) ?? [];
  return type ? { type, message } : { type: title, message: '' };
}

function issueOf(raw: Json) {
  const shortId = asString(raw.shortId), title = asString(raw.title), status = asString(raw.status), slug = asString(raw.projectSlug) || asString(raw.project);
  const assignee = asString(raw.assignedTo), link = asString(raw.url);
  return {
    id: shortId, shortId, title, ...titleParts(title), place: asString(raw.culprit), level: null, substatus: orNull(raw.substatus),
    status: status.startsWith('resolved') ? 'resolved' : status === 'ignored' ? 'ignored' : 'open',
    assignee: assignee ? { key: null, name: assignee } : null, project: { id: slug, slug },
    count: asNumber(raw.occurrences), users: asNumber(raw.usersImpacted), firstSeen: orNull(raw.firstSeen), lastSeen: orNull(raw.lastSeen),
    link: link.startsWith('https://') ? link : null,
    details: { nextRelease: status === 'resolvedInNextRelease', release: null, until: null, times: null }, days: null,
  };
}

const pathOf = (address: string) => { try { return new URL(address, 'https://page.invalid').pathname; } catch { return ''; } };
const named = (context: unknown) => { const { name, version } = asJson(context); return [name, version].filter((part) => typeof part === 'string' && part).join(' '); };

function framesOf(stacktrace: unknown) {
  return asArray(asJson(stacktrace).frames).filter(isJson).map((frame) => ({
    file: asString(frame.filename) || asString(frame.module) || asString(frame.absPath), line: typeof frame.lineNo === 'number' ? frame.lineNo : null,
    name: asString(frame.function), own: frame.inApp === true, code: codeAt(frame),
  })).reverse();
}
/** The line of code a frame stopped at, among those Sentry gives around it. */
function codeAt(frame: Json): string {
  const line = asArray(frame.context).find((each) => Array.isArray(each) && each[0] === frame.lineNo);
  return Array.isArray(line) ? asString(line[1]) : '';
}

function crumbOf(raw: Json, at: string | null) {
  const category = asString(raw.category), type = asString(raw.type), message = asString(raw.message);
  // cut short by Sentry past a length: what cannot be read is left out
  let data: Json = {};
  try { data = asJson(JSON.parse(asString(raw.data) || '{}')); } catch { /* the message is enough */ }
  const gap = Date.parse(at ?? '') - Date.parse(asString(raw.timestamp));
  const seconds = Number.isNaN(gap) ? null : Math.max(0, gap / 1000);
  if (type === 'http' || ['xhr', 'fetch', 'http'].includes(category)) return { kind: 'call', title: [asString(data.method), pathOf(asString(data.url))].filter(Boolean).join(' ') || message || category, text: String(data.status_code ?? data.reason ?? ''), seconds };
  if (type === 'navigation' || category === 'navigation') return { kind: 'page', title: pathOf(asString(data.to)) || message || category, text: data.from ? pathOf(asString(data.from)) : '', seconds };
  const kind = category.startsWith('ui.') || type === 'user' ? 'click' : ['query', 'sql'].some((word) => category.includes(word)) ? 'data' : raw.level === 'error' ? 'error' : 'log';
  return { kind, title: message || category || type, text: message ? category : '', seconds };
}

function eventOf(raw: Json, crumbs: readonly Json[]) {
  const tags = asArray(raw.tags).filter(isJson), contexts = asJson(raw.contexts), user = asJson(raw.user);
  const tag = (key: string) => asString(tags.find((each) => each.key === key)?.value);
  const exception = asJson(asArray(raw.exceptions).at(-1)), threads = asArray(raw.threads).filter(isJson);
  const at = orNull(raw.occurredAt);
  const trace = [exception.stacktrace, asJson(raw.crashedThread).stacktrace, threads[0]?.stacktrace, raw.stacktrace].find((each) => asArray(asJson(each).frames).length > 0);
  return {
    at, type: asString(exception.type), message: asString(exception.value) || asString(raw.message),
    browser: named(contexts.browser) || tag('browser'), system: named(contexts.os) || named(contexts.client_os) || tag('os'), runtime: named(contexts.runtime) || tag('runtime'),
    level: orNull(tag('level')), release: tag('release'), environment: tag('environment'), person: ['id', 'username', 'email', 'ipAddress'].map((key) => asString(user[key])).find(Boolean) ?? '',
    page: pathOf(tag('url')) || tag('transaction'), frames: framesOf(trace), crumbs: crumbs.slice(-CRUMBS).map((each) => crumbOf(each, at)),
  };
}

export function sentryOperations(tool: ToolAccess): ServiceOperations {
  async function ask(name: string, args: Json): Promise<Json> {
    try {
      const names = await tool.names();
      const through = !names.has(name) && names.has(GATEWAY);
      if (!through && !names.has(name)) throw new ServiceError('failed', st.mods.services.sentryReads);
      return await (through ? tool.call(GATEWAY, { name, arguments: args }) : tool.call(name, args));
    } catch (error) {
      if (!(error instanceof ToolCallError)) throw error;
      if (error.reason === 'signedOut') throw new ServiceError('disconnected', st.mods.services.disconnected);
      const said = error.message.replace(/\s+/g, ' ').replaceAll('*', '').trim().slice(0, 300);
      throw new ServiceError('failed', error.reason === 'refused' && said ? st.mods.services.said('Sentry', said) : st.mods.services.unreachable);
    }
  }
  const optional = <Value>(asked: Promise<Value>, otherwise: Value) => asked.catch((error: unknown) => { if (error instanceof ServiceError && error.reason === 'disconnected') throw error; return otherwise; });

  /** Every page of a list. */
  async function all(name: string, key: string, args: Json): Promise<Json[]> {
    const found: Json[] = [];
    let cursor: string | null = null;
    for (let page = 0; page < MAX_PAGES; page++) {
      const answer: Json = await ask(name, cursor ? { ...args, cursor } : args);
      found.push(...asArray(answer[key]).filter(isJson));
      cursor = orNull(answer.nextCursor);
      if (!cursor || answer.hasMore === false) break;
    }
    return found;
  }

  const organizationOf = (args: Json) => ({ organizationSlug: taken(args.organization, SLUG, 'organization') });
  const issueArgs = (args: Json) => ({ ...organizationOf(args), issueId: taken(args.id, SHORT_ID, 'id') });
  const search = async (args: Json, words: readonly string[], limit: number) => {
    const project = args.project === '' || args.project === undefined ? {} : { projectSlugOrId: taken(args.project, SLUG, 'project') };
    return asArray((await ask('search_issues', { ...organizationOf(args), ...project, query: words.filter(Boolean).join(' '), sort: SORTS.includes(asString(args.sort)) ? args.sort : 'date', limit })).issues).filter(isJson);
  };

  return {
    async setup(args) {
      tool.forget();
      const organizations = (await all('find_organizations', 'organizations', {})).map((each) => asString(each.slug)).filter((slug) => SLUG.test(slug)).sort();
      const organization = organizations.find((slug) => slug === args.organization) ?? organizations[0] ?? null;
      const [projects, me, names] = await Promise.all([
        organization ? all('find_projects', 'projects', { organizationSlug: organization }) : [],
        optional(ask('whoami', {}).then((answer) => orNull(asJson(answer.user).id)), null),
        tool.names(),
      ]);
      const slugs = projects.map((each) => asString(each.slug)).filter(Boolean).sort((a, b) => a.localeCompare(b));
      return { organization, organizations, projects: slugs.map((slug) => ({ id: slug, slug })), me: me ? `user:${me}` : null, writes: names.has(UPDATE) };
    },

    async issues(args) {
      const text = args.text === undefined ? '' : args.text;
      if (typeof text !== 'string' || text.length > MAX_SEARCH) return refused('text');
      const words = text.replace(/\s+/g, ' ').trim();
      const found = await search(args, [STATUSES[asString(args.status)] ?? STATUSES.open, args.mine === true ? 'assigned:me' : '', NAMED.test(words) ?`issue:${words}` : words], SHOWN);
      return found.map(issueOf);
    },

    async figures(args) {
      const count = async (word: string) => { const { length } = await search({ ...args, sort: 'date' }, [STATUSES.open, word], MOST); return { number: length, more: length >= MOST }; };
      const [fresh, mine] = await Promise.all([count('firstSeen:-24h'), optional(count('assigned:me'), null)]);
      return { fresh, mine, received: null };
    },

    async issue(args) {
      const asked = issueArgs(args);
      const [found, trail] = await Promise.all([ask('get_issue_details', asked), optional(ask('get_issue_breadcrumbs', asked), {} as Json)]);
      return { issue: issueOf(asJson(found.issue)), event: isJson(found.event) ? eventOf(found.event, asArray(trail.breadcrumbs).filter(isJson)) : null };
    },

    async notes(args) {
      const { comments } = await ask('get_issue_activity', issueArgs(args));
      return asArray(comments).filter(isJson).map((each) => ({ id: asString(each.id), author: asString(each.author) || 'Sentry', at: orNull(each.dateCreated), text: asString(each.text) }))
        .sort((a, b) => (a.at ?? '').localeCompare(b.at ?? ''));
    },

    async members(args) {
      const { members, teams } = await ask('find_project_members', { ...organizationOf(args), projectSlug: taken(args.project, SLUG, 'project') });
      const people = asArray(members).filter(isJson).map((each) => ({ key: asString(each.actor), name: asString(each.name) || asString(each.email) }));
      return [...people, ...asArray(teams).filter(isJson).map((each) => ({ key: asString(each.actor), name: `#${asString(each.slug)}` }))].filter(({ key }) => ACTOR.test(key));
    },

    async change(args) {
      const kind = asString(args.kind);
      const change = Object.hasOwn(CHANGES, kind) ? CHANGES[kind](args.value) : null;
      if (!change) return refused('change');
      await ask(UPDATE, { ...issueArgs(args), ...change });
      return null;
    },

    async note(args) {
      const text = asString(args.text).trim();
      if (!text || text.length > MAX_NOTE) return refused('text');
      await ask('add_issue_note', { ...issueArgs(args), text });
      return null;
    },
  };
}
