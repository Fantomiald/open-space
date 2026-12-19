import type { ReactNode } from 'react';
import { type MarkKind, markHue, markKind } from '../state/agent-mark.ts';
import {
  ActivityIcon, AgentIcon, ChartIcon, CodeIcon, CostIcon, DeployIcon, LanguageIcon, LeadIcon, LegalIcon, MergeIcon, PaletteIcon, PencilIcon, PhoneIcon, PlanIcon, PreviewIcon, PersonIcon, SearchIcon, TestIcon, TrendIcon,
} from './Icons.tsx';

const ICONS: Record<MarkKind, () => ReactNode> = {
  lead: LeadIcon, code: CodeIcon, design: PaletteIcon, test: TestIcon, review: PreviewIcon, deploy: DeployIcon, merge: MergeIcon, health: ActivityIcon,
  write: PencilIcon, data: ChartIcon, store: PhoneIcon, research: SearchIcon, translate: LanguageIcon, money: CostIcon, legal: LegalIcon, plan: PlanIcon, grow: TrendIcon, agent: AgentIcon,
};

export type MarkSize = 'xs' | 'sm' | 'md' | 'lg' | 'xl';

export function AgentMark({ name, about = [], size = 'md', title }: { name: string; about?: readonly (string | undefined)[]; size?: MarkSize; title?: string }) {
  const Icon = ICONS[markKind(name, ...about)];
  return <span className="cp-agent-mark" data-hue={markHue(name)} data-size={size} title={title} aria-hidden={title ? undefined : true}><Icon /></span>;
}

export function PersonMark({ name, size = 'md' }: { name: string; size?: MarkSize }) {
  return <span className="cp-agent-mark" data-hue={markHue(name)} data-size={size} aria-hidden="true"><PersonIcon /></span>;
}
