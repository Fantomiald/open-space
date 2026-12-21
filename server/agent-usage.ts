// OFFICE_DIR/agent-usage.json: the turns Open Space saw end on a session run on another agent than Claude Code,
// by hour (shared/agent-usage.ts), kept 90 days. Only sessions run through Open Space are here, by design.

import { chmodSync, readFileSync, renameSync, writeFileSync } from 'node:fs';
import { addAgentTurn, keepRecent, type AgentBucket, type AgentTurn } from '../shared/agent-usage.ts';
import { asJson, asNumber, asString } from './json.ts';

const VERSION = 1;

/** The buckets of a file's text; a damaged or foreign file gives none, a damaged entry is left out. */
export function parseAgentBuckets(text: string): AgentBucket[] {
  try {
    const raw = asJson(JSON.parse(text));
    if (raw.version !== VERSION || !Array.isArray(raw.buckets)) return [];
    return raw.buckets.flatMap((entry): AgentBucket[] => {
      const bucket = asJson(entry);
      const provider = asString(bucket.provider);
      const hour = asNumber(bucket.hour);
      const turns = asNumber(bucket.turns);
      if (!provider || !hour || turns < 1) return [];
      const tokens = asNumber(bucket.tokens);
      const costUsd = asNumber(bucket.costUsd);
      return [{ hour, provider, model: asString(bucket.model), project: asString(bucket.project), turns, ...(tokens > 0 ? { tokens } : {}), ...(costUsd > 0 ? { costUsd } : {}) }];
    });
  } catch { return []; }
}

export class AgentUsage {
  private buckets: AgentBucket[] = [];
  private file: string;
  private log: (message: string, error?: unknown) => void;
  private now: () => number;

  constructor(options: { file: string; log: (message: string, error?: unknown) => void; now?: () => number }) {
    this.file = options.file;
    this.log = options.log;
    this.now = options.now ?? Date.now;
    try { this.buckets = keepRecent(parseAgentBuckets(readFileSync(this.file, 'utf8')), this.now()); } catch { /* none yet */ }
  }

  /** The buckets of the last 90 days. */
  all(): AgentBucket[] { return keepRecent(this.buckets, this.now()); }

  record(turn: AgentTurn) {
    this.buckets = addAgentTurn(keepRecent(this.buckets, this.now()), turn);
    this.save();
  }

  private save() {
    const temporary = `${this.file}.${process.pid}.tmp`;
    try {
      writeFileSync(temporary, JSON.stringify({ version: VERSION, buckets: this.buckets }), { mode: 0o600 });
      chmodSync(temporary, 0o600);
      renameSync(temporary, this.file);
    } catch (error) { this.log('agent usage not saved', error); }
  }
}
