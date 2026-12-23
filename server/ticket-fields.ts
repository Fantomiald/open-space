// The fields a ticket has of its own, whatever its project calls them (a deliverable's address, points, a due date): read
// from what the service says can be changed, drawn by the mod's page and set by an agent through the same shape.
import { st } from './i18n/index.ts';
import { asArray, asJson, asString, isJson, type Json } from './json.ts';
import { ServiceError } from './mod-services.ts';

export type FieldKind = 'text' | 'long' | 'url' | 'number' | 'date' | 'choice' | 'choices' | 'words' | 'person' | 'links' | 'shown';
export interface FieldOption { id: string; name: string }
export interface FieldLink { title: string; url: string }
export interface TicketField {
  id: string;
  name: string;
  /** `shown`: read only */
  kind: FieldKind;
  /** an option or a person by id, several as a list */
  value: string | number | string[] | FieldLink[] | null;
  required: boolean;
  options?: FieldOption[];
  /** the name of the person in `value` */
  label?: string;
  /** the ticket's points, which its card shows too */
  points?: true;
}

const DAY = /^\d{4}-\d{2}-\d{2}$/;
const PERSON = /^[\w:-]{1,128}$/;
const WORD = /^\S{1,255}$/;
const MAX_LINE = 255, MAX_LONG = 20_000, MAX_LIST = 100;
const POINTS = /^story points?( estimate)?$/i;
const POINTS_TYPE = /:jsw-story-points$/;
const OWN_ROWS = new Set(['summary', 'description', 'priority', 'labels', 'assignee', 'issuetype', 'project', 'comment', 'attachment', 'issuelinks', 'environment', 'issuerestriction', 'timetracking', 'worklog', 'parent', 'reporter', 'security']);
const CUSTOM_KINDS: Record<string, FieldKind> = {
  url: 'url', textfield: 'text', textarea: 'long', float: 'number', 'jsw-story-points': 'number', datepicker: 'date', duedate: 'date', select: 'choice', radiobuttons: 'choice',
  multiselect: 'choices', multicheckboxes: 'choices', components: 'choices', fixVersions: 'choices', versions: 'choices', labels: 'words', userpicker: 'person', 'gh-sprint': 'shown', datetime: 'shown', cascadingselect: 'shown',
};
const PLAIN_KINDS: Record<string, FieldKind> = { string: 'text', number: 'number', date: 'date', option: 'choice', user: 'person' };
const FIRST: Partial<Record<FieldKind, number>> = { url: 0, number: 1, shown: 3 };

const refused = (message: string): never => { throw new ServiceError('failed', message); };
const nameOf = (raw: unknown) => asString(raw) || asString(asJson(raw).value) || asString(asJson(raw).name) || asString(asJson(raw).displayName);
const idOf = (raw: unknown) => { const { id } = asJson(raw); return typeof id === 'number' ? String(id) : asString(id); };

function kindOf(schema: Json): FieldKind | null {
  const type = asString(schema.inputType) || asString(schema.type), custom = asString(schema.fieldType) || asString(schema.custom) || asString(schema.system);
  const own = custom.split(':').at(-1) ?? '';
  if (Object.hasOwn(CUSTOM_KINDS, own)) return CUSTOM_KINDS[own];
  if (custom) return type === 'number' ? 'number' : type === 'date' ? 'date' : null;
  if (type === 'array') return ['option', 'component', 'version'].includes(asString(schema.items)) ? 'choices' : schema.items === 'string' ? 'words' : null;
  return Object.hasOwn(PLAIN_KINDS, type) ? PLAIN_KINDS[type] : null;
}

function shownValue(raw: unknown): string | null {
  const all = asArray(raw).filter(isJson);
  const sprint = all.find((each) => each.state === 'active') ?? all.find((each) => each.state === 'future') ?? all.at(-1);
  if (sprint) return nameOf(sprint) || null;
  const child = nameOf(asJson(raw).child);
  return [nameOf(raw), child].filter(Boolean).join(' / ') || null;
}

/** The text of a long field when plain text says it whole, null when writing it back would lose its layout. */
export type LongText = (raw: unknown) => { text: string; whole: boolean };

function read(id: string, about: Json, raw: unknown, longText: LongText): TicketField | null {
  const schema = asJson(about.schema), kind = kindOf(schema), name = asString(about.name) || id;
  if (!kind) return null;
  const required = about.required === true && about.hasDefaultValue !== true;
  const field = { id, name, required };
  const set = Array.isArray(about.operations) ? about.operations.includes('set') : true;
  if (kind === 'long') {
    const { text, whole } = longText(raw);
    return { ...field, kind: whole && set ? 'long' : 'shown', value: text || null };
  }
  if (kind === 'shown' || !set) return { ...field, kind: 'shown', value: shownValue(raw) };
  if (kind === 'number') {
    const points = POINTS.test(name) || POINTS_TYPE.test(asString(schema.fieldType) || asString(schema.custom));
    return { ...field, kind, value: typeof raw === 'number' ? raw : null, ...(points ? { points } : {}) };
  }
  if (kind === 'person') return { ...field, kind, value: asString(asJson(raw).accountId) || null, label: nameOf(raw) };
  if (kind === 'words') return { ...field, kind, value: asArray(raw).filter((each) => typeof each === 'string') };
  if (kind === 'choice' || kind === 'choices') {
    const options = asArray(about.allowedValues).filter(isJson).filter((each) => each.archived !== true && each.disabled !== true).map((each) => ({ id: idOf(each), name: nameOf(each) })).filter((each) => each.id && each.name);
    const chosen = (Array.isArray(raw) ? raw : raw ? [raw] : []).map((each) => {
      const known = options.find((option) => option.id === idOf(each)) ?? options.find((option) => option.name === nameOf(each));
      const option = known ?? { id: idOf(each) || nameOf(each), name: nameOf(each) };
      if (!known) options.push(option);
      return option.id;
    });
    return { ...field, kind, options, value: kind === 'choices' ? chosen : chosen[0] ?? null };
  }
  return { ...field, kind, value: asString(raw) || null };
}

