// The logos of the tools: those Snowkite ships (public/tools), recognised without asking any service, and the pictures the
// user gives the servers it does not recognise (Preferences.toolLogos). A logo is written as the name of a file of public/tools or as a picture.

/** The shipped logos, each with its mention's tint; null for a logo without a colour of its own. */
export const TOOL_LOGOS: Readonly<Record<string, string | null>> = {
  airtable: '#fcb400', atlassian: '#5b9bff', cloudflare: '#f6a04d', figma: '#ff8a65', github: null, gitlab: '#fc7a3c', linear: '#7c86f0',
  notion: 'var(--color-text-muted)', posthog: '#f9bd2b', sentry: '#8f6bff', stripe: '#8f89ff', supabase: '#3ecf8e', vercel: null,
  algolia: '#003dff', amplitude: '#377fc1', appium: '#ee376d', asana: '#f06a6a', bitbucket: '#0052cc',
  brave: '#fb542b', circleci: null, clickup: '#7b68ee', datadog: '#8a4fd0', discord: '#5865f2',
  docker: '#6172ff', elasticsearch: '#0077cc', expo: null, firebase: '#dd2c00', gmail: '#ea4335',
  googleanalytics: '#e37400', googlecalendar: '#4285f4', googlechrome: '#4285f4', googledrive: '#4285f4', googletagmanager: '#246fdb',
  grafana: '#f46800', growthbook: '#029dd1', hubspot: '#ff7a59', huggingface: '#ffd21e', intercom: '#6afdef',
  jenkins: '#d24939', kubernetes: '#326ce5', miro: null, mixpanel: '#7856ff', mongodb: '#47a248',
  mysql: '#4479a1', n8n: '#ff91ac', neon: '#34d59a', netlify: '#02807d', obsidian: '#7c3aed',
  paypal: '#0070e0', perplexity: '#1fb8cd', playwright: '#2ead33', postgresql: '#4169e1', prisma: null,
  puppeteer: '#40b5a4', railway: null, redis: '#ff4438', resend: null, revenuecat: '#f2545b',
  sanity: '#f03e2f', scrapegraph: '#a87ff8', shopify: '#7ab55c', slack: '#e01e5a', snowflake: '#29b5e8',
  sonarqube: '#499cd2', telegram: '#26a5e4', todoist: '#e44332', trello: '#0052cc', webflow: '#146ef5',
  wordpress: '#21759b', zapier: '#ff4f00',
  '1password': '#145fe4', admob: '#ea4335', adyen: '#0abf53', ahrefs: '#ff8800', airbnb: '#ff5a5f', android: '#3ddc84', anthropic: null,
  apify: '#f86606', apollographql: null, apple: null, appstore: '#0d96f6', argo: '#ef7b4d', arxiv: '#b31b1b', astro: '#bc52ee',
  attio: null, auth0: '#eb5424', aws: null, axiom: null, azure: '#0078d4', betterstack: null, bigquery: '#669df6',
  blender: '#e87d0d', bluesky: '#1185fe', box: '#0061d5', brevo: '#0b996e', browserbase: '#ff4500', browserstack: '#6db64c', bugsnag: '#4949e4',
  buildkite: '#14cc80', cal: null, calendly: '#006bff', canva: '#00c4cc', chroma: '#ff6446', chromatic: '#fc521f', claude: '#d97757',
  clerk: '#6c47ff', clickhouse: '#ffcc01', cockroachdb: '#6933ff', coda: '#f46a54', codecov: '#f01f7a', cohere: '#ff7759', coinbase: '#0052ff',
  contentful: '#2478cc', context7: null, convex: '#ee342f', crowdin: null, cypress: '#69d3a7', databricks: '#ff3621', dbt: '#ff694b',
  deepl: '#1a73b8', deepseek: '#5786fe', digitalocean: '#0080ff', directus: '#6644ff', docusign: '#ffcc22', dropbox: '#0061ff', drupal: '#0678be',
  duckdb: null, duckduckgo: '#de5833', dynatrace: '#1496ff', elevenlabs: null, exa: '#1f40ed', excalidraw: '#6965db', facebook: '#0866ff',
  fal: '#ec0648', firecrawl: '#ff4d00', flutter: '#0468d7', fly: '#8650e8', forgejo: '#fb923c', framer: '#0055ff', gemini: '#8e75b2',
  ghost: null, git: '#f03c2e', gitbook: null, gitea: '#609926', godot: '#478cbf', google: '#4285f4', googleads: '#4285f4',
  googlecloud: '#4285f4', googledocs: '#4285f4', googlemaps: '#4285f4', googlemeet: '#00897b', googleplay: '#01875f', googlesearchconsole: '#458cf5', googlesheets: '#34a853',
  googleslides: '#fbbc04', googletasks: '#2684fc', gumroad: '#ff90e8', hasura: '#1eb4d4', heroku: '#8567ab', homeassistant: '#18bcf2', ifttt: null,
  insomnia: '#7a45e0', instagram: '#ff0069', jetbrains: null, jfrog: '#40be46', jina: '#009191', kafka: null, keycloak: '#0e86c8',
  langchain: '#7fc8ff', laravel: '#ff2d20', launchdarkly: null, lemonsqueezy: '#ffc233', linkedin: '#0a66c2', looker: '#4285f4', loom: '#625df5',
  mailchimp: null, mailgun: '#f06b66', make: '#9440ea', mapbox: null, mariadb: '#1a7f9c', meta: '#0467df', metabase: '#509ee3',
  microsoft: '#5e5e5e', milvus: '#00a1ea', mintlify: '#18e299', mistral: '#fa520f', monday: '#ffcc00', neo4j: '#4581c3', newrelic: '#1ce783',
  nextjs: null, npm: '#cb3837', okta: '#007dc1', ollama: null, onedrive: '#0078d4', openai: null, openrouter: '#94a3b8',
  openstreetmap: '#7ebc6f', opentelemetry: '#5570d6', optimizely: '#ff8110', outlook: '#0078d4', paddle: null, pagerduty: '#06ac38', payload: null,
  pinecone: null, planetscale: null, plausible: '#5850ec', postman: '#ff6c37', powerbi: '#f2c811', prestashop: '#df0067', prometheus: '#e6522c',
  pulumi: '#8a3391', python: '#3776ab', qdrant: '#dc244c', quickbooks: '#2ca01c', rabbitmq: '#ff6600', raycast: '#ff6363', readthedocs: null,
  reddit: '#ff4500', render: null, replicate: null, rollbar: '#3569f3', salesforce: '#00a1e0', segment: '#4fb58b', selenium: '#43b02a',
  semrush: '#ff642d', sendgrid: '#3f72ab', shadcn: null, sharepoint: '#0078d4', similarweb: '#195afe', sketch: '#f7b500', smithery: '#ea580c',
  snyk: '#716fb0', sourcegraph: '#f34e3f', splunk: null, spotify: '#1ed760', sqlite: '#0f80cc', square: null, squarespace: null,
  storybook: '#ff4785', strapi: '#4945ff', strava: '#fc4c02', surveymonkey: '#00bf6f', svelte: '#ff3e00', swagger: '#85ea2d', swift: '#f05138',
  tableau: '#e97627', tailwindcss: '#06b6d4', tavily: '#468bff', teams: '#6264a7', terraform: '#844fba', threads: null, tiktok: null,
  turso: '#1b9a80', twilio: '#f22f46', twitch: '#9146ff', typeform: null, unity: null, unrealengine: null, upstash: '#00e9a3',
  vault: null, weaviate: '#9dc03b', whatsapp: '#25d366', wikipedia: null, wise: '#9fe870', wix: '#0c6efc', woocommerce: '#96588a',
  workos: '#6363f1', x: null, xcode: '#147efb', xero: '#13b5ea', youtube: '#ff0000', zendesk: '#17807a', zoom: '#0b5cff',
};

