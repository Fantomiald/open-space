import type { CSSProperties } from 'react';
import { toolMarkLook } from '../lib/tool-mark.ts';
import { McpIcon, TerminalIcon } from './Icons.tsx';

export function ToolLogo({ logo, local, size }: { logo: string | null; local?: boolean; size?: 'large' }) {
  return (
    <span className="cp-tool-logo" data-size={size} aria-hidden="true">
      {logo ? <ToolMark id={logo} /> : local ? <TerminalIcon /> : <McpIcon />}
    </span>
  );
}

export function ToolMark({ id, small }: { id: string; small?: boolean }) {
  const { image, oneColor, wide } = toolMarkLook(id, small);
  return <span className="cp-tool-mark" data-mono={oneColor || undefined} data-wide={wide || undefined} style={{ '--mark': image } as CSSProperties} />;
}
