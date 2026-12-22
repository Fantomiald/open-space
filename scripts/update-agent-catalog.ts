// Rewrites the list of ACP agents Atrium ships (shared/agent-catalog-data.ts) and their logos (public/agents) from the
// ACP registry: `node scripts/update-agent-catalog.ts`, by hand before a release. The app itself never fetches it.
import { mkdirSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import type { CatalogAgent } from '../shared/agent-catalog.ts';
import { parseCustomCommand } from '../shared/custom-command.ts';

const REGISTRY = 'https://cdn.agentclientprotocol.com/registry/v1/latest/registry.json';
const root = (path: string) => fileURLToPath(new URL(`../${path}`, import.meta.url));

/** Agents Atrium already runs its own way, under their name (shared/providers.ts). */
const BUILT_IN = new Set(['claude-acp', 'codex-acp', 'antigravity-acp', 'kimi', 'kimi-code', 'opencode', 'opencode-v2']);
/** The best-known ones come first, the others follow by name. */
const FIRST = ['cursor', 'github-copilot-cli', 'grok-build', 'goose', 'qwen-code', 'cline', 'factory-droid', 'kiro', 'mistral-vibe', 'amp-acp', 'gemini', 'auggie', 'kilo', 'pi-acp', 'junie', 'devin'];
/** Checked on each agent's own documentation, for those the registry only gives as an archive. */
const COMMANDS: Record<string, string> = { cursor: 'cursor-agent acp' };
const INSTALLS: Record<string, string> = {
  cursor: 'curl https://cursor.com/install -fsS | bash',
  goose: 'curl -fsSL https://github.com/block/goose/releases/download/stable/download_cli.sh | bash',
  kiro: 'curl -fsSL https://cli.kiro.dev/install | bash',
  'mistral-vibe': 'curl -LsSf https://mistral.ai/vibe/install.sh | bash',
  junie: 'curl -fsSL https://junie.jetbrains.com/install.sh | bash',
};
/** Names the registry writes otherwise than their maker. */
const NAMES: Record<string, string> = { goose: 'Goose', 'pi-acp': 'Pi', 'factory-droid': 'Droid' };
/** What an agent needs in its environment to speak ACP; the registry's other variables only pin its version or its model. */
const NEEDED_ENV = /ACP/;
/** Only an adapter: Pi itself is installed beside it. */
const PI_ADAPTER = 'pi-acp';
/** Speak ACP and are not in the registry. */
const EXTRA: CatalogAgent[] = [
  { id: 'hermes', name: 'Hermes Agent', command: 'hermes acp', site: 'https://hermes-agent.nousresearch.com', install: { unix: 'curl -fsSL https://hermes-agent.nousresearch.com/install.sh | bash' } },
  { id: 'command-code', name: 'Command Code', command: 'command-code acp', site: 'https://commandcode.ai', install: { unix: 'npm install -g command-code', windows: 'npm install -g command-code' } },
  { id: 'oh-my-pi', name: 'oh-my-pi', command: 'omp acp', site: 'https://omp.sh', install: { unix: 'curl -fsSL https://omp.sh/install | sh' } },
];

interface Launch { cmd?: string; package?: string; args?: string[]; env?: Record<string, string> }
interface Listed { id: string; name: string; icon?: string; website?: string; repository?: string; distribution: { npx?: Launch; uvx?: Launch; binary?: Record<string, Launch> } }

async function load(url: string): Promise<Response> {
  const response = await fetch(url, { signal: AbortSignal.timeout(20_000) });
  if (!response.ok) throw new Error(`${url}: ${response.status}`);
  return response;
}

/** The program an npm package puts on the PATH, as npx picks it. */
async function npmProgram(spec: string): Promise<{ name: string; program: string }> {
  const at = spec.lastIndexOf('@');
  const [name, version] = at > 0 ? [spec.slice(0, at), spec.slice(at + 1)] : [spec, 'latest'];
  const { bin } = await (await load(`https://registry.npmjs.org/${name.replace('/', '%2F')}/${version}`)).json() as { bin?: string | Record<string, string> };
  const plain = name.split('/').at(-1)!;
  const names = typeof bin === 'object' ? Object.keys(bin) : [plain];
  return { name, program: names.includes(plain) ? plain : names[0]! };
}

const line = (program: string, { args = [], env = {} }: Launch) =>
  [...Object.entries(env).filter(([name]) => NEEDED_ENV.test(name)).map(([name, value]) => `${name}=${value}`), program, ...args].join(' ');

async function entryOf(listed: Listed): Promise<CatalogAgent> {
  const { npx, uvx, binary } = listed.distribution;
  const base = { id: listed.id, name: NAMES[listed.id] ?? listed.name, site: listed.website ?? listed.repository ?? '' };
  if (npx?.package) {
    const { name, program } = await npmProgram(npx.package);
    const install = `npm install -g ${name}`;
    return { ...base, command: line(program, npx), install: PI_ADAPTER === listed.id ? { unix: `${install} @earendil-works/pi-coding-agent`, windows: `${install} @earendil-works/pi-coding-agent` } : { unix: install, windows: install } };
  }
  if (uvx?.package) {
    const name = uvx.package.split(/[=@]/)[0]!;
    const install = `uv tool install ${name}`;
    return { ...base, command: line(name, uvx), install: { unix: install, windows: install } };
  }
  const build = Object.values(binary ?? {})[0];
  if (!build?.cmd) throw new Error(`${listed.id}: no launch`);
  const program = build.cmd.split('/').at(-1)!.replace(/\.exe$/, '').replace(/-(?:darwin|linux|windows)-.*$/, '');
  return { ...base, command: COMMANDS[listed.id] ?? line(program, build), ...(INSTALLS[listed.id] ? { install: { unix: INSTALLS[listed.id]! } } : {}) };
}

/** A logo is drawn as a mask: only its shapes matter, and nothing in it may run or load. */
function checkedLogo(id: string, svg: string): string {
  if (!/<svg[\s>]/.test(svg) || /<script|<foreignObject|<image|\son\w+=|(?:href|url)\s*[=(]\s*["']?(?!#)/i.test(svg)) throw new Error(`${id}: logo refused`);
  return `${svg.trim()}\n`;
}

const { agents } = await (await load(REGISTRY)).json() as { agents: Listed[] };
const listed = agents.filter((agent) => !BUILT_IN.has(agent.id));
const entries = [...await Promise.all(listed.map(entryOf)), ...EXTRA];
for (const entry of entries) {
  if (!/^[a-z0-9][a-z0-9-]{0,40}$/.test(entry.id) || !entry.site.startsWith('https://') || !parseCustomCommand(entry.command).ok) throw new Error(`${entry.id}: entry refused`);
}
const rank = (id: string) => (FIRST.includes(id) ? FIRST.indexOf(id) : FIRST.length);
entries.sort((a, b) => rank(a.id) - rank(b.id) || a.name.localeCompare(b.name, 'en', { sensitivity: 'base' }));

const logos = await Promise.all(listed.map(async (agent) => {
  if (!agent.icon) return null;
  return [agent.id, checkedLogo(agent.id, await (await load(agent.icon)).text())] as const;
}));
const folder = root('public/agents');
mkdirSync(folder, { recursive: true });
for (const file of readdirSync(folder)) if (file.endsWith('.svg')) rmSync(`${folder}/${file}`);
const drawn = new Set<string>();
for (const logo of logos) if (logo) { writeFileSync(`${folder}/${logo[0]}.svg`, logo[1]); drawn.add(logo[0]); }

const rows = entries.map((entry) => `  ${JSON.stringify({ ...entry, ...(drawn.has(entry.id) ? { logo: true } : {}) })},`);
writeFileSync(root('shared/agent-catalog-data.ts'), `// Written by scripts/update-agent-catalog.ts from the ACP registry (agentclientprotocol.com): never by hand.\nimport type { CatalogAgent } from './agent-catalog.ts';\n\nexport const AGENT_CATALOG: readonly CatalogAgent[] = [\n${rows.join('\n')}\n];\n`);
console.log(`${entries.length} agents, ${drawn.size} logos`);