const OTHER_NAMES: Readonly<Record<string, string>> = {
  jira: 'atlassian', confluence: 'atlassian', sonar: 'sonarqube', sonarcloud: 'sonarqube', postgres: 'postgresql', mongo: 'mongodb', gtm: 'googletagmanager',
  ga4: 'googleanalytics', gsc: 'googlesearchconsole', searchconsole: 'googlesearchconsole', gcp: 'googlecloud', gcloud: 'googlecloud', googlebigquery: 'bigquery',
  gdrive: 'googledrive', gcal: 'googlecalendar', gsheets: 'googlesheets', gdocs: 'googledocs', chrome: 'googlechrome', chromedevtools: 'googlechrome', k8s: 'kubernetes', elastic: 'elasticsearch',
  metaads: 'meta', microsoftazure: 'azure', githubcopilot: 'github', hf: 'huggingface', scrapegraphai: 'scrapegraph', cockroachlabs: 'cockroachdb',
  tailwind: 'tailwindcss', next: 'nextjs', apollo: 'apollographql', onepassword: '1password', asc: 'appstore', appstoreconnect: 'appstore', twitter: 'x',
};

/** Everyday words too: they name a tool only as a server's whole name, or as its site. */
const COMMON_WORDS = new Set([
  'android', 'apple', 'argo', 'asc', 'box', 'cal', 'chroma', 'chrome', 'claude', 'coda', 'convex', 'elastic', 'fal', 'fly', 'ghost', 'git', 'google', 'loom', 'make', 'meta', 'microsoft', 'monday',
  'next', 'npm', 'outlook', 'paddle', 'payload', 'python', 'render', 'segment', 'sketch', 'square', 'swift', 'teams', 'threads', 'unity', 'vault', 'wise', 'x', 'zoom',
]);
const FILLER = new Set(['mcp', 'server', 'official', 'remote']);
/** Where anyone puts a server of their own: the address then says nothing of the tool. */
const HOSTING = /\.(vercel\.app|netlify\.app|railway\.app|github\.io|gitlab\.io|fly\.dev|supabase\.co|amazonaws\.com|azurewebsites\.net|mintlify\.app|hf\.space)$/;

