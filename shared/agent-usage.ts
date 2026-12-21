// What Open Space itself saw of the sessions it ran on another agent than Claude Code (Codex, OpenCode...): one bucket
// per hour, agent, model and folder. Claude Code's own figures are read from its transcripts (server/usage.ts); an
// agent has no transcript Open Space reads, and no price table: the cost is only what the agent told, in dollars.

import { HOUR_MS, USAGE_DAYS } from './usage.ts';

/** One hour (`hour`: its start, epoch ms) of turns of one folder on one agent and model; `tokens` and `costUsd` only when the agent told them. */
export interface AgentBucket { hour: number; provider: string; model: string; project: string; turns: number; tokens?: number; costUsd?: number }

/** A turn that ended on an agent: `costUsd` and `tokens` are what the agent reported for it, absent when it said nothing. */
export interface AgentTurn { at: number; provider: string; model: string; project: string; tokens?: number; costUsd?: number }

const keyOf = (bucket: Pick<AgentBucket, 'hour' | 'provider' | 'model' | 'project'>) => `${bucket.hour}|${bucket.provider}|${bucket.model}|${bucket.project}`;

/** The buckets with `turn` added to its hour's (a new list: the old one is left as it was). */
export function addAgentTurn(buckets: readonly AgentBucket[], turn: AgentTurn): AgentBucket[] {
  const hour = Math.floor(turn.at / HOUR_MS) * HOUR_MS;
  const key = keyOf({ hour, provider: turn.provider, model: turn.model, project: turn.project });
  const found = buckets.find((bucket) => keyOf(bucket) === key);
  const add = (bucket: AgentBucket): AgentBucket => ({
    ...bucket, turns: bucket.turns + 1,
    ...(turn.tokens ? { tokens: (bucket.tokens ?? 0) + turn.tokens } : {}), ...(turn.costUsd ? { costUsd: (bucket.costUsd ?? 0) + turn.costUsd } : {}),
  });
  if (found) return buckets.map((bucket) => (bucket === found ? add(bucket) : bucket));
  return [...buckets, add({ hour, provider: turn.provider, model: turn.model, project: turn.project, turns: 0 })];
}

/** The buckets of the last `USAGE_DAYS` days, as the report shows. */
export const keepRecent = (buckets: readonly AgentBucket[], now: number): AgentBucket[] => buckets.filter((bucket) => bucket.hour > now - (USAGE_DAYS + 1) * 24 * HOUR_MS);

/** One line of the report's block: an agent and model over the period. */
export interface AgentRow { provider: string; model: string; turns: number; tokens?: number; costUsd?: number }

/** The buckets that pass `inPeriod`, added up per agent and model, the busiest first. */
export function agentRows(buckets: readonly AgentBucket[], inPeriod: (hour: number) => boolean): AgentRow[] {
  const rows = new Map<string, AgentRow>();
  for (const bucket of buckets) {
    if (!inPeriod(bucket.hour)) continue;
    const key = `${bucket.provider}|${bucket.model}`;
    const row = rows.get(key) ?? { provider: bucket.provider, model: bucket.model, turns: 0 };
    rows.set(key, {
      ...row, turns: row.turns + bucket.turns,
      ...(bucket.tokens ? { tokens: (row.tokens ?? 0) + bucket.tokens } : row.tokens ? { tokens: row.tokens } : {}),
      ...(bucket.costUsd ? { costUsd: (row.costUsd ?? 0) + bucket.costUsd } : row.costUsd ? { costUsd: row.costUsd } : {}),
    });
  }
  return [...rows.values()].sort((a, b) => b.turns - a.turns || a.provider.localeCompare(b.provider) || a.model.localeCompare(b.model));
}
