import type { ReactNode } from 'react';
import { lightDots } from '../state/agent-light.ts';
import { type MarkKind, markHue, markKind, markSide } from '../state/agent-mark.ts';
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
  const small = size === 'xs' || size === 'sm';
  return (
    <span className="cp-agent-mark" data-light={script ? undefined : markHue(name)} data-size={size} title={title} aria-hidden={title ? undefined : true}>
      {script ? <TerminalIcon /> : (
        <svg className="cp-agent-mark__light" viewBox="0 0 100 100" aria-hidden="true">
          {lightDots(markKind(name, ...about), markSide(name), small).map(({ d, level }) => <path key={level} d={d} data-level={level} />)}
        </svg>
      )}
    </span>
  );
}
