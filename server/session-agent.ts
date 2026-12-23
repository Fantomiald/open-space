// Which agent, model and permission mode a session started through the MCP (create_session) really gets, and what to tell
// the caller when it is not what it asked: an agent that cannot start is refused, a model it does not offer falls back
// on its default with a note.
import type { AccountInfo, Effort, PermissionMode, SessionInfo, WorkerModel } from '../shared/protocol.ts';
import type { WorkerCli } from '../shared/providers.ts';
import { st } from './i18n/index.ts';
import { isModelName } from './workers/registry.ts';

/** An agent a session may run on besides Claude; `refusal`: why it cannot start one now, null when it can. */
/** `efforts`: Claude Code's efforts its own effort option takes, as it last said (none: unknown, or it has no such option) */
export interface SessionAgent { cli: WorkerCli; name: string; refusal: string | null; models: readonly WorkerModel[]; model: string; efforts?: readonly Effort[] }

/** The most models of one agent a tool's answer lists: OpenCode may offer hundreds. */
const MODELS_LISTED = 30;
const CLAUDE_ALIAS = /^(?:default|best|opusplan|opus|sonnet|haiku|fable)(?:\[1m\])?$/i;

const same = (one: string, other: string) => one.trim().toLowerCase() === other.trim().toLowerCase();

/** The agent a tool names by its id or its name; null for Claude. */
export function findSessionAgent(agents: readonly SessionAgent[], query: string): SessionAgent | null | { error: string } {
  if (same(query, 'claude') || same(query, 'claude code')) return null;
  const byId = agents.find((agent) => same(agent.cli, query));
  const named = byId ? [byId] : agents.filter((agent) => same(agent.name, query));
  if (named.length === 1) return named[0]!;
  return { error: st.triggers.mcp.unknownAgent(query, readyAgents(agents)) };
}

export const readyAgents = (agents: readonly SessionAgent[]): string[] => ['claude', ...agents.filter((agent) => !agent.refusal).map((agent) => agent.cli)];

export interface ModelPick { model?: string; note?: string }

export function listedModels(models: readonly WorkerModel[]): string[] {
  return models.slice(0, MODELS_LISTED).map((model) => model.id);
}

/** The model asked of an agent: by its id or name, its default when it does not offer it; kept as asked while its list is unknown. */
export function agentModelPick(agent: SessionAgent, asked: string): ModelPick {
  if (!asked) return {};
  const found = agent.models.find((model) => same(model.id, asked)) ?? agent.models.find((model) => same(model.name, asked));
  if (found) return { model: found.id };
  if (agent.models.length || !isModelName(asked)) return { note: st.triggers.mcp.agentModelFallback(agent.name, asked, agent.model, listedModels(agent.models)) };
  return { model: asked, note: st.triggers.mcp.agentModelUnchecked(agent.name, asked) };
}

/** The model asked of Claude Code: an alias, one it lists or a Claude model's name; else the default. An API account's service has its own names, kept as asked. */
export function claudeModelPick(asked: string, known: readonly string[], account: AccountInfo | undefined): ModelPick {
  if (!asked) return {};
  const found = [...known, ...Object.values(account?.api?.models ?? {})].find((model) => model && same(model, asked));
  if (found) return { model: found };
  if (CLAUDE_ALIAS.test(asked) || /claude/i.test(asked)) return { model: asked };
  if (account?.api) return { model: asked, note: st.triggers.mcp.agentModelUnchecked(account.name || account.api.provider, asked) };
  return { note: st.triggers.mcp.claudeModelFallback(asked, [...known]) };
}

/** Whether a session comes from an automaton's run or a pipeline, itself or through the sessions they started. */
export const fromAutomation = (session: Pick<SessionInfo, 'trigger' | 'team' | 'fromRun'> | undefined): boolean => !!session && (!!session.trigger || !!session.team || !!session.fromRun);

export const modeNote = (asked: string, given: PermissionMode): string | null => (asked && asked !== given ? st.triggers.mcp.modeLowered(asked, given) : null);
