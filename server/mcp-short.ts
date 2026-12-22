// The answers of the MCP server, short. A list's row holds what is needed to choose, the whole of one is asked by id or
// name; a change answers what changed. The external program keeps the whole, indented answers its scripts read (a list
// is short if it asks so).
import { isDeepStrictEqual } from 'node:util';
import type { SessionInfo } from '../shared/protocol.ts';
import type { Team } from '../shared/teams.ts';
import { changedFields, type Trigger, type TriggerInput } from '../shared/triggers.ts';
import { asArray, asBoolean, asString, type Json } from './json.ts';
import { isWithin } from './paths.ts';

interface Listed { id: string; name: string; cwd: string }

export interface Listing<T> {
  tool: string;
  /** what a short row does not say, as the note tells it */
  leftOut: string;
  /** the field this list is filtered by besides the name and the folder */
  filter?: 'state' | 'enabled';
  short: (item: T) => object;
  whole: (item: T) => object;
}

const block = (text: string) => ({ type: 'text' as const, text });

const isNamed = (item: Listed, asked: string) => item.id === asked || item.name.toLowerCase() === asked.toLowerCase();

function passes<T extends Listed>(item: T, args: Json, filter: Listing<T>['filter']): boolean {
  const name = asString(args.name).toLowerCase();
  if (name && !item.name.toLowerCase().includes(name)) return false;
  const folder = asString(args.cwd);
  if (folder && !(item.cwd && isWithin(folder, item.cwd))) return false;
  if (!filter) return true;
  const wanted = filter === 'enabled' ? asBoolean(args.enabled) : asString(args.state) || null;
  return wanted === null || (item as unknown as Json)[filter] === wanted;
}

/** The answer of a list tool: `items` are those the caller may see, `args` what it asked of them. */
export function listAnswer<T extends Listed>(items: readonly T[], args: Json, external: boolean, list: Listing<T>) {
  const ids = asArray(args.ids).filter((each): each is string => typeof each === 'string' && each !== '');
  const unknown = ids.filter((asked) => !items.some((item) => isNamed(item, asked)));
  if (ids.length && unknown.length === ids.length) return { content: [block(`Not found: ${unknown.join(', ')}. Call ${list.tool} without ids to see them all.`)], isError: true };
  const whole = ids.length > 0 || (asBoolean(args.full) ?? external);
  const shown = items.filter((item) => (!ids.length || ids.some((asked) => isNamed(item, asked))) && passes(item, args, list.filter));
  const rows = JSON.stringify(shown.map(whole ? list.whole : list.short), null, external && whole ? 2 : undefined);
  const notes: string[] = [];
  if (!whole) {
    const filters = list.filter ? `name, cwd or ${list.filter}` : 'name or cwd';
    notes.push(`${shown.length} of ${items.length} shown. Left out: ${list.leftOut}. ids: ["<id or name>"] gives those whole; ${filters} filter.`);
  }
  if (unknown.length) notes.push(`Not found: ${unknown.join(', ')}.`);
  return { content: notes.length ? [block(rows), block(notes.join(' '))] : [block(rows)] };
}

export const shortTrigger = ({ id, name, enabled, kind, cron, mayStart }: Trigger, needsApproval: boolean) => ({
  id, name, enabled, kind, ...(kind === 'cron' ? { cron } : {}), ...(mayStart.length ? { mayStart } : {}), ...(needsApproval ? { needsApproval } : {}),
});

export const shortPipeline = ({ id, name, note }: Team, needsApproval: boolean) => ({ id, name, ...(note ? { note } : {}), ...(needsApproval ? { needsApproval } : {}) });

export const shortSession = ({ id, name, state, cwd }: SessionInfo, address: string | undefined, waits: readonly string[]) => ({
  id, name, ...(address ? { address } : {}), state, cwd, ...(waits.length ? { waitsFor: [...new Set(waits)] } : {}),
});

/** Past this many characters of JSON, a changed value is said by its length. */
const LONG_VALUE = 200;

function brief(value: unknown): unknown {
  const size = JSON.stringify(value)?.length ?? 0;
  if (size <= LONG_VALUE) return value;
  return `(${(typeof value === 'string' ? value.length : size).toLocaleString('en-US')} characters)`;
}

const briefly = (values: object, keys: Iterable<string>) => Object.fromEntries([...keys].map((key) => [key, brief((values as Json)[key])]));

const differing = (was: object, now: object) => [...new Set([...Object.keys(was), ...Object.keys(now)])].filter((key) => !isDeepStrictEqual((was as Json)[key], (now as Json)[key]));

/** What a save changed of a trigger, as `values` shows it; `always`: said even when it did not change. */
export function changedTrigger(before: TriggerInput, after: TriggerInput, values: object, always: readonly string[] = []) {
  // changedFields leaves `enabled` out: turning a trigger on or off makes no new version
  return briefly(values, new Set([...always, ...changedFields(before, after), ...(before.enabled === after.enabled ? [] : ['enabled'])]));
}

interface Crew { members: readonly { name: string }[] }

/** Who came, who left and which fields of whom changed, agents told apart by first name; null when none did. */
function changedMembers(before: Crew['members'], after: Crew['members']) {
  const keyOf = ({ name }: { name: string }) => name.toLowerCase();
  const was = new Map(before.map((member) => [keyOf(member), member]));
  const stay = new Set(after.map(keyOf));
  const added = after.filter((member) => !was.has(keyOf(member))).map((member) => member.name);
  const removed = before.filter((member) => !stay.has(keyOf(member))).map((member) => member.name);
  const changed = Object.fromEntries(after.flatMap((member) => {
    const old = was.get(keyOf(member));
    const fields = old ? differing(old, member) : [];
    return fields.length ? [[member.name, fields]] : [];
  }));
  return added.length || removed.length || Object.keys(changed).length ? { added, removed, changed } : null;
}

/** What a save changed of a pipeline, both as an agent sees them. */
export function changedPipeline<T extends Crew>(before: T, after: T) {
  const changed = briefly(after, differing(before, after).filter((key) => key !== 'members' && key !== 'lastRun'));
  const members = changedMembers(before.members, after.members);
  return members ? { ...changed, members } : changed;
}