const logoNamed = (word: string): string | null => {
  const name = Object.hasOwn(OTHER_NAMES, word) ? OTHER_NAMES[word] : word;
  return Object.hasOwn(TOOL_LOGOS, name) ? name : null;
};

function siteOf(url: string): string {
  try {
    const host = new URL(url).hostname.toLowerCase();
    return HOSTING.test(host) ? '' : host.split('.').at(-2) ?? '';
  } catch { return ''; }
}

/** The shipped logo of a server the user added, by its address's site, else by its name ("revenuecat", "my-growthbook-mcp", "work-google-drive"). */
export function knownLogo(name: string, url?: string): string | null {
  const words = name.toLowerCase().split(/[^a-z0-9]+/).filter((word) => word && !FILLER.has(word));
  const parts = [3, 2, 1].flatMap((size) => words.map((_, at) => words.slice(at, at + size)).filter((part) => part.length === size).map((part) => part.join('')));
  return [url ? siteOf(url) : '', words.join(''), ...parts.filter((part) => !COMMON_WORDS.has(part))].reduce<string | null>((found, word) => found ?? logoNamed(word), null);
}

/** The pictures the user chose, by server name. */
export type ToolLogos = Record<string, string>;
export const LOGO_SIDE = 96;
const MAX_PICTURE = 60_000;
/** Written as is in the page's markup: nothing but base64 gets through. */
export const isLogoPicture = (value: unknown): value is string => typeof value === 'string' && value.length <= MAX_PICTURE && /^data:image\/png;base64,[A-Za-z0-9+/]+={0,2}$/.test(value);

/** The logo a tool shows: its own in the catalogue, else the one recognised, else the picture chosen for it. */
export function logoOf({ name, tool, logo }: { name: string; tool: string | null; logo?: string }, chosen: ToolLogos | undefined): string | null {
  return tool ?? logo ?? (chosen && Object.hasOwn(chosen, name) ? chosen[name] : null);
}
