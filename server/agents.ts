import { randomBytes } from 'node:crypto';
import { readFile, rename, writeFile } from 'node:fs/promises';
import {
  type Agent, agentFields, isPreset, libraryOf, type LibraryAgent, MAX_AGENTS, monsterLook, parseAgent,
  presetAgents, sameAgent,
} from '../shared/agents.ts';
import { st } from './i18n/index.ts';
import { asArray, isJson } from './json.ts';

export interface LegacyAgent { name: string; agent: unknown }

export class Agents {
  private saved: Agent[] = [];
  private file: string;
  private writes: Promise<unknown> = Promise.resolve();

  constructor(file: string) {
    this.file = file;
  }

  async load() {
    try {
      const raw: unknown = JSON.parse(await readFile(this.file, 'utf8'));
      if (!isJson(raw)) return;
      const seen = new Set<string>();
      this.saved = asArray(raw.agents).flatMap((entry) => {
        const agent = parseAgent(entry);
        if (!agent || seen.has(agent.id)) return [];
        seen.add(agent.id);
        return [agent];
      });
    } catch { /* none yet */ }
  }

  list(): LibraryAgent[] { return libraryOf(presetAgents(st.agents.presets), this.saved); }

  get(id: string): LibraryAgent | undefined { return this.list().find((agent) => agent.id === id); }

  async save(agent: Agent): Promise<boolean> {
    const fields = agentFields(agent);
    const index = this.saved.findIndex((each) => each.id === fields.id);
    if (isPreset(fields.id)) {
      const preset = presetAgents(st.agents.presets).find((each) => each.id === fields.id)!;
      if (sameAgent(preset, fields)) { if (index >= 0) this.saved.splice(index, 1); }
      else if (index >= 0) this.saved[index] = fields;
      else this.saved.push(fields);
    } else if (index >= 0) this.saved[index] = fields;
    else if (this.saved.filter((each) => !isPreset(each.id)).length >= MAX_AGENTS) return false;
    else this.saved.push(fields);
    await this.store();
    return true;
  }

  async create(fields: Omit<Agent, 'id' | 'look'>): Promise<LibraryAgent | null> {
    const id = randomBytes(6).toString('hex');
    return (await this.save({ ...fields, id, look: monsterLook() })) ? this.get(id) ?? null : null;
  }

  async remove(id: string) {
    if (isPreset(id) || !this.saved.some((each) => each.id === id)) return;
    this.saved = this.saved.filter((each) => each.id !== id);
    await this.store();
  }

  async reset(id: string) {
    if (!isPreset(id) || !this.saved.some((each) => each.id === id)) return;
    this.saved = this.saved.filter((each) => each.id !== id);
    await this.store();
  }

  async adopt(legacy: readonly LegacyAgent[], random: () => number = Math.random): Promise<Map<string, string>> {
    const ids = new Map<string, string>();
    for (const { name, agent } of legacy) {
      const id = randomBytes(6).toString('hex');
      const parsed = parseAgent({ ...(isJson(agent) ? agent : {}), id, name, look: monsterLook(random) });
      if (!parsed) continue;
      this.saved.push(parsed);
      ids.set(name, id);
    }
    if (ids.size) await this.store();
    return ids;
  }

  private store(): Promise<void> {
    const write = this.writes.then(async () => {
      const temporary = `${this.file}.${process.pid}.tmp`;
      await writeFile(temporary, JSON.stringify({ agents: this.saved }, null, 2), { mode: 0o600 });
      await rename(temporary, this.file);
    });
    this.writes = write.catch(() => {});
    return write;
  }
}
