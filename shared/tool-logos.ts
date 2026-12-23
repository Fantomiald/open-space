// The logos of the tools: those Open Space ships (public/tools), recognised without asking any service, and the pictures the
// user gives their own servers (Preferences.toolLogos). A logo is written as the name of a file of public/tools or as a picture.

/** The shipped logos, each with its mention's tint; null for a logo without a colour of its own. */
export const TOOL_LOGOS: Readonly<Record<string, string | null>> = {
  airtable: '#fcb400', atlassian: '#5b9bff', cloudflare: '#f6a04d', figma: '#ff8a65', github: null, gitlab: '#fc7a3c', linear: '#7c86f0',
  notion: 'var(--color-text-muted)', posthog: '#f9bd2b', sentry: '#b07cf5', stripe: '#8f89ff', supabase: '#3ecf8e', vercel: null,
  algolia: '#003dff', amplitude: '#377fc1', appium: '#ee376d', asana: '#f06a6a', bitbucket: '#0052cc',
  brave: '#fb542b', circleci: null, clickup: '#7b68ee', datadog: null, discord: '#5865f2',
  docker: '#6172ff', elasticsearch: null, expo: null, firebase: '#dd2c00', gmail: '#ea4335',
  googleanalytics: '#e37400', googlecalendar: '#4285f4', googlechrome: '#4285f4', googledrive: '#4285f4', googletagmanager: '#246fdb',
  grafana: '#f46800', growthbook: '#029dd1', hubspot: '#ff7a59', huggingface: '#ffd21e', intercom: '#6afdef',
  jenkins: '#d24939', kubernetes: '#326ce5', miro: null, mixpanel: '#7856ff', mongodb: '#47a248',
  mysql: '#4479a1', n8n: '#ff91ac', neon: '#34d59a', netlify: null, obsidian: '#7c3aed',
  paypal: null, perplexity: '#1fb8cd', playwright: '#2ead33', postgresql: '#4169e1', prisma: null,
  puppeteer: '#40b5a4', railway: null, redis: '#ff4438', resend: null, revenuecat: '#f2545b',
  sanity: null, scrapegraph: '#a87ff8', shopify: '#7ab55c', slack: '#e01e5a', snowflake: '#29b5e8',
  sonarqube: '#499cd2', telegram: '#26a5e4', todoist: '#e44332', trello: '#0052cc', webflow: '#146ef5',
  wordpress: '#21759b', zapier: '#ff4f00',
};

const OTHER_NAMES: Readonly<Record<string, string>> = { jira: 'atlassian', confluence: 'atlassian', sonar: 'sonarqube', sonarcloud: 'sonarqube', postgres: 'postgresql', mongo: 'mongodb', gtm: 'googletagmanager' };

const logoNamed = (word: string): string | null => {
  const name = Object.hasOwn(OTHER_NAMES, word) ? OTHER_NAMES[word] : word;
  return Object.hasOwn(TOOL_LOGOS, name) ? name : null;
};

function siteOf(url: string): string {
  try { return new URL(url).hostname.toLowerCase().split('.').at(-2) ?? ''; } catch { return ''; }
}

/** The shipped logo of a server the user added, by its address's site, else by its name ("revenuecat", "my-growthbook-mcp"). */
export function knownLogo(name: string, url?: string): string | null {
  const words = name.toLowerCase().split(/[^a-z0-9]+/);
  return [url ? siteOf(url) : '', words.join(''), ...words].reduce<string | null>((found, word) => found ?? logoNamed(word), null);
}

/** The pictures the user chose, by server name. */
export type ToolLogos = Record<string, string>;
export const LOGO_SIDE = 96;
const MAX_PICTURE = 60_000;
/** Written as is in the page's markup: nothing but base64 gets through. */
export const isLogoPicture = (value: unknown): value is string => typeof value === 'string' && value.length <= MAX_PICTURE && /^data:image\/png;base64,[A-Za-z0-9+/]+={0,2}$/.test(value);

/** The logo a tool shows: its own in the catalogue, else the picture chosen for it, else the one recognised. */
export function logoOf({ name, tool, logo }: { name: string; tool: string | null; logo?: string }, chosen: ToolLogos | undefined): string | null {
  return tool ?? (chosen && Object.hasOwn(chosen, name) ? chosen[name] : undefined) ?? logo ?? null;
}
