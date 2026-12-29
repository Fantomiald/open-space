/** The ticket or the issue a session works on: `key` as its service writes it (PROJ-3, #157). */
export interface Ticket { key: string; title: string; url: string }

const MAX = { key: 40, title: 300, url: 2000 };

export function parseTicket(raw: unknown): Ticket | null {
  if (typeof raw !== 'object' || raw === null) return null;
  const text = (name: string) => { const value = (raw as Record<string, unknown>)[name]; return typeof value === 'string' ? value.trim() : ''; };
  const key = text('key'), url = text('url');
  if (!key || key.length > MAX.key || /\s/.test(key) || !/^https?:\/\/\S+$/.test(url) || url.length > MAX.url) return null;
  return { key, title: text('title').slice(0, MAX.title), url };
}
