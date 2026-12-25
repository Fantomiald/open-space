import { isLogoPicture, TOOL_LOGOS } from '../../shared/tool-logos.ts';

const ONE_COLOR = new Set(['sentry', 'linear', 'file', 'folder', 'server', ...Object.keys(TOOL_LOGOS).filter((id) => TOOL_LOGOS[id] === null)]);
const WIDE = new Set(['stripe', 'cloudflare', 'posthog', 'adyen', 'aws', 'cal', 'ifttt', 'splunk', 'zoom']);
const REDRAWN_SMALL = new Set(['stripe']);
const NO_TINT = 'var(--color-text-muted)';

export interface ToolMarkLook { image: string; oneColor: boolean; wide: boolean }

export function toolMarkLook(logo: string, small = false): ToolMarkLook {
  if (isLogoPicture(logo)) return { image: `url("${logo}")`, oneColor: false, wide: false };
  const redrawn = small && REDRAWN_SMALL.has(logo);
  return { image: `url("/tools/${logo}${redrawn ? '-small' : ''}.svg")`, oneColor: ONE_COLOR.has(logo), wide: WIDE.has(logo) && !small };
}

export const toolTint = (logo: string): string => (Object.hasOwn(TOOL_LOGOS, logo) ? TOOL_LOGOS[logo] : null) ?? NO_TINT;

export function toolMarkHtml(logo: string): string {
  const { image, oneColor } = toolMarkLook(logo, true);
  return `<span class="cp-tool-mark"${oneColor ? ' data-mono="true"' : ''} style='--mark: ${image}'></span>`;
}
