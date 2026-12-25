import { st } from './i18n/index.ts';
import { isJson, type Json } from './json.ts';
import type { ToolAccess } from './mod-sentry.ts';
import { ServiceError } from './mod-services.ts';
import { ToolCallError } from './tool-calls.ts';

const MAX_DEPTH = 6;
const MAX_SAID = 300;

const inside = (each: unknown): unknown[] => (Array.isArray(each) ? each : isJson(each) ? Object.values(each) : []);

export function rowsIn(answer: unknown, isRow: (row: Json) => boolean): Json[] {
  let level: unknown[] = [answer];
  for (let depth = 0; depth < MAX_DEPTH && level.length; depth++) {
    for (const each of level) if (Array.isArray(each) && each.some((row) => isJson(row) && isRow(row))) return each.filter(isJson).filter(isRow);
    level = level.flatMap(inside);
  }
  return [];
}

export function recordIn(answer: unknown, isRecord: (record: Json) => boolean): Json | null {
  let level: unknown[] = [answer];
  for (let depth = 0; depth < MAX_DEPTH && level.length; depth++) {
    const found = level.filter(isJson).find(isRecord);
    if (found) return found;
    level = level.flatMap(inside);
  }
  return null;
}

/** What a tool says when it refuses: its own words, out of the JSON some wrap them in, and the fields it names. */
export function refusalIn(text: string): { said: string; named: string[] } {
  const start = text.indexOf('{');
  let raw: unknown = null;
  try { raw = start < 0 ? null : JSON.parse(text.slice(start)); } catch { /* plain words */ }
  if (!isJson(raw)) return { said: text, named: [] };
  const errors = recordIn(raw, (record) => isJson(record.errors) && Object.values(record.errors).some((each) => typeof each === 'string'))?.errors;
  const byField = isJson(errors) ? Object.entries(errors).filter((entry): entry is [string, string] => typeof entry[1] === 'string') : [];
  const listed = recordIn(raw, (record) => Array.isArray(record.errorMessages) && record.errorMessages.length > 0)?.errorMessages;
  const general = (Array.isArray(listed) ? listed : []).filter((each) => typeof each === 'string');
  const { message } = recordIn(raw, (record) => typeof record.message === 'string' && !!record.message) ?? {};
  const said = [...general, ...byField.map(([, words]) => words)].join(' ') || (typeof message === 'string' ? message : '');
  return { said: said || text, named: byField.map(([field]) => field) };
}

const ENTITIES: Record<string, string> = { amp: '&', lt: '<', gt: '>', quot: '"', nbsp: ' ', '#39': "'" };

export function plainText(text: string): string {
  return text.replace(/\r\n?/g, '\n').replace(/<!--[\s\S]*?-->/g, '').replace(/<li[^>\n]*>/gi, '- ').replace(/<br\s*\/?>|<\/(?:p|div|li|h[1-6]|tr|blockquote|pre)>/gi, '\n')
    .replace(/!\[([^\]]*)\]\([^)]*\)/g, '$1').replace(/\[([^\]]+)\]\([^)]*\)/g, '$1').replace(/<\/?[a-z][^>\n]*>/gi, '').replace(/^#{1,6}\s+/gm, '').replace(/^```.*$/gm, '')
    .replace(/(\*\*|__)(.+?)\1/g, '$2').replace(/`([^`\n]+)`/g, '$1').replace(/&(amp|lt|gt|quot|nbsp|#39);/g, (_, name: string) => ENTITIES[name] ?? '').replace(/\n{3,}/g, '\n\n').trim();
}

interface Gateway { reads: string; writes: string; wrap: (name: string, args: Json) => Json }

export function asker(service: string, tool: ToolAccess, onlyReads: string, gateway?: Gateway) {
  async function ask(name: string, args: Json, writes: boolean): Promise<Json> {
    try {
      const names = await tool.names(), through = gateway?.[writes ? 'writes' : 'reads'];
      const run = writes ? tool.act : tool.call;
      if (names.has(name)) return await run(name, args);
      if (gateway && through && names.has(through)) return await run(through, gateway.wrap(name, args));
      throw new ServiceError('failed', writes ? onlyReads : st.mods.services.missing(service));
    } catch (error) {
      if (!(error instanceof ToolCallError)) throw error;
      if (error.reason === 'signedOut') throw new ServiceError('disconnected', st.mods.services.disconnected);
      const refusal = refusalIn(error.message), said = refusal.said.replace(/\s+/g, ' ').trim().slice(0, MAX_SAID);
      throw new ServiceError('failed', error.reason === 'refused' && said ? st.mods.services.said(service, said) : st.mods.services.unreachable, { named: refusal.named });
    }
  }
  return { read: (name: string, args: Json) => ask(name, args, false), write: (name: string, args: Json) => ask(name, args, true) };
}

export const unlessDisconnected = <Value>(asked: Promise<Value>, otherwise: Value) =>
  asked.catch((error: unknown) => { if (error instanceof ServiceError && error.reason === 'disconnected') throw error; return otherwise; });
