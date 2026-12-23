const ONE_COLOR = new Set(['github', 'sentry', 'vercel', 'linear', 'file', 'folder', 'server']);
const WIDE = new Set(['stripe', 'cloudflare', 'posthog']);
const REDRAWN_SMALL = new Set(['stripe']);
const TINTS: Readonly<Record<string, string>> = {
  linear: '#7c86f0', sentry: '#b07cf5', stripe: '#8f89ff', cloudflare: '#f6a04d', posthog: '#f9bd2b', atlassian: '#5b9bff',
  figma: '#ff8a65', gitlab: '#fc7a3c', supabase: '#3ecf8e', airtable: '#fcb400',
};
const NO_TINT = 'var(--color-text-muted)';

export interface ToolMarkLook { image: string; oneColor: boolean; wide: boolean }

export function toolMarkLook(id: string, small = false): ToolMarkLook {
  const redrawn = small && REDRAWN_SMALL.has(id);
  return { image: `url("/tools/${id}${redrawn ? '-small' : ''}.svg")`, oneColor: ONE_COLOR.has(id), wide: WIDE.has(id) && !small };
}

export const toolTint = (id: string): string => TINTS[id] ?? NO_TINT;

export function toolMarkHtml(id: string): string {
  const { image, oneColor } = toolMarkLook(id, true);
  return `<span class="cp-tool-mark"${oneColor ? ' data-mono="true"' : ''} style='--mark: ${image}'></span>`;
}
