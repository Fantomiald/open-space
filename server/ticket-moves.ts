// Moving, filling and creating a ticket, the same way for each service: what is given is checked against the ticket's own
// fields, and a refusal comes back with the fields to fill (a workflow that wants a deliverable before a review).
import { st } from './i18n/index.ts';
import { asString, type Json } from './json.ts';
import { ServiceError } from './mod-services.ts';
import { checkedValue, fieldNamed, fieldsToFill, givenValues, type TicketField } from './ticket-fields.ts';

export interface TicketMove { id: string; name: string; status: { name: string }; needs?: TicketField[] }
/** A service's side of it: values go out by field id, as the service takes them. */
export interface TicketService {
  fields: () => Promise<TicketField[]>;
  moves: () => Promise<TicketMove[]>;
  encode: (field: TicketField, value: ReturnType<typeof checkedValue>) => unknown;
  edit: (values: Json) => Promise<unknown>;
  go: (move: string, values: Json) => Promise<unknown>;
}

const MAX_NAME = 255;

const encoded = (fields: readonly TicketField[], given: readonly [string, unknown][], encode: TicketService['encode']) =>
  given.map(([name, value]): [string, unknown] => { const field = fieldNamed(fields, name); return [field.id, encode(field, checkedValue(field, value))]; });

/** What `run` throws, with the fields it is about; `fields` is read only then. */
async function tellingFields<Value>(run: () => Promise<Value>, fields: () => Promise<TicketField[]>): Promise<Value> {
  try { return await run(); } catch (error) {
    if (!(error instanceof ServiceError) || error.reason === 'disconnected') throw error;
    const known = await fields().catch(() => []);
    throw new ServiceError('failed', error.message, { fields: fieldsToFill(known, error.message, error.named) });
  }
}

export async function setField(args: Json, service: TicketService) {
  const values = encoded(await service.fields(), [[asString(args.field), args.value]], service.encode);
  await service.edit(Object.fromEntries(values));
}

/** `move`: the id of a move, or the name of the status wanted. `set`: fields to fill first, by id or name. */
export async function moveTicket(args: Json, isId: RegExp, service: TicketService) {
  const asked = asString(args.move).trim(), given = givenValues(args.set);
  if (!asked || asked.length > MAX_NAME) throw new ServiceError('failed', st.mods.services.noMove(asked.slice(0, MAX_NAME), []));
  const byName = !isId.test(asked), moves = byName || given.length ? await service.moves() : [], wanted = asked.toLowerCase();
  const move = moves.find((each) => each.id === asked) ?? moves.find((each) => each.status.name.toLowerCase() === wanted) ?? moves.find((each) => each.name.toLowerCase() === wanted);
  if (byName && !move) throw new ServiceError('failed', st.mods.services.noMove(asked, [...new Set(moves.map((each) => each.status.name))]));
  const needs = move?.needs ?? [];
  const every = async () => { const own = await service.fields(); return [...needs, ...own.filter((field) => !needs.some((need) => need.id === field.id))]; };
  const values = given.length ? encoded(await every(), given, service.encode) : [];
  const onMove = (id: string) => needs.some((need) => need.id === id);
  await tellingFields(async () => {
    const first = values.filter(([id]) => !onMove(id));
    if (first.length) await service.edit(Object.fromEntries(first));
    await service.go(move?.id ?? asked, Object.fromEntries(values.filter(([id]) => onMove(id))));
  }, every);
}

/** Creates with the fields given in `set`, read from what the project asks for. */
export async function createWith<Value>(args: Json, needs: () => Promise<TicketField[]>, encode: TicketService['encode'], create: (values: Json) => Promise<Value>): Promise<Value> {
  const given = givenValues(args.set);
  const values = given.length ? encoded(await needs(), given, encode) : [];
  return tellingFields(() => create(Object.fromEntries(values)), needs);
}
