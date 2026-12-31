import type { CSSProperties } from 'react';
import type { ModIcon, ModInfo } from '../../shared/mods.ts';
import { toolMarkLook } from '../lib/tool-mark.ts';
import { MOD_ICONS } from './Icons.tsx';
import { ToolMark } from './ToolLogo.tsx';

const LOGOS: Record<string, string> = { jira: 'atlassian', linear: 'linear', sentry: 'sentry', github: 'github', gitlab: 'gitlab' };
const logoOf = (official: string | null | undefined) => (official && Object.hasOwn(LOGOS, official) ? LOGOS[official] : null);

export const hasLogo = (mod: Pick<ModInfo, 'catalog'>) => logoOf(mod.catalog?.id) !== null;

export function ModLogo({ official, icon, chosen, size }: { official: string | null; icon: ModIcon; chosen: string | null; size?: 'small' }) {
  const Icon = MOD_ICONS[icon], logo = logoOf(official) ?? chosen;
  return <span className="cp-tool-logo" data-size={size} aria-hidden="true">{logo ? <ToolMark id={logo} /> : <Icon />}</span>;
}

export function ModMark({ mod }: { mod: Pick<ModInfo, 'catalog' | 'icon' | 'logo'> }) {
  const Icon = MOD_ICONS[mod.icon], logo = logoOf(mod.catalog?.id) ?? mod.logo;
  if (!logo) return <Icon />;
  const { image, oneColor } = toolMarkLook(logo, true);
  return <span className="cp-icon cp-tool-mark" data-mono={oneColor || undefined} style={{ '--mark': image } as CSSProperties} aria-hidden="true" />;
}
