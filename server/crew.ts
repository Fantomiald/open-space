import { readFile, rename, writeFile } from 'node:fs/promises';
import type { CrewMember } from '../shared/protocol.ts';
import type { LegacyAgent } from './agents.ts';
import { asArray, asString, isJson } from './json.ts';
import { MAX_NAME } from './messages.ts';

export class Crew {
  private entries: Record<string, unknown>[] = [];
  private legacy: LegacyAgent[] = [];
  private file: string;

  constructor(file: string) {
    this.file = file;
  }

  async load() {
    this.legacy = [];
    try {
      const raw: unknown = JSON.parse(await readFile(this.file, 'utf8'));
      this.entries = asArray(isJson(raw) ? raw.members : null).filter(isJson);
      for (const entry of this.entries) {
        const name = asString(entry.name).trim().slice(0, MAX_NAME);
        if (name && entry.self !== true && isJson(entry.agent)) this.legacy.push({ name, agent: entry.agent });
      }
    } catch { this.entries = []; }
  }

  get selfName(): string | null {
    const self = this.entries.find((entry) => entry.self === true);
    return self ? asString(self.name).trim().slice(0, MAX_NAME) || null : null;
  }

  list(): CrewMember[] {
    const name = this.selfName;
    return name ? [{ name, self: true }] : [];
  }

  legacyAgents(): readonly LegacyAgent[] { return this.legacy; }

  async dropLegacyAgents() {
    if (!this.legacy.length) return;
    this.legacy = [];
    this.entries = this.entries.map(({ agent: _agent, ...entry }) => entry);
    const temporary = `${this.file}.${process.pid}.${Date.now()}.tmp`;
    await writeFile(temporary, JSON.stringify({ members: this.entries }, null, 2), { mode: 0o600 });
    await rename(temporary, this.file);
  }
}
