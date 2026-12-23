import type { ModIcon } from '../../shared/mods.ts';
import { MOD_ICONS } from './Icons.tsx';
import { ToolMark } from './ToolLogo.tsx';

const LOGOS: Record<string, string> = { jira: 'atlassian', linear: 'linear', sentry: 'sentry' };

export function ModLogo({ official, icon }: { official: string | null; icon: ModIcon }) {
  const Icon = MOD_ICONS[icon];
  return <span className="cp-tool-logo" aria-hidden="true">{official && Object.hasOwn(LOGOS, official) ? <ToolMark id={LOGOS[official]} /> : <Icon />}</span>;
}