/** The fields described in `about` (by id, or a list naming its `fieldId`), with their values; those the page draws on a row of its own are left out. */
export function fieldsOf(about: unknown, given: (id: string) => unknown, longText: LongText): TicketField[] {
  const entries: [string, Json][] = Array.isArray(about) ? about.filter(isJson).map((each) => [asString(each.fieldId) || asString(each.id), each]) : Object.entries(asJson(about)).map(([id, each]) => [id, asJson(each)]);
  return entries.filter(([id]) => id && !OWN_ROWS.has(id)).map(([id, each]) => read(id, each, given(id), longText)).filter((field) => field !== null)
    .filter((field) => field.kind !== 'shown' || field.value !== null || field.required)
    .sort((a, b) => (FIRST[a.kind] ?? 2) - (FIRST[b.kind] ?? 2));
}

export const shownField = (id: string, name: string, value: string): TicketField[] => (value ? [{ id, name, kind: 'shown', value, required: false }] : []);

/** The field asked by its id or its name. */
export function fieldNamed(fields: readonly TicketField[], asked: unknown): TicketField {
  const wanted = asString(asked).trim().toLowerCase();
  const found = fields.find((field) => field.id.toLowerCase() === wanted) ?? fields.find((field) => field.name.toLowerCase() === wanted);
  return found && found.kind !== 'shown' ? found : refused(st.mods.services.noField(asString(asked), fields.filter((field) => field.kind !== 'shown').map((field) => field.name)));
}

/** What was given for a field, checked: an option by its id (it may be asked by name), a list as a list, null to empty it. */
export function checkedValue(field: TicketField, given: unknown): string | number | string[] | null {
  const { kind, options = [] } = field;
  const bad = () => refused(st.mods.services.badValue(field.name, options.map((option) => option.name)));
  if (given === null || given === undefined || given === '') return kind === 'choices' || kind === 'words' ? [] : null;
  const listed = () => { const all = Array.isArray(given) ? given : [given]; return all.length <= MAX_LIST ? all : bad(); };
  const option = (asked: unknown) => {
    const wanted = String(asked).trim().toLowerCase();
    return (options.find((each) => each.id === asked) ?? options.find((each) => each.name.toLowerCase() === wanted))?.id ?? bad();
  };
  switch (kind) {
    case 'number': { const value = typeof given === 'string' ? Number(given) : given; return typeof value === 'number' && Number.isFinite(value) ? value : bad(); }
    case 'choice': return option(given);
    case 'choices': return [...new Set(listed().map(option))];
    case 'words': return [...new Set(listed().map((each) => (typeof each === 'string' && WORD.test(each) ? each : bad())))];
    case 'shown': return bad();
    default: {
      if (typeof given !== 'string') return bad();
      const text = given.trim();
      if (kind === 'date') return DAY.test(text) && !Number.isNaN(Date.parse(text)) ? text : bad();
      if (kind === 'person') return PERSON.test(text) ? text : bad();
      if (kind === 'url' || kind === 'links') return URL.canParse(text) && /^https?:$/.test(new URL(text).protocol) ? text : bad();
      return text.length <= (kind === 'long' ? MAX_LONG : MAX_LINE) ? text : bad();
    }
  }
}

/** A checked value as Jira takes it. */
export function jiraValue({ kind }: TicketField, value: string | number | string[] | null, long: (text: string) => unknown, person: (id: string) => unknown): unknown {
  if (value === null || typeof value === 'number') return value;
  if (Array.isArray(value)) return kind === 'choices' ? value.map((id) => ({ id })) : value;
  return kind === 'choice' ? { id: value } : kind === 'person' ? person(value) : kind === 'long' ? long(value) : value;
}

/** The fields a refusal is about: those the service names, else those whose name is in what it says. */
export function fieldsToFill(fields: readonly TicketField[], message: string, ids: readonly string[] = []): TicketField[] {
  const said = message.toLowerCase(), open = fields.filter((field) => field.kind !== 'shown');
  const named = open.filter((field) => ids.includes(field.id));
  if (named.length) return named;
  const letter = /[\p{L}\p{N}]/u;
  return open.filter(({ name }) => {
    const word = name.toLowerCase(), at = said.indexOf(word);
    return at >= 0 && !letter.test(said[at - 1] ?? '') && !letter.test(said[at + word.length] ?? '');
  });
}

/** The values the page or an agent gives several fields at once, by id or name. */
export function givenValues(raw: unknown): [string, unknown][] {
  if (raw === undefined || raw === null) return [];
  const given = isJson(raw) ? Object.entries(raw) : [];
  return isJson(raw) && given.length <= MAX_LIST ? given : refused('set?');
}
