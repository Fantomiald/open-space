import type { ReactNode } from 'react';
import { type MarkKind, markHue, markKind } from '../state/agent-mark.ts';
import {
  ActivityIcon, AgentIcon, ChartIcon, CodeIcon, CostIcon, DeployIcon, LanguageIcon, LeadIcon, LegalIcon, MergeIcon, PaletteIcon, PencilIcon, PhoneIcon, PlanIcon, PreviewIcon, SearchIcon, TerminalIcon, TestIcon, TrendIcon,
} from './Icons.tsx';

const ICONS: Record<MarkKind, () => ReactNode> = {
  lead: LeadIcon, code: CodeIcon, design: PaletteIcon, test: TestIcon, review: PreviewIcon, deploy: DeployIcon, merge: MergeIcon, health: ActivityIcon,
  write: PencilIcon, data: ChartIcon, store: PhoneIcon, research: SearchIcon, translate: LanguageIcon, money: CostIcon, legal: LegalIcon, plan: PlanIcon, grow: TrendIcon, agent: AgentIcon,
};

export function markIcon(name: string) {
  const kind = markKind(name);
  return kind === 'agent' ? undefined : ICONS[kind];
}

export type MarkSize = 'xs' | 'sm' | 'md' | 'lg';

/** `script`: a script step's mark, the terminal whatever its name says. */
export function AgentMark({ name, about = [], size = 'md', title, script = false }: { name: string; about?: readonly (string | undefined)[]; size?: MarkSize; title?: string; script?: boolean }) {
  const Icon = script ? TerminalIcon : ICONS[markKind(name, ...about)];
  return <span className="cp-agent-mark" data-hue={markHue(name)} data-size={size} title={title} aria-hidden={title ? undefined : true}><Icon /></span>;
}
