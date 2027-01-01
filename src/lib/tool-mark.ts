import { isLogoPicture, TOOL_LOGOS } from '../../shared/tool-logos.ts';

/** Of one shape, drawn in the tint of their brand: their file is black, or too dark to be seen on a dark ground. */
export const PAINTED = ['sentry', 'linear', 'datadog', 'elasticsearch', 'netlify', 'paypal', 'sanity', 'flutter', 'fly', 'googleplay', 'heroku', 'insomnia', 'make', 'mariadb', 'opentelemetry', 'similarweb', 'snyk', 'sourcegraph', 'sqlite', 'turso', 'deepl', 'directus', 'jina', 'keycloak', 'zendesk'];
/** Drawn through a mask: in that tint, or in the colour of the text for a brand that is black and white. */
const ONE_COLOR = new Set([...PAINTED, 'file', 'folder', 'server', ...Object.keys(TOOL_LOGOS).filter((id) => TOOL_LOGOS[id] === null)]);
const WIDE = new Set(['stripe', 'cloudflare', 'posthog', 'adyen', 'aws', 'cal', 'ifttt', 'splunk', 'zoom']);
const REDRAWN_SMALL = new Set(['stripe']);
const NO_TINT = 'var(--color-text-muted)';

export interface ToolMarkLook { image: string; oneColor: boolean; wide: boolean }

export function toolMarkLook(logo: string, small = false): ToolMarkLook {
  if (isLogoPicture(logo)) return { image: `url("${logo}")`, oneColor: false, wide: false };
  const redrawn = small && REDRAWN_SMALL.has(logo);
  return { image: `url("/tools/${logo}${redrawn ? '-small' : ''}.svg")`, oneColor: ONE_COLOR.has(logo), wide: WIDE.has(logo) && !small };
}

/** What draws a logo: its picture, and its tint when it is painted. */
export function toolMarkStyle(logo: string, image: string): Record<string, string> {
  return { '--mark': image, ...(PAINTED.includes(logo) ? { '--mark-ink': toolTint(logo) } : {}) };
}

export const toolTint = (logo: string): string => (Object.hasOwn(TOOL_LOGOS, logo) ? TOOL_LOGOS[logo] : null) ?? NO_TINT;

export function toolMarkHtml(logo: string): string {
  const { image, oneColor } = toolMarkLook(logo, true);
  const style = Object.entries(toolMarkStyle(logo, image)).map(([name, value]) => `${name}: ${value}`).join('; ');
  return `<span class="cp-tool-mark"${oneColor ? ' data-mono="true"' : ''} style='${style}'></span>`;
}
