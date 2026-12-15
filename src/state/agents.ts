import { type Agent, type LibraryAgent, monsterLook, seeded } from '../../shared/agents.ts';
import type { Look } from '../../shared/look.ts';
import { MONSTER_SKINS } from '../design/people-palette.ts';

export const agentOf = (agents: readonly LibraryAgent[], id: string | undefined) => (id ? agents.find((agent) => agent.id === id) : undefined);

export const agentLook = (agents: readonly LibraryAgent[], id: string | undefined): Look | undefined => agentOf(agents, id)?.look;

export const strangerMonster = (key: string): Look => monsterLook(seeded(key));

export function variedLook(look: Look, copy = 0): Look {
  if (copy <= 0) return look;
  const at = (MONSTER_SKINS as readonly string[]).indexOf(look.skin);
  return { ...look, skin: MONSTER_SKINS[(Math.max(at, 0) + copy) % MONSTER_SKINS.length] };
}

export const newAgentId = (random: () => number = Math.random) => Array.from({ length: 12 }, () => Math.floor(random() * 16).toString(16)).join('');

export function freeAgentName(agents: readonly Pick<Agent, 'name'>[], wanted: string): string {
  const used = new Set(agents.map((agent) => agent.name.toLowerCase()));
  if (!used.has(wanted.toLowerCase())) return wanted;
  let count = 2;
  while (used.has(`${wanted} ${count}`.toLowerCase())) count++;
  return `${wanted} ${count}`;
}

export const blankAgent = (name: string, random: () => number = Math.random): Agent =>
  ({ id: newAgentId(random), name, role: '', prompt: '', model: '', effort: '', skills: [], look: monsterLook(random) });

export const copyOfAgent = ({ preset: _preset, modified: _modified, ...agent }: LibraryAgent, agents: readonly LibraryAgent[], random: () => number = Math.random): Agent =>
  ({ ...agent, id: newAgentId(random), name: freeAgentName(agents, agent.name), skills: [...agent.skills] });

export const ownAgent = ({ preset: _preset, modified: _modified, ...agent }: LibraryAgent): Agent => agent;
