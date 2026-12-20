import type { Agent, LibraryAgent } from '../../shared/agents.ts';

export const agentOf = (agents: readonly LibraryAgent[], id: string | undefined) => (id ? agents.find((agent) => agent.id === id) : undefined);

export const newAgentId = (random: () => number = Math.random) => Array.from({ length: 12 }, () => Math.floor(random() * 16).toString(16)).join('');

export function freeAgentName(agents: readonly Pick<Agent, 'name'>[], wanted: string): string {
  const used = new Set(agents.map((agent) => agent.name.toLowerCase()));
  if (!used.has(wanted.toLowerCase())) return wanted;
  let count = 2;
  while (used.has(`${wanted} ${count}`.toLowerCase())) count++;
  return `${wanted} ${count}`;
}

export const blankAgent = (name: string, random: () => number = Math.random): Agent =>
  ({ id: newAgentId(random), name, role: '', prompt: '', model: '', effort: '', skills: [] });

export const copyOfAgent = ({ preset: _preset, modified: _modified, ...agent }: LibraryAgent, agents: readonly LibraryAgent[], random: () => number = Math.random): Agent =>
  ({ ...agent, id: newAgentId(random), name: freeAgentName(agents, agent.name), skills: [...agent.skills] });

export const ownAgent = ({ preset: _preset, modified: _modified, ...agent }: LibraryAgent): Agent => agent;
