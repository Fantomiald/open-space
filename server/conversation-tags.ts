// The tags of conversations whose session left Open Space: kept under the conversation's id, so that "Reprendre" can
// find a conversation by its tags (a ticket key put only there) and the session gets them back when it is resumed.
import { readFile, rename, writeFile } from 'node:fs/promises';
import { asJson, isJson } from './json.ts';
import { renamedTags, storedTags } from '../shared/tags.ts';

export class ConversationTags {
  private tags = new Map<string, string[]>();
  private titles = new Map<string, string>();
  private file: string;

  constructor(file: string) {
    this.file = file;
  }

  async load() {
    try {
      const raw: unknown = JSON.parse(await readFile(this.file, 'utf8'));
      if (!isJson(raw)) return;
      for (const [id, entry] of Object.entries(asJson(raw.conversations))) {
        const tags = storedTags(asJson(entry));
        if (tags.length) this.tags.set(id, tags);
        const title = asJson(entry).title;
        if (typeof title === 'string' && title.trim()) this.titles.set(id, title.trim().slice(0, 120));
      }
    } catch { /* none yet */ }
  }

  get(id: string): string[] | undefined { return this.tags.get(id); }

  title(id: string): string | undefined { return this.titles.get(id); }

  /** All of them, for a search: a copy that does not change after. */
  all(): ReadonlyMap<string, readonly string[]> { return new Map(this.tags); }

  async renameTag(from: string, to: string) {
    let changed = false;
    for (const [id, tags] of this.tags) {
      const next = renamedTags(tags, from, to);
      if (next) { this.tags.set(id, next); changed = true; }
    }
    if (changed) await this.write();
  }

  /** Keeps `tags` and `title` for the conversation, or forgets them when there are none. */
  async set(id: string, tags: readonly string[], title?: string) {
    const changed = tags.length || title || this.tags.has(id) || this.titles.has(id);
    if (tags.length) this.tags.set(id, [...tags]);
    else this.tags.delete(id);
    if (title) this.titles.set(id, title);
    else this.titles.delete(id);
    if (changed) await this.write();
  }

  private async write() {
    const temporary = `${this.file}.${process.pid}.tmp`;
    const ids = new Set([...this.tags.keys(), ...this.titles.keys()]);
    const conversations = Object.fromEntries([...ids].map((key) => [key, { tags: this.tags.get(key) ?? [], ...(this.titles.has(key) ? { title: this.titles.get(key) } : {}) }]));
    await writeFile(temporary, JSON.stringify({ conversations }, null, 2), { mode: 0o600 });
    await rename(temporary, this.file);
  }
}
