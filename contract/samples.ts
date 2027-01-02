// Made up messages between a page and a server, one a line in samples/client.jsonl and samples/server.jsonl: what any
// server must read and may say. A member of ClientMessage or ServerMessage has two lines, one with every optional field
// at every depth and one with none, and npm run check refuses a member without them or a field missing from the first.
// The "lean" values show an optional object without its own optional fields: nothing checks those, so give one to a new
// field that deep. After a change here: node contract/samples.ts
import { writeFileSync } from 'node:fs';
import path from 'node:path';
import type { MoreStyleKey } from '../shared/custom-style.ts';
import type { GitFile, GitState, PrDetail, PrPilot } from '../shared/git.ts';
import type { ClientMessage, LoggedEvent, OfficeEvent, PermissionPrompt, Preferences, ServerMessage, SessionInfo, SessionOptions, WindowStyle, WorkerCli } from '../shared/protocol.ts';
import type { ShortcutAction } from '../shared/shortcuts.ts';
import type { SimulatorApp } from '../shared/simulator-app.ts';
import type { SimulatorSettings } from '../shared/simulator-settings.ts';
import type { SimulatorState } from '../shared/simulator.ts';
import type { TeamInput, TeamMember } from '../shared/teams.ts';
import type { ToolsState } from '../shared/tools.ts';
import type { TriggerInput } from '../shared/triggers.ts';

/** the keys of a table by name (per agent, per window style…): its entries are no optional fields */
type Name = WorkerCli | 'claude' | WindowStyle | ShortcutAction | MoreStyleKey;
type Leaf = string | number | boolean | null | undefined;
type Optional<T> = { [K in keyof T]-?: Record<never, never> extends Pick<T, K> ? K : never }[keyof T];

/** every optional field there, at every depth */
type Full<T> = unknown extends T ? T : T extends Leaf ? T : T extends readonly (infer E)[] ? Full<E>[]
  : [keyof T] extends [Name] ? { [K in keyof T]: Full<T[K]> } : { [K in keyof T]-?: Full<Exclude<T[K], undefined>> };
/** no optional field, at any depth */
type Bare<T> = unknown extends T ? T : T extends Leaf ? T : T extends readonly (infer E)[] ? Bare<E>[]
  : string extends keyof T ? { [K in keyof T]: Bare<T[K]> } : { [K in Exclude<keyof T, Optional<T>>]: Bare<T[K]> } & { [K in Optional<T>]?: never };

/** the lines of one member: full, then bare when it has an optional field, then any other worth keeping */
type Lines<T> = [Full<T>] extends [Bare<T>] ? [Full<T>, ...T[]] : [Full<T>, Bare<T>, ...T[]];
type Sent<T extends ClientMessage['t']> = Extract<ClientMessage, { t: T }>;
type Said<T extends ServerMessage['t']> = Extract<ServerMessage, { t: T }>;
/** the variants of a union told apart by `K`, each with its two lines */
type Variants<U, K extends keyof U> = { [V in U[K] & string]: Lines<U extends unknown ? (V extends U[K] ? U & Record<K, V> : never) : never> };

// ── Made up values ──────────────────────────────────────────────────────────

const sessionId = '11111111-2222-4333-8444-555555555555';
const otherId = '66666666-7777-4888-9999-000000000000';
const at = 1_800_000_000_000;
const cwd = '/home/sam/work/app';
const version = '0123456789abcdef';
const commit = '0123456789abcdef0123456789abcdef01234567';
const png = 'iVBORw0KGgo=';
const upload = `${version}/notes.txt`;
const runId = 'run00001';
const teamId = 'team0001';
const triggerId = 'trigger01';
const botId = 'bot000001';
const machineId = 'machine1';
const deviceId = 'device-00001';
const terminalId = 'terminal-1';
const requestId = 'request-1';

const image: Full<NonNullable<SessionOptions['images']>[number]> = { mediaType: 'image/png', data: png };

const fullOptions: Full<SessionOptions> = {
  cwd, model: 'opus', effort: 'high', ultracode: true, fastMode: false, permissionMode: 'plan', name: 'Alpha', text: 'hello', images: [image], files: [upload],
  trust: 'folder', resumeId: otherId, isolate: { base: 'main', worktree: `${cwd}-pay`, pull: 12 }, account: 'work', agent: 'developer', background: 'pipeline', provider: 'codex', providerModel: 'gpt-5', ref: 'ref-1',
  providerOptions: { effort: 'high' },
  ticket: { key: 'PROJ-3', title: 'Round the total', url: 'https://acme.atlassian.net/browse/PROJ-3' },
};

// ── Settings ────────────────────────────────────────────────────────────────

const colors = { bg: '#101010', surface: '#181818', border: '#303030', text: '#f0f0f0', muted: '#909090', accent: '#6c8cff' };
const more = {
  floor: '#111111', nav: '#121212', work: '#131313', head: '#141414', field: '#151515', canvas: '#161616', node: '#171717', secondary: '#181818', accentText: '#191919',
  focus: '#202020', permission: '#212121', reply: '#222222', working: '#232323', error: '#242424', idle: '#252525', peer: '#262626', compact: '#272727',
};

const fullPreferences: Full<Preferences> = {
  codexWorker: true, codexModel: 'gpt-5', geminiWorker: false, geminiModel: '', kimiWorker: false, kimiModel: '', opencodeWorker: true, opencodeModel: 'acme/model',
  terminal: 'powershell', terminalMode: 'internal', notifications: false, roots: ['/home/sam/work'], maxLive: 8, defaultFolder: cwd, model: 'opus', permissionMode: 'auto',
  agentNote: 'Answer in English.', autoTag: true, autoTagRule: 'the project name', savedTags: [{ name: 'Pro', hint: 'paying customers', hue: 3 }], autoTagFallback: 'suggest',
  sectionsByTag: true, tagColors: true, pipelineNews: true, absenceRecap: true, remoteByDefault: false, phoneAccess: true, tailscaleTrust: false,
  devicePermissions: { notes: true, files: true, branches: false, triggers: false, preferences: false, full: false }, pushDetail: 'name',
  journalFolder: '/home/sam/Journal', favoriteNotes: ['ideas.md'], automataFolder: '/home/sam/runs', hooksAddress: 'https://hooks.example.com', language: 'fr',
  copyOnSelect: true, autoPip: true, agentCursor: true, effort: 'medium',
  claude: {
    alwaysThinkingEnabled: true, autoCompactEnabled: true, autoContinueAtUsageLimit: false, enableWorkflows: true, workflowKeywordTriggerEnabled: false,
    enableArtifact: true, useAutoModeDuringPlan: false, outputStyle: 'default', language: 'french', workflowSizeGuideline: 'medium', crossSessionInbound: 'hold',
  },
  timeFormat: '24h', timestamps: true, turnDuration: true, detailedActions: false, promptSuggestions: true, reduceMotion: false, windowStyle: 'custom',
  customStyles: [{ id: 'mine', name: 'Mine', colors: { ...colors, more } }], customStyleId: 'mine', styleOverrides: { nord: { ...colors, more } },
  wallpaper: 'halo', wallpapers: [{ id: '0123456789abcdef.png', name: 'Sea' }], wallpaperVersion: 'dark', panelOpacity: 60, bannerMod: 'sales',
  threadFont: 'inter', terminalThread: false, aquarium: true, idleCompact: 30, isolate: 'always', accountsBrowser: 'shared', keptSites: ['example.com'],
  accountFallback: true, automataAccount: 'main', defaultAccount: 'work',
  dashboards: [{ id: 'board-1', name: 'Numbers', tiles: [{ mod: 'sales', x: 0, y: 0, w: 2, h: 3 }] }],
  listSections: { sections: [{ id: 'section-1', name: 'Shop' }], placed: { [sessionId]: 'section-1' }, pinned: [sessionId] },
  automationSections: { sections: [{ id: 'section-1', name: 'Shop' }], placed: { [triggerId]: 'section-1' }, pinned: [triggerId] },
  tagRules: {
    rules: [{
      id: 'rule-1', on: true, actions: [{ kind: 'add', value: 'Shop' }],
      when: [{ kind: 'repo', repos: ['/home/sam/work/app'] }, { kind: 'text', text: 'checkout', fields: ['title', 'branch'] }, { kind: 'pr', state: 'open', target: 'main' }, { kind: 'run', state: 'working' }],
    }],
    status: { on: true, repos: ['/home/sam/work/app'], rows: [{ id: 'row-1', on: true, when: [{ kind: 'pr', state: 'merged', target: 'main' }], actions: [{ kind: 'section', value: 'Done' }] }] },
  },
  railMods: ['sales'], railShortcuts: [{ kind: 'pipeline', id: teamId }], automataPaused: false, runPermissionMinutes: 10, providerFallback: true,
  providerFallbackOrder: ['claude', 'account:work', 'codex', 'gemini', 'kimi', 'opencode'], imageAgent: 'auto', imageRelay: true, defaultProvider: 'claude',
  agents: [{ id: 'acp-acme', name: 'Acme', command: 'acme-agent --acp', on: true, model: 'acme/large' }],
  shortcuts: {
    search: 'Mod+Shift+k', openFile: 'Mod+o', searchFiles: 'Mod+Alt+f', settings: 'Mod+;', usage: 'Mod+u', terminal: 'Mod+j', threadSearch: 'Mod+g', newSession: 'Mod+Shift+n', quickSession: 'Mod+Alt+n',
    tagSession: 'Mod+Shift+l', nextWaiting: 'Mod+Shift+j', lastTab: 'Mod+Shift+i', dictate: 'Mod+Shift+d', windowLeft: 'Alt+ArrowLeft', windowRight: 'Alt+ArrowRight', windowZoom: 'Mod+Shift+ArrowUp',
  },
  cacheTimer: true, cacheTtl: '1h', cacheLead: 5, cacheCostLimit: 0.5, cacheCostStyle: 'times', forges: { github: true, gitlab: false, gitea: false },
  gitSuggest: true, gitStyle: 'conventional', gitRule: 'name the ticket', gitPullRule: 'say how to check it', gitReview: true, gitMerge: 'squash', sessionLayout: 'tabs',
  tabsBySection: true, quietTabs: 1, restoreTabs: true, nextAfterAnswer: true, keepCheckpoints: true, resumeWork: true, shareMemory: true, modSort: 'name', railHidden: ['tools'], hiddenServers: { main: ['linear'] },
  toolUses: { main: { linear: 'work' } }, toolLogos: { intranet: 'data:image/png;base64,iVBORw0KGgo=' }, relaysOff: ['account:work', 'gemini'], cachesFreed: 12_000_000_000,
  notifyAsks: true, notifyDone: false, notifyErrors: true, keepAwake: false, lidAwake: true, confirmQuit: false, notch: false, notchOpens: 'all', notchSize: 'large', autoUpdate: false, sendKey: 'mod', threadSize: 'large', threadWidth: 'narrow', banner: 'train', bannerPlace: 'top', appIcon: 'ember',
  gitModel: 'sonnet', gitDraft: true, branchPrefix: 'feat/', worktreesFolder: '/home/sam/worktrees', cleanWorktreesDays: 14, cleanCaches: true,
  projectScripts: { [cwd]: { setup: 'npm ci', archive: 'rm -rf dist', commands: 'dev: npm run dev', check: 'npm test', checkMinutes: 5, provider: 'codex', model: 'gpt-6', permissionMode: 'manual', isolate: true } },
};

const barePreferences: Bare<Preferences> = {
  codexWorker: true, codexModel: '', geminiWorker: true, geminiModel: '', kimiWorker: true, kimiModel: '', opencodeWorker: true, opencodeModel: '',
  notifications: true, roots: [], defaultFolder: '', model: '', permissionMode: 'auto', agentNote: '', autoTag: false, autoTagRule: '', savedTags: [], autoTagFallback: 'none',
  sectionsByTag: false, tagColors: false, pipelineNews: false, absenceRecap: false, remoteByDefault: false, phoneAccess: false, tailscaleTrust: false,
  devicePermissions: { notes: false, files: false, branches: false, triggers: false, preferences: false, full: false }, pushDetail: 'discreet',
  journalFolder: '/home/sam/Journal', favoriteNotes: [], automataFolder: '', hooksAddress: '', copyOnSelect: false, autoPip: false, agentCursor: false, effort: '', claude: {},
  timeFormat: 'auto', timestamps: false, turnDuration: false, detailedActions: false, promptSuggestions: false, reduceMotion: false, windowStyle: 'classic', threadFont: 'ui',
  terminalThread: false, aquarium: false, idleCompact: 0, isolate: 'busy', accountsBrowser: 'shared', keptSites: [], accountFallback: false, automataAccount: '', defaultAccount: '',
  automataPaused: false, runPermissionMinutes: 0, providerFallback: false, providerFallbackOrder: [], imageAgent: 'off', imageRelay: false,
  cacheTimer: false, cacheTtl: 'auto', cacheLead: 0, cacheCostLimit: 0.5, cacheCostStyle: 'usd',
  notifyAsks: true, notifyDone: true, notifyErrors: true, keepAwake: true, lidAwake: false, confirmQuit: true, notch: true, notchOpens: 'asks', notchSize: 'medium', autoUpdate: true, sendKey: 'enter', threadSize: 'medium', threadWidth: 'full', banner: 'aquarium', bannerPlace: 'bottom', appIcon: 'dark',
  gitModel: 'haiku', gitDraft: false, branchPrefix: 'os/', worktreesFolder: '', cleanWorktreesDays: 0, cleanCaches: false, projectScripts: {},
  gitSuggest: false, gitStyle: 'repo', gitRule: '', gitPullRule: '', gitReview: false, gitMerge: '', sessionLayout: 'windows', tabsBySection: false, quietTabs: 0, restoreTabs: false,
  nextAfterAnswer: false,
};

const leanPreferences: Partial<Preferences> = {
  claude: {}, customStyles: [{ id: 'mine', name: 'Mine', colors }], styleOverrides: { nord: colors }, listSections: { sections: [], placed: {} }, automationSections: { sections: [], placed: {} }, tagRules: { rules: [] },
  agents: [{ id: 'acp-acme', name: 'Acme', command: 'acme-agent', on: false, model: '' }], shortcuts: {}, forges: {},
};

// ── Triggers and pipelines ──────────────────────────────────────────────────

const restrict = { plugins: ['helper@market'], mcpServers: ['tracker'], claudeMd: ['**/CLAUDE.md'], skills: ['deploy'], autoMemoryOff: true, tools: ['Workflow'] };

const fullTrigger: Full<TriggerInput> = {
  name: 'Nightly', cwd, prompt: 'Run the checks.', kind: 'webhook', cron: '', enabled: true, role: 'developer', model: 'gpt-5', effort: 'low', permissionMode: 'auto', remote: true,
  browser: 'shared', account: 'work', allowedTools: ['Bash(npm test *)'], mayStart: ['trigger02'], launchChoices: true, team: '', atOnce: 2, runIn: 'worktree', messengers: [botId],
  notifyDone: true, maxCost: 2.5, maxMinutes: 30, catchUp: true, once: true, spawned: 'hide', restrict, provider: 'codex',
  script: { command: './check.sh', minutes: 5, keys: ['API_KEY'], cwd, only: true, give: true },
};
const bareTrigger: Bare<TriggerInput> = {
  name: 'Morning', cwd, prompt: 'Say hello.', kind: 'cron', cron: '0 9 * * 1', enabled: false, role: '', model: '', effort: '', permissionMode: 'auto', remote: false,
  browser: '', account: '', allowedTools: [], mayStart: [], launchChoices: false, team: '', messengers: [], notifyDone: false, maxCost: 0, maxMinutes: 0, catchUp: false,
  once: false, spawned: 'close', restrict: { plugins: [], mcpServers: [], claudeMd: [], skills: [], autoMemoryOff: false },
};

const leanTrigger: TriggerInput = { ...bareTrigger, script: { command: './check.sh', minutes: 5, keys: [], cwd: '' } };

const spot = { x: 10, y: 20 };
const lead: Full<TeamInput['lead']> = { name: 'Robin', prompt: 'Lead the work.', model: 'opus', effort: 'high', account: 'work', spot, uprightSpot: spot, restrict, provider: 'codex' };
const bareLead: Bare<TeamInput['lead']> = { name: 'Robin', prompt: '', model: '', effort: '' };

/** A member is an agent or a script step: the fields of one mean nothing to the other. */
const agentMember: Full<Omit<TeamMember, 'script'>> = {
  id: 'm2', name: 'Kim', agent: 'developer', job: 'Build', command: 'kit:build', prompt: 'Build it.', model: 'gpt-5', effort: 'medium', after: ['m1'], afterAny: true,
  wait: { kind: 'pullRequest', event: 'merged', from: 'm1', all: true, repo: 'app', label: 'once merged' }, afterKo: ['m1'], onKo: 'lead', finish: 'verdict',
  limit: { minutes: 60, action: 'halt' }, spot, uprightSpot: spot, role: 'developer', cwd, allowedTools: ['Edit'], restrict, account: 'work', permissionMode: 'acceptEdits',
  fastMode: true, ultracode: true, provider: 'codex', recruit: { max: 3, models: ['gpt-5'], agent: 'developer' }, recruitedBy: 'm1',
};
const scriptMember: Full<Pick<TeamMember, 'id' | 'name' | 'job' | 'command' | 'prompt' | 'model' | 'effort' | 'after' | 'wait' | 'spot' | 'cwd' | 'script'>> = {
  id: 'm3', name: 'Checks', job: 'Run the checks', command: '', prompt: '', model: '', effort: '', after: ['m2'], wait: { kind: 'delay', minutes: 5, label: 'let it settle' }, spot, cwd,
  script: { command: 'npm test', minutes: 10, keys: [] },
};
const bareMember: Bare<TeamMember> = { id: 'm1', name: 'Alex', job: '', command: '', prompt: '', model: '', effort: '', after: [] };

const members: TeamMember[] = [
  { ...bareMember, wait: { kind: 'you', label: 'go' } }, agentMember, scriptMember, { ...bareMember, id: 'm4', name: 'Lou', wait: { kind: 'lead', label: 'ask' } },
];

const fullTeam: Full<TeamInput> = {
  name: 'Build', note: 'from a ticket to a pull request', cwd, permissionMode: 'auto', lead, members: members as Full<TeamMember>[], start: spot, uprightStart: spot, account: 'main', spawned: 'keep',
};
const bareTeam: Bare<TeamInput> = { name: 'Small', note: '', cwd, permissionMode: 'auto', lead: bareLead, members: [bareMember] };

const leanTeam: TeamInput = {
  ...bareTeam,
  members: [
    { ...bareMember, wait: { kind: 'you' } },
    { ...bareMember, id: 'm2', name: 'Kim', after: ['m1'], wait: { kind: 'pullRequest', event: 'opened', from: 'm1' } },
    { ...bareMember, id: 'm3', name: 'Max', wait: { kind: 'delay', minutes: 1 } },
    { ...bareMember, id: 'm4', name: 'Lou', wait: { kind: 'lead' } },
  ],
};

// ── What a session tells ────────────────────────────────────────────────────

const diff = { path: 'src/app.ts', created: false, added: 1, removed: 1, hunks: [{ oldStart: 1, newStart: 1, lines: ['-old', '+new'] }], truncated: true as const };
const sentFile = { title: 'report.pdf', stored: 'abc.pdf', image: false, page: true as const, video: true as const, bundle: 'abc.bundle', size: 1024 };
const bareSentFile = { title: 'gone.bin', stored: null, image: false, size: 0 };
const questions = [{ question: 'Which color?', header: 'Color', multiSelect: false, hint: 'the button', options: [{ label: 'Red', description: 'warm' }, { label: 'Blue', description: 'cold' }] }];
const bareQuestions = [{ question: 'Which color?', header: 'Color', multiSelect: true, options: [{ label: 'Red', description: 'warm' }, { label: 'Blue', description: 'cold' }] }];
const keysCard = {
  stored: [{ name: 'API_KEY', scope: 'account' as const, account: 'work' }], again: true as const, scopes: { API_KEY: 'project' as const }, canAlways: true as const,
  canSave: true as const, project: cwd,
};
const prompt: Full<PermissionPrompt> = {
  requestId, who: 'chef', tool: 'Bash', detail: 'echo hello', canAlways: true, always: ['echo commands'], questions, secrets: ['API_KEY'], keys: keysCard, declinable: true, diff,
  reason: 'I need to check.', cause: 'rule',
};
const barePrompt: Bare<PermissionPrompt> = { requestId, who: 'chef', tool: 'Bash', detail: 'echo hello', canAlways: false };

// Lean values: an optional object is there and its own optional fields are not, which neither a full nor a bare line shows.
const leanPrompt: PermissionPrompt = {
  ...barePrompt, questions: bareQuestions, keys: { stored: [{ name: 'API_KEY', scope: 'project' }] }, diff: { path: 'a.txt', created: false, added: 0, removed: 0, hunks: [] },
};

const events = {
  start: [
    { k: 'start', text: 'hello', images: ['abc.png'], files: [{ id: upload, name: 'notes.txt', size: 12 }], handoff: true, quiet: true, sender: { id: otherId, name: 'Tom' }, steered: true },
    { k: 'start', text: 'hello' },
  ],
  init: [{ k: 'init', model: 'claude-opus-5' }],
  think: [{ k: 'think', who: 'chef' }],
  say: [
    { k: 'say', who: 'chef', text: 'Done.', provider: 'codex', renamed: 'Gemini', relay: { to: 'gemini', failure: { by: 'codex', cause: 'limit', reason: 'weekly limit' } } },
    { k: 'say', who: 'chef', text: 'Done.' },
  ],
  plan: [{ k: 'plan', items: [{ text: 'Read', status: 'completed' }, { text: 'Write', status: 'in_progress' }, { text: 'Check', status: 'pending' }] }],
  hire: [
    { k: 'hire', id: 'task-1', type: 'general-purpose', name: 'Scout', task: 'Look around', prompt: 'Look around.', workflow: 'review', worker: 'codex' },
    { k: 'hire', id: 'task-1', type: 'general-purpose', name: 'Scout', task: 'Look around', prompt: 'Look around.' },
  ],
  act: [{ k: 'act', who: 'chef', id: 'call-1', tool: 'Bash', detail: 'echo hello' }],
  act_done: [
    { k: 'act_done', who: 'chef', id: 'call-1', ok: true, output: { lines: ['hello'], total: 1, read: true, image: 'abc.png', end: ['bye'], tests: { passed: 3, failed: 0 } }, quiet: true },
    { k: 'act_done', who: 'chef', id: 'call-1', ok: false },
    { k: 'act_done', who: 'chef', id: 'call-1', ok: true, output: { lines: [], total: 0 } },
  ],
  diff: [{ k: 'diff', who: 'chef', id: 'call-1', diff }, { k: 'diff', who: 'chef', id: 'call-1', diff: { path: 'a.txt', created: true, added: 0, removed: 0, hunks: [] } }],
  report: [{ k: 'report', who: 'task-1', text: 'Found it.', provider: 'codex' }, { k: 'report', who: 'task-1', text: 'Found it.' }],
  leave: [
    { k: 'leave', who: 'task-1', ok: false, tokens: 100, tools: 2, ms: 500, failure: { by: 'gemini', cause: 'noImage', reason: 'no picture' } },
    { k: 'leave', who: 'task-1', ok: true, tokens: 100, tools: 2, ms: 500 },
  ],
  ask: [{ k: 'ask', ...prompt, callId: 'call-1' }, { k: 'ask', ...barePrompt }, { k: 'ask', ...leanPrompt }],
  ask_done: [{ k: 'ask_done', requestId, allow: false, cancelled: true, reason: 'Use the script.' }, { k: 'ask_done', requestId, allow: true }],
  end: [{ k: 'end', ok: false, text: '', ms: 900, stopped: true }, { k: 'end', ok: true, text: 'Done.', ms: 900 }],
  error: [{ k: 'error', message: 'The process died.' }],
  peer: [{ k: 'peer', from: 'Beta', text: 'ping', subagent: 'task-1' }, { k: 'peer', from: 'Beta', text: 'ping' }],
  shell: [{ k: 'shell', id: 'shell-1', command: 'ls' }],
  shell_done: [{ k: 'shell_done', id: 'shell-1', code: null, output: '', ms: 120, byUser: true }, { k: 'shell_done', id: 'shell-1', code: 0, output: 'app', ms: 12 }],
  files: [
    { k: 'files', who: 'chef', caption: 'the report', files: [sentFile], generated: { by: 'codex', prompt: 'a cat', width: 512, height: 512, run: 'image-1' }, result: { title: 'The button', labels: ['Before'], checks: [{ command: 'npm test', label: 'Tests', status: 'passed', output: { lines: ['1 failed'], total: 40, read: true, image: 'abc.png', end: ['done'], tests: { passed: 2, failed: 1 } }, fixed: true }] } },
    { k: 'files', who: 'chef', files: [bareSentFile] },
    { k: 'files', who: 'chef', files: [], generated: { by: 'codex', prompt: 'a cat' } },
    { k: 'files', who: 'chef', files: [], result: { title: 'The tests', labels: [], checks: [{ command: 'npm test', status: 'unseen' }, { command: 'npm test', status: 'failed', output: { lines: [], total: 0 } }] } },
  ],
  artifact: [
    { k: 'artifact', who: 'chef', title: 'Page', url: 'https://claude.ai/code/artifact/abc', stored: 'abc.html', bundle: 'abc' },
    { k: 'artifact', who: 'chef', title: 'Page', url: 'https://claude.ai/code/artifact/abc', stored: null },
  ],
  compact: [{ k: 'compact', auto: true, before: 150_000, after: 20_000, idle: true }, { k: 'compact', auto: false, before: 150_000, after: 20_000 }],
  cleared: [{ k: 'cleared' }],
  note: [{ k: 'note', text: 'The last exchanges.' }],
  branch: [{ k: 'branch', what: 'moved', branch: 'os/alpha', base: 'main', behind: 2 }, { k: 'branch', what: 'merged', branch: 'os/alpha', base: 'main' }],
  state: [{ k: 'state', state: 'closed', reason: 'The server stopped while they were working.' }, { k: 'state', state: 'work' }],
  checkpoint: [{ k: 'checkpoint', n: 1, turn: 2, files: 3, undo: 1 }, { k: 'checkpoint', n: 1, turn: 2, files: 3 }],
  cut: [{ k: 'cut', why: 'rewind', from: 3, to: 9, exchanges: 1, files: 2 }, { k: 'cut', why: 'version', from: 3, to: 9 }, { k: 'cut', why: 'retry', from: 3, to: 9 }],
  uncut: [{ k: 'uncut', of: 12 }],
  forked: [{ k: 'forked', from: sessionId, name: 'Ana' }],
} satisfies { [K in OfficeEvent['k']]: Lines<Extract<OfficeEvent, { k: K }>> };

const allEvents: OfficeEvent[] = Object.values(events).flat();
const logged: Full<LoggedEvent>[] = [
  { seq: 1, at, ev: events.start[0] },
  { seq: 2, at, ev: events.end[0] },
];

// ── What the page sends ─────────────────────────────────────────────────────

const fileActions = {
  newFile: [{ kind: 'newFile', folder: 'src', name: 'a.ts' }],
  newFolder: [{ kind: 'newFolder', folder: '', name: 'docs' }],
  rename: [{ kind: 'rename', path: 'src/a.ts', name: 'b.ts' }],
  delete: [{ kind: 'delete', path: 'src/b.ts' }],
} satisfies Variants<Sent<'fileAction'>['action'], 'kind'>;

const browserActions = {
  open: [{ kind: 'open' }], back: [{ kind: 'back' }], forward: [{ kind: 'forward' }], reload: [{ kind: 'reload' }], stop: [{ kind: 'stop' }],
  navigate: [{ kind: 'navigate', url: 'https://example.com/' }],
  tab: [{ kind: 'tab', id: 'tab-1' }], closeTab: [{ kind: 'closeTab', id: 'tab-1' }],
  format: [{ kind: 'format', format: 'mobile' }],
} satisfies Variants<Sent<'browser'>['action'], 'kind'>;

const browserInputs = {
  mouse: [{ kind: 'mouse', type: 'mousePressed', x: 0.5, y: 0.25, button: 'left', clicks: 1, modifiers: 8 }],
  wheel: [{ kind: 'wheel', x: 0.5, y: 0.5, dx: 0, dy: -120 }],
  key: [{ kind: 'key', type: 'keyDown', key: 'a', code: 'KeyA', modifiers: 0 }],
  text: [{ kind: 'text', text: 'hello' }],
} satisfies Variants<Sent<'browserInput'>['input'], 'kind'>;

const gitRanges = {
  branch: [{ kind: 'branch' }], commit: [{ kind: 'commit', sha: commit }], since: [{ kind: 'since', sha: commit }],
} satisfies Variants<Sent<'gitFiles'>['range'], 'kind'>;

const gitActions = {
  commit: [
    { kind: 'commit', root: cwd, message: 'Fix the button.', files: ['a.ts'], push: true, branch: 'fix/button' },
    { kind: 'commit', root: cwd, message: 'Fix the button.', files: ['a.ts'], push: false },
  ],
  push: [{ kind: 'push', root: cwd }],
  update: [{ kind: 'update', root: cwd, own: true }, { kind: 'update', root: cwd }],
  discard: [{ kind: 'discard', root: cwd, path: 'a.ts' }],
  restore: [{ kind: 'restore', root: cwd, undo: 'undo-1' }],
  suggest: [{ kind: 'suggest', root: cwd, files: ['a.ts'], for: 'commit' }, { kind: 'suggest', root: cwd, files: ['a.ts'], for: 'pullRequest' }],
  open: [{ kind: 'open', root: cwd, title: 'Fix the button', body: 'How to check it.', draft: true }],
  settle: [{ kind: 'settle', root: cwd, files: ['a.ts'], own: true }, { kind: 'settle', root: cwd, files: ['a.ts'] }],
  repair: [{ kind: 'repair', root: cwd, output: '1 failed' }],
  review: [{ kind: 'review', by: 'codex' }, { kind: 'review' }],
  fixPoints: [{ kind: 'fixPoints', root: cwd }],
  passReview: [{ kind: 'passReview', root: cwd }],
  fly: [{ kind: 'fly', root: cwd, on: true }],
  flyOption: [{ kind: 'flyOption', root: cwd, option: 'merge', on: true }],
  seen: [{ kind: 'seen', point: 'p1' }],
} satisfies Variants<Sent<'gitAct'>['action'], 'kind'>;

const prActions = {
  mode: [{ kind: 'mode', mode: 'auto' }],
  option: [{ kind: 'option', option: 'checks', on: false }],
  triage: [{ kind: 'triage' }],
  fix: [{ kind: 'fix', items: ['T1'] }],
  choose: [{ kind: 'choose', item: 'T1', choice: 'a' }],
  cancelFix: [{ kind: 'cancelFix' }],
  push: [{ kind: 'push', replies: { T1: 'done' } }],
  reply: [{ kind: 'reply', thread: 'T1', text: 'done', resolve: true }],
  rerun: [{ kind: 'rerun', check: 'tests' }],
  method: [{ kind: 'method', method: 'rebase' }],
  merge: [{ kind: 'merge', method: 'squash', headSha: commit, title: 'Fix the button', body: 'How to check it.' }, { kind: 'merge', method: 'merge', headSha: commit }],
  ready: [{ kind: 'ready' }],
  reopen: [{ kind: 'reopen' }],
  askReview: [{ kind: 'askReview', login: 'sam' }],
  review: [{ kind: 'review' }],
  submitReview: [{ kind: 'submitReview', event: 'REQUEST_CHANGES', body: 'One thing.', points: [{ path: 'a.ts', line: 3, text: 'look' }, { path: 'a.ts', line: null, text: 'look' }], headSha: commit }],
} satisfies Variants<Sent<'prAct'>['action'], 'kind'>;

const simulatorActions = {
  start: [{ kind: 'start', udid: 'avd:Pixel', beside: true }, { kind: 'start', udid: 'avd:Pixel' }],
  copy: [{ kind: 'copy', udid: 'avd:Pixel', beside: true }, { kind: 'copy', udid: 'avd:Pixel' }],
  rotate: [{ kind: 'rotate', to: 'landscape_left' }, { kind: 'rotate' }],
  fold: [{ kind: 'fold', to: 'book' }],
  stop: [{ kind: 'stop' }], home: [{ kind: 'home' }], back: [{ kind: 'back' }], devices: [{ kind: 'devices' }], check: [{ kind: 'check' }], elements: [{ kind: 'elements' }],
  point: [{ kind: 'point', x: 0.5, y: 0.25, pick: true }],
  film: [{ kind: 'film' }], cut: [{ kind: 'cut' }], dropVideo: [{ kind: 'dropVideo' }], lock: [{ kind: 'lock' }], appSwitcher: [{ kind: 'appSwitcher' }],
  volumeUp: [{ kind: 'volumeUp' }], volumeDown: [{ kind: 'volumeDown' }],
} satisfies Variants<Sent<'simulator'>['action'], 'kind'>;

const simulatorInputs = {
  touch: [{ kind: 'touch', type: 'begin', x: 0.5, y: 0.25 }],
  pinch: [{ kind: 'pinch', type: 'move', x: 0.5, y: 0.25 }],
  wheel: [{ kind: 'wheel', x: 0.5, y: 0.5, dx: 0, dy: -120 }],
  key: [{ kind: 'key', key: 'Enter' }],
  shortcut: [{ kind: 'shortcut', letter: 'a' }],
  text: [{ kind: 'text', text: 'hello' }],
} satisfies Variants<Sent<'simulatorInput'>['input'], 'kind'>;

const simulatorAppActions = {
  look: [{ kind: 'look' }], launch: [{ kind: 'launch' }], reload: [{ kind: 'reload' }], stop: [{ kind: 'stop' }], installed: [{ kind: 'installed' }], pick: [{ kind: 'pick' }],
  clearLog: [{ kind: 'clearLog' }], readLog: [{ kind: 'readLog' }],
  choose: [{ kind: 'choose', app: '.:app', configuration: 'Release', relaunch: true }, { kind: 'choose' }],
  open: [{ kind: 'open', bundleId: 'com.example.app' }], close: [{ kind: 'close', bundleId: 'com.example.app' }], uninstall: [{ kind: 'uninstall', bundleId: 'com.example.app' }],
  install: [{ kind: 'install', upload: sessionId }],
} satisfies Variants<Sent<'simulatorApp'>['action'], 'kind'>;

const simulatorSettingsActions = {
  read: [{ kind: 'read', bundleId: 'com.example.app' }, { kind: 'read' }],
  appearance: [{ kind: 'appearance', value: 'dark' }],
  contrast: [{ kind: 'contrast', on: true }],
  textSize: [{ kind: 'textSize', value: 'accessibility-large' }],
  place: [{ kind: 'place', place: '48.8566,2.3522' }, { kind: 'place', place: null }],
  permission: [{ kind: 'permission', bundleId: 'com.example.app', permission: 'photos', answer: 'granted' }],
  askAgain: [{ kind: 'askAgain', bundleId: 'com.example.app' }],
  notify: [{ kind: 'notify', bundleId: 'com.example.app', payload: '{"aps":{"alert":"hello"}}' }],
  open: [{ kind: 'open', url: 'https://example.com/' }],
  media: [{ kind: 'media', uploads: [upload] }],
  erase: [{ kind: 'erase' }],
} satisfies Variants<Sent<'simulatorSettings'>['action'], 'kind'>;

/** one member under three types: a line for each */
type ServerSignIn = Sent<'serverLogin' | 'serverLoginCancel' | 'serverLogout'>;
const connectionId = '0123456789abcdef';

const messenger = { kind: 'slack' as const, appToken: 'made-up', name: 'Bot', token: '00000000:made-up-made-up-made-up-made-up-made-up', allSessions: true, markRelayed: true, model: 'haiku' };

type ClientLines = {
  [T in Exclude<ClientMessage['t'], 'fileAction' | 'browser' | 'browserInput' | 'gitFiles' | 'gitAct' | 'prAct' | ServerSignIn['t'] | 'saveMessenger' | 'findPaths' | 'tune'>]: Lines<Sent<T>>;
} & Variants<ServerSignIn, 't'> & {
  gitFiles: Sent<'gitFiles'>[];
  gitAct: Sent<'gitAct'>[];
  prAct: Sent<'prAct'>[];
  fileAction: Sent<'fileAction'>[];
  browser: Sent<'browser'>[];
  browserInput: Sent<'browserInput'>[];
  /** never bare: a new bot has no id but must bring its token, a changed one has its id but may keep it */
  saveMessenger: [Full<Sent<'saveMessenger'>>, ...Sent<'saveMessenger'>[]];
  /** never bare: it changes something or is refused */
  tune: [Full<Sent<'tune'>>, ...Sent<'tune'>[]];
  /** asked for a session's folder, or a folder of the launcher */
  findPaths: [Full<Extract<Sent<'findPaths'>, { sessionId: string }>>, ...Lines<Extract<Sent<'findPaths'>, { cwd: string }>>];
};

const client = {
  create: [{ t: 'create', options: fullOptions, machine: machineId }, { t: 'create', options: { cwd } }, { t: 'create', options: { cwd, isolate: {} } }],
  conversations: [{ t: 'conversations', cwd, query: 'checkout', machine: machineId, everywhere: true }, { t: 'conversations', cwd }],
  send: [{ t: 'send', sessionId, text: 'hello', images: [image], files: [upload], when: 'steer' }, { t: 'send', sessionId, text: 'hello' }],
  answer: [{ t: 'answer', sessionId, requestId, decision: 'deny', reason: 'Use the script.' }, { t: 'answer', sessionId, requestId, decision: 'always' }],
  forgetAllowed: [{ t: 'forgetAllowed', sessionId, rule: 'Bash(npm test *)' }],
  reply: [{ t: 'reply', sessionId, requestId, answers: { 'Which color?': 'Blue' } }],
  secrets: [
    { t: 'secrets', sessionId, requestId, entries: [{ name: 'API_KEY', value: 'made-up', scope: 'project' }], stored: ['OTHER_KEY'], always: true },
    { t: 'secrets', sessionId, entries: [{ name: 'API_KEY', value: 'made-up' }] },
  ],
  forgetSecrets: [{ t: 'forgetSecrets', sessionId, names: ['API_KEY'] }, { t: 'forgetSecrets', sessionId }],
  interrupt: [{ t: 'interrupt', sessionId }],
  unqueue: [{ t: 'unqueue', sessionId, queueId: 'queued-1' }],
  sendNow: [{ t: 'sendNow', sessionId }],
  resumeNow: [{ t: 'resumeNow', sessionId }],
  limitAnswer: [{ t: 'limitAnswer', questionId: 'limit-1', choice: 'account:work', sessions: [sessionId] }, { t: 'limitAnswer', questionId: 'limit-1', choice: 'wait' }],
  switchProvider: [{ t: 'switchProvider', sessionId, to: 'claude' }],
  aside: [{ t: 'aside', sessionId, question: 'Why?', follow: true }, { t: 'aside', sessionId, question: 'Why?' }],
  asideClose: [{ t: 'asideClose', sessionId }],
  presence: [{ t: 'presence', active: true, input: true, inBrowser: true }, { t: 'presence', active: false }],
  pushSubscribe: [{
    t: 'pushSubscribe',
    subscription: {
      endpoint: 'https://fcm.googleapis.com/fcm/send/made-up',
      keys: { p256dh: 'BPF8vf_QPc5Yc05eKoDhlxPEied9fQFSvwxdlpelIhJ45gdf74ToI8xCwHTXWROYixAEp7RhI3-SE4T9N5mmadM', auth: 'UCRxlid5AnQErWaxBbxDnA' },
    },
  }],
  pushUnsubscribe: [{ t: 'pushUnsubscribe' }],
  apnsRegister: [{ t: 'apnsRegister', token: 'ab'.repeat(32), sandbox: true }],
  apnsUnregister: [{ t: 'apnsUnregister' }],
  apnsActivity: [{ t: 'apnsActivity', token: 'cd'.repeat(32) }],
  preferences: [{ t: 'preferences', preferences: fullPreferences }, { t: 'preferences', preferences: {} }, { t: 'preferences', preferences: leanPreferences }],
  onboard: [{ t: 'onboard', preferences: fullPreferences }, { t: 'onboard', preferences: barePreferences }],
  suggestRoots: [{ t: 'suggestRoots' }],
  findApps: [{ t: 'findApps' }],
  forges: [{ t: 'forges' }],
  checkSetup: [{ t: 'checkSetup' }],
  testNotification: [{ t: 'testNotification' }],
  pullRequest: [
    { t: 'pullRequest', sessionId, url: 'https://github.com/acme/app/pull/12', watched: false, unlink: true },
    { t: 'pullRequest', sessionId, url: 'https://github.com/acme/app/pull/12', watched: false },
  ],
  close: [{ t: 'close', sessionId }],
  rename: [{ t: 'rename', sessionId, name: 'Beta' }],
  tags: [{ t: 'tags', sessionId, tags: ['Pro'] }],
  seen: [{ t: 'seen', sessionId, seq: 12 }],
  dismissPending: [{ t: 'dismissPending', sessionId, id: 'pending-1' }],
  dismissSuggestedTag: [{ t: 'dismissSuggestedTag', sessionId }],
  renameTag: [{ t: 'renameTag', from: 'Pro', to: 'Paid' }],
  accountsBrowser: [{ t: 'accountsBrowser', sessionId, browser: 'chrome' }],
  rest: [{ t: 'rest', sessionId }],
  wake: [{ t: 'wake', sessionId }],
  forget: [{ t: 'forget', sessionId, branch: 'keep' }, { t: 'forget', sessionId }],
  folderInfo: [{ t: 'folderInfo', cwd, machine: machineId }, { t: 'folderInfo', cwd }],
  startPoints: [{ t: 'startPoints', cwd, machine: machineId }, { t: 'startPoints', cwd }],
  branch: [{ t: 'branch', sessionId, action: 'merge' }, { t: 'branch', sessionId, action: 'queue' }, { t: 'branch', sessionId, action: 'leaveQueue' }],
  branches: [{ t: 'branches', cwd, machine: machineId }, { t: 'branches', cwd }],
  cleanBranches: [
    { t: 'cleanBranches', cwd, branches: [{ branch: 'os/alpha', folder: `${cwd}/.claude/worktrees/alpha`, head: commit, dirty: 0, localFiles: ['local.sqlite'], unread: true }, { branch: '', folder: cwd, head: commit, dirty: 1, localFiles: ['data/'], unread: true }], machine: machineId },
    { t: 'cleanBranches', cwd, branches: [{ branch: 'os/beta', folder: null, head: commit, dirty: 0 }] },
  ],
  log: [{ t: 'log', sessionId, after: 0, before: 900 }, { t: 'log', sessionId, after: 0 }],
  getLogs: [{ t: 'getLogs' }],
  stopLogs: [{ t: 'stopLogs' }],
  clearLogs: [{ t: 'clearLogs' }],
  directories: [{ t: 'directories', machine: machineId }, { t: 'directories' }],
  duplicate: [{ t: 'duplicate', sessionId }],
  updateClaude: [{ t: 'updateClaude' }],
  updateAgent: [{ t: 'updateAgent', cli: 'codex' }],
  claudeLogin: [{ t: 'claudeLogin' }],
  addAccount: [{ t: 'addAccount', name: 'Work' }],
  renameAccount: [{ t: 'renameAccount', id: 'work', name: 'Office' }],
  accountLogin: [{ t: 'accountLogin', id: 'work' }],
  confirmAccount: [{ t: 'confirmAccount', id: 'work' }],
  accountColor: [{ t: 'accountColor', id: 'work', color: 'teal' }],
  addApiAccount: [{ t: 'addApiAccount', name: 'API', key: 'made-up', api: { provider: 'custom', url: 'https://llm.example.com', region: '', models: { opus: 'big', sonnet: 'medium', haiku: 'small' }, budget: 20 } }],
  updateApiAccount: [
    { t: 'updateApiAccount', id: 'api', key: 'made-up', api: { provider: 'custom', url: 'https://llm.example.com', region: '', models: { opus: 'big', sonnet: 'medium', haiku: 'small' }, budget: 0 } },
    { t: 'updateApiAccount', id: 'api', api: { provider: 'custom', url: 'https://llm.example.com', region: '', models: { opus: 'big', sonnet: 'medium', haiku: 'small' }, budget: 0 } },
  ],
  removeAccount: [{ t: 'removeAccount', id: 'work' }],
  agentAccountKey: [{ t: 'agentAccountKey', cli: 'acp-gemini--2', key: 'made-up' }],
  removeAgentAccount: [{ t: 'removeAgentAccount', cli: 'acp-codex--2' }],
  sessionAccount: [{ t: 'sessionAccount', sessionId, account: 'work' }],
  claudeLogout: [{ t: 'claudeLogout' }],
  restartOutdated: [{ t: 'restartOutdated' }],
  restartApp: [{ t: 'restartApp' }],
  checkApp: [{ t: 'checkApp' }],
  changes: [{ t: 'changes', sessionId }],
  listFolder: [{ t: 'listFolder', sessionId, folder: '' }],
  readFile: [{ t: 'readFile', sessionId, path: 'src/a.ts' }],
  writeFile: [{ t: 'writeFile', sessionId, path: 'src/a.ts', text: 'export {};\n', version }],
  fileAction: Object.values(fileActions).flat().map((action) => ({ t: 'fileAction' as const, sessionId, action })),
  revealFile: [{ t: 'revealFile', sessionId, path: 'src/a.ts' }],
  openIn: [{ t: 'openIn', sessionId, target: 'zed', file: { root: cwd, path: 'src/a.ts', line: 12 } }, { t: 'openIn', sessionId, target: 'zed' }],
  findPaths: [
    { t: 'findPaths', id: 1, query: 'app', sessionId, filesOnly: true },
    { t: 'findPaths', id: 2, query: 'app', cwd, machine: machineId, filesOnly: true },
    { t: 'findPaths', id: 2, query: 'app', cwd },
  ],
  searchText: [{ t: 'searchText', id: 1, query: 'total', sessionId }],
  tune: [
    { t: 'tune', sessionId, model: 'opus', effort: 'max', ultracode: false, fastMode: true, permissionMode: 'manual', options: { effort: 'high' } },
    { t: 'tune', sessionId, effort: '' },
    { t: 'tune', sessionId, model: '' },
  ],
  remoteControl: [{ t: 'remoteControl', sessionId, enabled: true }],
  openTerminal: [{ t: 'openTerminal', sessionId }, { t: 'openTerminal' }],
  shell: [{ t: 'shell', sessionId, command: 'ls' }],
  stopShell: [{ t: 'stopShell', sessionId, shellId: 'shell-1' }],
  stopTask: [{ t: 'stopTask', sessionId, taskId: 'task-1' }],
  stopWorker: [{ t: 'stopWorker', sessionId, workerId: 'worker-1' }],
  inspect: [{ t: 'inspect', sessionId, view: 'context' }],
  mcpAction: [{ t: 'mcpAction', sessionId, server: 'tracker', action: 'reconnect' }],
  saveAgent: [{ t: 'saveAgent', agent: { id: 'builder', name: 'Builder', role: 'Developer', prompt: 'Build.', model: 'opus', effort: 'high', skills: ['deploy'] } }],
  removeAgent: [{ t: 'removeAgent', id: 'builder' }],
  resetAgent: [{ t: 'resetAgent', id: 'developer' }],
  notes: [{ t: 'notes' }],
  readNote: [{ t: 'readNote', name: 'ideas.md' }],
  writeNote: [{ t: 'writeNote', name: 'ideas.md', text: '# Ideas\n', version }, { t: 'writeNote', name: 'new.md', text: '', version: null }],
  renameNote: [{ t: 'renameNote', name: 'ideas.md', newName: 'plans.md' }],
  deleteNote: [{ t: 'deleteNote', name: 'plans.md' }],
  searchNotes: [{ t: 'searchNotes', query: 'plan' }],
  createMod: [{ t: 'createMod', text: 'Show the sales.', background: true, banner: true }, { t: 'createMod', text: 'Show the sales.' }],
  changeMod: [{ t: 'changeMod', id: 'sales', text: 'Bigger.' }],
  deleteMod: [{ t: 'deleteMod', id: 'sales' }],
  modSeen: [{ t: 'modSeen', id: 'sales' }],
  configureMod: [
    { t: 'configureMod', id: 'sales', settings: { name: 'Sales', description: 'Today', icon: 'chart', logo: 'linear', refresh: 300, refreshTrigger: triggerId, env: [{ name: 'API_KEY', value: 'made-up' }] } },
    // the same, without a trigger behind its refresh button
    { t: 'configureMod', id: 'sales', settings: { name: 'Sales', description: '', icon: 'chart', refresh: 0, refreshTrigger: null, env: [] } },
  ],
  modEnv: [{ t: 'modEnv', id: 'sales' }],
  modStoreGet: [{ t: 'modStoreGet', id: 'sales', name: 'totals' }],
  modStoreSet: [{ t: 'modStoreSet', id: 'sales', name: 'totals', value: { today: 3, list: [null, 'a', true] } }],
  automatonLog: [{ t: 'automatonLog', runId }],
  saveTrigger: [{ t: 'saveTrigger', id: triggerId, trigger: fullTrigger }, { t: 'saveTrigger', trigger: bareTrigger }, { t: 'saveTrigger', trigger: leanTrigger }],
  deleteTrigger: [{ t: 'deleteTrigger', id: triggerId }],
  restoreTrigger: [{ t: 'restoreTrigger', id: triggerId, at }],
  saveTeam: [{ t: 'saveTeam', id: teamId, team: fullTeam }, { t: 'saveTeam', team: bareTeam }, { t: 'saveTeam', team: leanTeam }],
  deleteTeam: [{ t: 'deleteTeam', id: teamId }],
  launchTeam: [{ t: 'launchTeam', id: teamId, task: 'Fix the button.', account: 'main' }, { t: 'launchTeam', id: teamId, task: 'Fix the button.' }],
  approveTeamMember: [{ t: 'approveTeamMember', runId: teamId, memberId: 'm2', go: false, words: 'not yet' }, { t: 'approveTeamMember', runId: teamId, memberId: 'm2' }],
  sendBackTeamMember: [{ t: 'sendBackTeamMember', runId: teamId, memberId: 'm2', note: 'The total is wrong.' }],
  stopTeamRun: [{ t: 'stopTeamRun', runId: teamId }],
  haltTeamRun: [{ t: 'haltTeamRun', runId: teamId }],
  continueTeamRun: [{ t: 'continueTeamRun', runId: teamId }],
  teamAccount: [{ t: 'teamAccount', runId: teamId, account: 'work' }],
  forgetTeamRun: [{ t: 'forgetTeamRun', runId: teamId }],
  renameTeamRun: [{ t: 'renameTeamRun', runId: teamId, name: 'Button' }],
  tagTeamRun: [{ t: 'tagTeamRun', runId: teamId, tags: ['Shop'] }],
  teamSecrets: [{ t: 'teamSecrets', runId: teamId, entries: [{ name: 'API_KEY', value: 'made-up', scope: 'all' }] }, { t: 'teamSecrets', runId: teamId, entries: [{ name: 'API_KEY', value: 'made-up' }] }],
  reopenTeamRun: [{ t: 'reopenTeamRun', runId: teamId }],
  relaunchTeamMember: [{ t: 'relaunchTeamMember', runId: teamId, memberId: 'm2' }],
  skipTeamMember: [{ t: 'skipTeamMember', runId: teamId, memberId: 'm2' }],
  teamSay: [{ t: 'teamSay', runId: teamId, text: 'Go on.', images: [image], files: [upload] }, { t: 'teamSay', runId: teamId, text: 'Go on.' }],
  triggerKeys: [{ t: 'triggerKeys', id: triggerId, entries: [{ name: 'API_KEY', value: 'made-up', scope: 'all' }] }, { t: 'triggerKeys', id: triggerId, entries: [{ name: 'API_KEY', value: 'made-up' }] }],
  saveKey: [
    { t: 'saveKey', name: 'API_KEY', value: 'made-up', scope: { kind: 'all' } },
    { t: 'saveKey', name: 'API_KEY', value: 'made-up', scope: { kind: 'project', path: cwd } },
  ],
  replaceKey: [{ t: 'replaceKey', id: 'key-1', value: 'made-up' }],
  deleteKey: [{ t: 'deleteKey', id: 'key-1' }],
  memory: [{ t: 'memory', project: '/home/sam/work/app' }, { t: 'memory' }],
  memoryNote: [{ t: 'memoryNote', project: '/home/sam/work/app', name: 'stop.md' }],
  saveMemoryNote: [{ t: 'saveMemoryNote', project: '/home/sam/work/app', name: 'stop.md', text: 'By its port.' }],
  deleteMemoryNote: [{ t: 'deleteMemoryNote', project: '/home/sam/work/app', name: 'stop.md' }],
  saveMessenger: [{ t: 'saveMessenger', id: botId, messenger }, { t: 'saveMessenger', messenger }, { t: 'saveMessenger', id: botId, messenger: { name: 'Bot', allSessions: false, model: 'haiku' } }],
  deleteMessenger: [{ t: 'deleteMessenger', id: botId }],
  testMessenger: [{ t: 'testMessenger', id: botId }],
  relinkMessenger: [{ t: 'relinkMessenger', id: botId }],
  forgetTriggerKey: [{ t: 'forgetTriggerKey', id: triggerId, name: 'API_KEY' }],
  runTrigger: [{ t: 'runTrigger', id: triggerId, test: true, body: '{"ref":"main"}' }, { t: 'runTrigger', id: triggerId }],
  cancelTriggerRun: [{ t: 'cancelTriggerRun', id: triggerId }],
  agentRoles: [{ t: 'agentRoles', cwd }],
  externalMcp: [{ t: 'externalMcp', enabled: true }],
  search: [{ t: 'search', id: 1, query: 'checkout' }],
  costs: [{ t: 'costs', fresh: true }, { t: 'costs' }],
  browser: Object.values(browserActions).flat().map((action, index) => ({ t: 'browser' as const, sessionId, lane: index % 2, action })),
  browserInput: Object.values(browserInputs).flat().map((input) => ({ t: 'browserInput' as const, sessionId, lane: 0, input })),
  computer: [{ t: 'computer', sessionId, action: 'on' }],
  computerAnswer: [{ t: 'computerAnswer', sessionId, cardId: 'card-1', answer: 'allow' }],
  computerStop: [{ t: 'computerStop', sessionId }],
  deviceOffer: [{ t: 'deviceOffer', via: 'tailscale', kind: 'mobile' }],
  accessRetry: [{ t: 'accessRetry' }],
  deviceOfferCancel: [{ t: 'deviceOfferCancel' }],
  deviceDecide: [{ t: 'deviceDecide', requestId: 'made-up-request-made-up-request-made-up-req', allow: true }],
  deviceRename: [{ t: 'deviceRename', id: deviceId, name: 'Phone' }],
  deviceRevoke: [{ t: 'deviceRevoke', id: deviceId }],
  deviceRevokeAll: [{ t: 'deviceRevokeAll' }],
  unlinkMe: [{ t: 'unlinkMe' }],
  machineLink: [{ t: 'machineLink', address: 'https://box.example.ts.net/pair#made-up' }],
  machineLinkCancel: [{ t: 'machineLinkCancel' }],
  machineRename: [{ t: 'machineRename', id: machineId, name: 'Box' }],
  machineRemove: [{ t: 'machineRemove', id: machineId }],
  machineRetry: [{ t: 'machineRetry', id: machineId }],
  terminalOpen: [{ t: 'terminalOpen', sessionId, cols: 80, rows: 24, requestId, run: { name: 'dev', command: 'npm run dev' } }, { t: 'terminalOpen', sessionId, cols: 80, rows: 24, requestId }],
  pointElement: [{ t: 'pointElement', sessionId, lane: 0, x: 0.5, y: 0.25, pick: true }],
  projectCommands: [{ t: 'projectCommands', sessionId }],
  stopServer: [{ t: 'stopServer', sessionId, port: 5173 }],
  terminalAttach: [{ t: 'terminalAttach', terminalId }],
  terminalDetach: [{ t: 'terminalDetach', terminalId }],
  terminalInput: [{ t: 'terminalInput', terminalId, data: 'ls\n' }],
  terminalResize: [{ t: 'terminalResize', terminalId, cols: 120, rows: 40 }],
  terminalClose: [{ t: 'terminalClose', terminalId }],
  tools: [{ t: 'tools', again: true, list: true }, { t: 'tools' }],
  addTool: [{ t: 'addTool', tool: 'linear', account: 'work' }, { t: 'addTool', tool: 'linear' }],
  addServer: [{ t: 'addServer', name: 'intranet', url: 'https://mcp.example.com/mcp', key: 'made-up', header: 'X-Api-Key' }, { t: 'addServer', name: 'intranet', url: 'https://mcp.example.com/mcp' }],
  addCommand: [{ t: 'addCommand', name: 'notes', command: 'npx -y notes' }],
  shareProject: [{ t: 'shareProject', root: cwd }],
  importServer: [{ t: 'importServer', from: 'codex', name: 'notes' }],
  connection: [{ t: 'connection', id: connectionId, do: 'login' }, { t: 'connection', id: connectionId, do: 'cancel' }, { t: 'connection', id: connectionId, do: 'remove' }],
  nameConnection: [{ t: 'nameConnection', id: connectionId, label: 'Acme' }],
  removeServer: [{ t: 'removeServer', name: 'intranet' }],
  serverLogin: [{ t: 'serverLogin', name: 'intranet', account: 'work' }],
  serverLoginCancel: [{ t: 'serverLoginCancel', name: 'intranet', account: 'work' }],
  serverLogout: [{ t: 'serverLogout', name: 'intranet', account: 'work' }],
  unread: [{ t: 'unread', sessionId }],
  fork: [{ t: 'fork', sessionId, before: 3 }, { t: 'fork', sessionId, before: null }],
  previewRewind: [{ t: 'previewRewind', sessionId, before: 3 }],
  rewind: [{ t: 'rewind', sessionId, before: 3, files: true }],
  undoRewind: [{ t: 'undoRewind', sessionId }],
  retry: [{ t: 'retry', sessionId, model: 'opus' }, { t: 'retry', sessionId }],
  showVersion: [{ t: 'showVersion', sessionId, version: 1 }],
  git: [{ t: 'git', sessionId }],
  gitFiles: Object.values(gitRanges).flat().map((range) => ({ t: 'gitFiles' as const, sessionId, root: cwd, range })),
  gitAct: Object.values(gitActions).flat().map((action) => ({ t: 'gitAct' as const, sessionId, id: 'act-1', action })),
  pr: [{ t: 'pr', sessionId, url: 'https://github.com/acme/app/pull/12', known: true }, { t: 'pr', sessionId, url: 'https://github.com/acme/app/pull/12' }],
  prFiles: [{ t: 'prFiles', sessionId, url: 'https://github.com/acme/app/pull/12' }],
  prAct: Object.values(prActions).flat().map((action) => ({ t: 'prAct' as const, sessionId, url: 'https://github.com/acme/app/pull/12', id: 'act-1', action })),
  installMod: [{ t: 'installMod', entry: 'jira', another: true }, { t: 'installMod', entry: 'jira' }],
  updateMod: [{ t: 'updateMod', id: 'sales' }],
  connectMod: [{ t: 'connectMod', id: 'sales', env: [{ name: 'API_KEY', value: 'made-up' }] }, { t: 'connectMod', id: 'sales', connection: connectionId }],
  disconnectMod: [{ t: 'disconnectMod', id: 'sales' }],
  modCall: [{ t: 'modCall', id: 'sales', call: 'call-1', operation: 'search', args: { query: 'checkout', limit: 10 } }],
  linkTriggerKeys: [{ t: 'linkTriggerKeys', id: triggerId, keys: ['key-1'] }],
  computerForget: [{ t: 'computerForget', bundleId: 'com.example.app' }],
  simulator: [
    { t: 'simulator', sessionId, action: simulatorActions.start[0], all: true }, { t: 'simulator', sessionId, action: simulatorActions.start[1] },
    ...Object.values(simulatorActions).flat().map((action) => ({ t: 'simulator' as const, sessionId, action })),
  ],
  simulatorInput: [
    { t: 'simulatorInput', sessionId, input: simulatorInputs.touch[0], all: true }, { t: 'simulatorInput', sessionId, input: simulatorInputs.touch[0] },
    ...Object.values(simulatorInputs).flat().map((input) => ({ t: 'simulatorInput' as const, sessionId, input })),
  ],
  simulatorApp: [
    { t: 'simulatorApp', sessionId, action: simulatorAppActions.choose[0] }, { t: 'simulatorApp', sessionId, action: simulatorAppActions.choose[1] },
    ...Object.values(simulatorAppActions).flat().map((action) => ({ t: 'simulatorApp' as const, sessionId, action })),
  ],
  simulatorSettings: [
    { t: 'simulatorSettings', sessionId, action: simulatorSettingsActions.read[0] }, { t: 'simulatorSettings', sessionId, action: simulatorSettingsActions.read[1] },
    ...Object.values(simulatorSettingsActions).flat().map((action) => ({ t: 'simulatorSettings' as const, sessionId, action })),
  ],
} satisfies ClientLines;

// ── What the server says ────────────────────────────────────────────────────

const fullSession: Full<SessionInfo> = {
  machine: machineId, ref: 'ref-1', id: sessionId, name: 'Alpha', cwd, model: 'opus', activeModel: 'claude-opus-5', forkOf: otherId, forkAt: 'message-1', claudeVersion: '2.1.337', compacting: 'auto',
  signedOut: true, unread: true, checkpointFrom: 2, leftConversations: [otherId], filesMovedOn: true,
  rewound: { cut: 7, place: { conversationId: otherId, forkOf: otherId, forkAt: 'message-1', resumable: true, agents: { conversations: { codex: 'conversation-1' }, seen: { claude: 3, codex: 5 }, handoff: { from: 'codex', since: null } } }, checkpoint: 2 },
  versions: { shown: 1, list: [{ from: 1, to: 4, model: 'opus', place: { conversationId: otherId, forkOf: otherId, forkAt: 'message-1', resumable: false, agents: { conversations: { codex: 'conversation-1' }, seen: { claude: 3, codex: 5 }, handoff: { from: 'codex', since: null } } }, cut: 9, checkpoint: 1 }] },
  quietFrom: 3, effort: 'high', ultracode: true, fastMode: true, fastModeBlocked: 'cooldown', permissionMode: 'auto', introducedAs: 'Alpha', tags: ['Pro'], suggestedTag: 'Shop',
  title: 'The checkout button', titleDraft: true, named: true, untrusted: true, pending: [{ id: 'pending-1', text: 'A key to give', since: at }], dismissedPending: ['An old line'],
  git: { dirty: 1, unpushed: 2, noUpstream: true, branch: 'os/alpha' },
  pullRequests: [{
    forge: 'github', host: 'github.com', repo: 'acme/app', number: 12, url: 'https://github.com/acme/app/pull/12', title: 'Fix the button', state: 'open', base: 'main', head: 'fix/button',
    checks: 'failure', review: 'changes_requested', conflicts: true, shipped: true, headSha: commit, changesAt: '2027-01-15T10:00:00Z', watched: true, checkedAt: at,
  }],
  repo: { root: cwd, main: cwd, branch: 'main' }, firstMessage: 'Fix the button.', manual: { tags: true, section: true, added: ['Pro'], removed: ['Old'] }, autoTag: 'Shop', resting: true,
  queued: [{ id: 'queued-1', text: 'And the tests.', images: 1, files: 2, handoff: 'claude', relay: { from: 'codex', since: 4 }, quiet: true, keptImages: [`${'a'.repeat(64)}.png`], keptFiles: [`${'d'.repeat(16)}/prices.csv`], sender: { id: otherId, name: 'Tom' }, held: true, steering: true }],
  alwaysAllowed: ['Bash(npm test *)'], steers: true,
  state: 'perm', stateSince: at, busySince: at, remoteSession: 'remote-1', createdAt: at, turns: 3, permissions: [prompt], secrets: ['API_KEY'], inheritedSecrets: ['API_KEY'], project: cwd,
  spawned: true, spawnedBy: otherId, fromRun: true, strictModes: true, restWhenDone: true, hidden: true, subagents: [{ id: 'task-1', name: 'Scout', type: 'general-purpose', task: 'Look around' }],
  workers: [{ id: 'worker-1', name: 'Codex', worker: 'codex', kind: 'review', since: at }], background: [{ id: 'task-2', description: 'npm test', kind: 'shell' }], scheduled: 1,
  pausedUntil: at, pausedCrons: 1, command: 'kit:build', lastMessage: 'Done.', lastWords: 'Done.', result: { text: 'Done.', turn: 3 }, error: 'The process died.', turnFailed: true,
  resumable: true, lastSeq: 42, seenSeq: 40, conversationId: otherId, context: { used: 20_000, max: 200_000 }, agentCostUsd: 0.5,
  cache: {
    requests: [{ at, model: 'claude-opus-5', fast: true, read: 100, write: 10, uncached: 1, output: 50, ttl: '1h', rebuild: 'idle', rebuildUsd: 0.1 }],
    totals: { requests: 1, read: 100, write: 10, uncached: 1, output: 50, rebuilds: 1, rebuildUsd: 0.1 },
  },
  remote: { url: 'https://claude.ai/code/session_abc', state: 'connected' },
  chrome: { url: 'https://example.com/', title: 'Example', at, picture: { name: 'abc.png', url: 'https://example.com/', at } },
  suggestion: 'Run the tests.', accountsBrowser: 'chrome', account: 'work', provider: 'codex', providerConversations: { codex: 'conversation-1' }, providerSeen: { claude: 3, codex: 5 }, providerFork: 'codex',
  providerModels: { codex: 'gpt-5' }, providerOptions: { codex: { effort: 'high' } }, ticket: { key: 'PROJ-3', title: 'Round the total', url: 'https://acme.atlassian.net/browse/PROJ-3' },
  agentOptions: [{ id: 'effort', name: 'Effort', category: 'thought_level', current: 'high', values: [{ id: 'high', name: 'High', description: 'thinks more' }] }],
  commands: [{ name: 'review', description: 'Review the changes', argumentHint: '[branch]', aliases: ['r'] }], limitOrigin: { agent: 'claude', backAt: at }, agentLimits: { codex: at },
  pendingHandoff: { from: 'claude', since: 4 }, pendingSwitch: { to: 'codex', reason: 'limit' }, accountChosen: true,
  worktree: {
    branch: 'os/alpha', base: 'main', root: `${cwd}/.claude/worktrees/alpha`, mainRoot: cwd, home: cwd, status: { ahead: 1, behind: 2, files: 3, dirty: 1, head: commit, localFiles: ['local.sqlite', 'data/'] }, canPr: true, canCheck: true,
    borrowed: true, own: true, settingUp: true, merge: { step: 'failed', problem: { kind: 'overlap', count: 2 }, thenOff: true, queued: true },
  },
  checkout: cwd, toldPlace: cwd, toldSharedBrowser: true, toldChrome: true, toldSecrets: true, toldWorkers: true, toldMods: true, trigger: { id: triggerId, name: 'Nightly', role: 'developer' },
  team: { runId: teamId, teamId, name: 'Build', member: 'm2', agent: 'developer', copy: 2 }, agent: 'developer', runEnd: 'succeeded', role: 'developer', allowedTools: ['Edit'], restrict,
};
const bareSession: Bare<SessionInfo> = {
  id: otherId, name: 'Beta', cwd, model: '', activeModel: '', permissionMode: 'auto', state: 'wait', stateSince: at, createdAt: at, turns: 0, permissions: [], subagents: [], command: '',
  lastMessage: '', resumable: false, lastSeq: 0,
};
const leanSession: SessionInfo = {
  ...bareSession, id: sessionId,
  pullRequests: [{ forge: 'github', host: 'github.com', repo: 'acme/app', number: 1, url: 'https://github.com/acme/app/pull/1', title: 'Draft', state: 'draft', checks: 'none', review: 'none', watched: false, checkedAt: at }],
  repo: { root: cwd, main: cwd }, manual: {}, queued: [{ id: 'queued-1', text: 'And the tests.' }], permissions: [leanPrompt, barePrompt], subagents: [{ id: 'task-1', name: 'Scout', type: 'general-purpose' }],
  background: [{ id: 'task-2', description: 'npm test' }], cache: { requests: [{ at, model: 'claude-opus-5', read: 0, write: 0, uncached: 0, output: 0 }], totals: { requests: 1, read: 0, write: 0, uncached: 0, output: 0, rebuilds: 0, rebuildUsd: 0 } },
  chrome: { url: 'https://example.com/', title: 'Example', at }, agentOptions: [{ id: 'effort', name: 'Effort', current: 'high', values: [{ id: 'high', name: 'High' }] }], commands: [{ name: 'clear' }],
  limitOrigin: { agent: 'codex' }, worktree: { branch: 'os/beta', base: 'main', root: `${cwd}/.claude/worktrees/beta`, mainRoot: cwd, home: cwd }, trigger: { id: triggerId, name: 'Nightly' },
  team: { runId: teamId, teamId, name: 'Build', member: 'lead' }, rewound: { cut: 1, place: { resumable: false } }, versions: { shown: 0, list: [{ from: 1, to: 2, model: '', place: { resumable: false } }] },
};
/** the other ways a merge stands on a branch */
const merges: NonNullable<NonNullable<SessionInfo['worktree']>['merge']>[] = [
  { step: 'asked', retried: true, thenOff: true }, { step: 'failed', problem: { kind: 'dirty', count: 1 } }, { step: 'failed', problem: { kind: 'behind' } },
  { step: 'failed', problem: { kind: 'elsewhere', folder: cwd } }, { step: 'failed', problem: { kind: 'git', text: 'conflict' } }, { step: 'failed', problem: { kind: 'stopped' } },
  { step: 'failed', problem: { kind: 'conflict', files: ['src/app.ts'] }, queued: true }, { step: 'failed', problem: { kind: 'red', code: 1, output: '1 failed' }, queued: true },
  { step: 'failed', problem: { kind: 'noStart', code: 127, output: 'command not found' }, queued: true }, { step: 'failed', problem: { kind: 'timedOut', minutes: 20, output: '' }, queued: true },
  { step: 'failed', problem: { kind: 'noCheck' }, queued: true },
  { step: 'queued', stage: 'waiting', at }, { step: 'queued', stage: 'preparing', at }, { step: 'queued', stage: 'rebasing', at }, { step: 'queued', stage: 'checking', at },
  { step: 'queued', stage: 'landing', at, returns: 1, why: 'conflict' }, { step: 'queued', stage: 'fixing', at, returns: 2, why: 'red' },
];
const mergeSessions: SessionInfo[] = merges.map((merge) => ({ ...bareSession, worktree: { branch: 'os/beta', base: 'main', root: `${cwd}/.claude/worktrees/beta`, mainRoot: cwd, home: cwd, merge } }));

const slash = { name: 'clear', description: 'Start again', argumentHint: '', aliases: ['reset'] };
const claude = { found: true, version: '2.1.337', path: '/usr/local/bin/claude' };
const quota = { fiveHour: 12, resetsAt: 1_800_000_000, windows: [{ name: 'five_hour', utilization: 12, resetsAt: 1_800_000_000 }], seenAt: at };
const bareQuota = { fiveHour: null, resetsAt: null, windows: [{ name: 'seven_day', utilization: 3, resetsAt: null }] };
const model = { value: 'opus', label: 'Opus', description: 'The most capable', efforts: ['low' as const, 'high' as const], fast: true };
const claudeDefaults = { current: fullPreferences.claude, outputStyles: ['default'] };
const workerDetails = { codex: { models: [{ id: 'gpt-5', name: 'GPT-5' }], limits: [{ percent: 40, windowMinutes: 300, resetsAt: at }], plan: 'plus', options: fullSession.agentOptions, signIn: "CODEX_HOME='/tmp/codex' codex login" } };
const limitQuestion = { id: 'limit-1', account: 'work', direction: 'away' as const, resetsAt: at, sessions: [sessionId], answer: 'codex' as const, agent: 'codex' as const };
const browserState = {
  tabs: [{ id: 'tab-1', url: 'https://example.com/', title: 'Example' }], active: 'tab-1', format: 'desktop' as const, size: { width: 1280, height: 720 }, pointer: { x: 10, y: 20, clicks: 1 }, typing: true, password: false, typingChecks: 1,
};
const mod = {
  name: 'Sales', description: 'Today', icon: 'chart' as const, width: 380, height: 320, draft: false, refresh: 300, env: [{ name: 'API_KEY', label: 'The key', url: 'https://example.com/keys', example: 'sk-123', plain: true as const }], trigger: triggerId,
  pipeline: teamId, refreshTrigger: triggerId, id: 'sales', folder: '/home/sam/.open-space/mods/sales', url: 'http://sales.localhost:4849/', version: 3, unread: true, dataAt: at, envSet: ['API_KEY'],
  logo: 'github', catalog: { id: 'sales', version: 2 }, connection: 'jira' as const, banner: true as const, addedAt: at, opened: true, uses: 'gh', connected: true,
  making: { request: 'Today’s sales', at, written: false }, madeIn: 40_000,
};
/** a mod Snowkite ships, told once at the start */
const catalogMod = {
  id: 'jira', version: 1, name: { fr: 'Jira', en: 'Jira' }, description: { fr: 'Les tickets', en: 'The tickets' }, icon: 'ticket' as const, width: 900, height: 600, refresh: 300, connection: 'jira' as const,
  env: [{ name: 'JIRA_SITE', label: { fr: 'Adresse', en: 'Address' }, url: 'https://example.com/keys', example: 'acme.atlassian.net', plain: true as const }],
};
const computer = {
  on: true, phase: 'waiting' as const, app: { bundleId: 'com.example.app', name: 'Example' }, card: { id: 'card-1', app: { bundleId: 'com.example.app', name: 'Example' }, once: true, always: true, session: true, asked: { kind: 'open' as const }, reason: 'new' as const },
  holder: sessionId, hidden: 'password' as const, missing: ['screen' as const], host: 'Snowkite', failure: 'The driver stopped.',
};
const deviceScope = { messages: ['send' as const, 'log' as const], preferences: ['language' as const], full: true as const };
const machine = { id: machineId, name: 'Box', address: 'box.example.ts.net', state: 'online' as const, version: '2.7.1', seenAt: at };
const crew = [{ name: 'Sam', self: true }, { name: 'Robin', self: false }];
const note = { name: 'ideas.md', mtime: at };
const tokens = { input: 1, output: 2, cacheWrite5m: 3, cacheWrite1h: 4, cacheRead: 5 };
const trigger = { ...fullTrigger, id: triggerId, token: 'made-up', createdAt: at };
const bot = { id: botId, kind: 'telegram' as const, name: 'Bot', username: 'made_up_bot', install: 'https://discord.com/oauth2/authorize?client_id=1', chat: 'https://discord.com/users/2', linked: true, linkCode: '123456', allSessions: true, markRelayed: true, model: 'haiku', problem: 'network' as const };
const script = { code: 0, ms: 120, output: 'ok', timedOut: true as const, stopped: true as const };
const team = { ...fullTeam, id: teamId, createdAt: at };

// ── Git, tools and the simulator ──

const gitFile: Full<GitFile> = { path: 'a.ts', status: 'conflict', added: 1, removed: 0, patch: '@@', binary: true, truncated: true, mine: true, by: 'Ana' };
const bareGitFile: Bare<GitFile> = { path: 'a.ts', status: 'modified', added: 1, removed: 0, patch: '', mine: false };
const pilotOptions = { review: true, checks: true, comments: false, conflicts: true, merge: false };
const point = { id: 'p1', path: 'a.ts', line: null, text: 'look', root: cwd };

const gitState: Full<GitState> = {
  repos: [{
    root: cwd, name: 'app', branch: 'fix/button', base: 'main', onBase: false, behind: 1, unpushed: 1, published: true, remote: { host: 'github.com', repo: 'acme/app', path: 'acme/shop/web', forge: 'gitlab' },
    operation: 'cherry-pick', files: [gitFile], more: 0, commits: [{ sha: commit, subject: 'Fix the button', author: 'Sam', at, pushed: false }], reviewed: 'fixed',
    flight: { options: pilotOptions, step: 'review', attempts: 1, costUsd: 0.5, stopped: 'budget', problem: 'Too long.' }, options: pilotOptions,
  }],
  outside: ['/home/sam/notes/a.txt'], points: [point], reviewing: false, fixing: true,
};
const bareGitState: Bare<GitState> = {
  repos: [{ root: cwd, name: 'app', branch: null, base: null, onBase: true, behind: 0, unpushed: 0, published: false, files: [bareGitFile], more: 2, commits: [] }],
  outside: [], points: [{ id: 'p1', path: 'a.ts', line: 3, text: 'look' }], reviewing: true,
};
const leanGitState: GitState = { ...bareGitState, repos: [{ ...bareGitState.repos[0]!, flight: { options: pilotOptions, attempts: 0, costUsd: 0 } }] };

const prDetail: Full<PrDetail> = {
  url: 'https://github.com/acme/app/pull/12', number: 12, host: 'github.com', repo: 'acme/app', title: 'Fix the button', body: 'How to check it.', state: 'open', author: 'sam', viewer: 'sam',
  mine: true, canWrite: true, base: 'main', head: 'fix/button', headSha: commit, conflicts: false, moved: true, computing: false, held: false, needsReview: true,
  checks: [{ name: 'tests', state: 'skipped', url: 'https://example.com/check/1', job: '1', run: '2', redOnBase: true }],
  threads: [{ id: 'T1', path: 'a.ts', line: 3, side: 'old', resolved: false, outdated: true, trusted: true, url: 'https://example.com/thread/1', comments: [{ id: 1, author: 'robin', bot: true, body: 'Look.', at }] }],
  reviewers: [{ login: 'robin', state: 'changes_requested' }], methods: ['squash', 'merge', 'rebase'], added: 1, removed: 2, files: 3, root: cwd, readAt: at,
};
const barePrDetail: Bare<PrDetail> = {
  url: 'https://github.com/acme/app/pull/12', number: 12, host: 'github.com', repo: 'acme/app', title: 'Fix the button', body: '', state: 'draft', author: 'sam', viewer: 'sam',
  mine: false, canWrite: false, base: 'main', head: 'fix/button', headSha: commit, conflicts: true, computing: true, held: true, needsReview: false,
  checks: [{ name: 'tests', state: 'pending' }], threads: [{ id: 'T1', path: '', line: null, side: 'new', resolved: true, trusted: false, comments: [{ id: 1, author: 'robin', body: 'Look.', at }] }],
  reviewers: [], methods: [], added: 0, removed: 0, files: 0, root: null, readAt: at,
};
const prPilot: Full<PrPilot> = {
  mode: 'auto', options: pilotOptions, attempts: 1, costUsd: 0.5, stopped: 'moved', problem: 'Someone else pushed.',
  verdicts: { T1: { verdict: 'ask', title: 'Which one?', reason: 'Two ways.', reply: 'Which?', options: ['a'], heard: 1 } }, choices: { T1: 'a' }, busy: 'triage',
  fix: { status: 'ready', items: ['T1'], from: commit, at, replies: { T1: 'done' }, commits: [commit], files: 1, auto: true },
  points: [point], heads: [commit], method: 'rebase', toldReady: commit,
};
const barePrPilot: Bare<PrPilot> = { mode: 'manual', options: pilotOptions, attempts: 0, costUsd: 0, verdicts: { T1: { verdict: 'fix', heard: 1 } }, choices: {}, heads: [] };
const leanPrPilot: PrPilot = { ...barePrPilot, fix: { status: 'working', items: [], from: commit, at, replies: {} }, points: [{ id: 'p1', path: 'a.ts', line: 3, text: 'look' }] };

const toolsState: Full<ToolsState> = {
  servers: [{ name: 'linear', kind: 'remote', tool: 'linear', logo: 'linear', keyed: true, accounts: { '': { status: null, busy: 'login', problem: 'noSignIn' } } }],
  connected: [{ name: 'linear', tool: 'linear', logo: 'linear', connections: [{ id: connectionId, label: 'Acme', status: 'signedOut', problem: 'keyNeeded', place: 'example.com', way: 'key', waiting: { link: null } }] }],
  working: ['intranet'], found: [{ from: 'codex', name: 'notes', kind: 'local', tool: null, logo: 'notion' }],
};
const bareToolsState: Bare<ToolsState> = {
  servers: [{ name: 'intranet', kind: 'local', tool: null, accounts: { work: { status: 'connected' } } }],
  connected: [{ name: 'intranet', tool: null, connections: [{ id: connectionId, label: '', status: 'connected' }] }], working: [],
};

const simulator: Full<SimulatorState> = {
  udid: 'avd:Pixel', name: 'Pixel', version: 'Android 16', platform: 'android', family: 'iphone', phase: 'failed', step: 'boot', since: at, owned: true,
  failure: { reason: 'timeout', detail: 'No answer.' }, orientation: 'landscape_left', fold: 'book', size: { width: 1080, height: 2400 }, pointer: { x: 0.5, y: 0.5, touches: 1 },
  act: 'screenshot', film: { phase: 'ending', since: at }, video: { id: 'video-1', ms: 1200, size: 1024 },
};
const bareSimulator: Bare<SimulatorState> = {
  udid: 'avd:Pixel', name: 'Pixel', version: 'Android 16', family: 'ipad', phase: 'starting', step: 'picture', since: at, owned: false, orientation: 'portrait',
  size: null, pointer: null, act: null, film: null, video: null,
};

const simulatorApp: Full<SimulatorApp> = {
  apps: [{ id: '.:app', name: 'app', kind: 'react-native' }], chosen: '.:app', configuration: 'Release', bundleId: 'com.example.app', relaunch: true, outdated: false,
  phase: 'launching', step: 'pods', file: 'a.swift', since: at, built: 2, usual: { ms: 1000, built: 2, whole: true }, took: 0, failure: 'modules',
  errors: [{ file: 'a.swift', line: 1, message: 'Missing.', code: 'E1' }], output: 'failed', metro: 'theirs', beside: { 'avd:Pixel': 'crashed' }, warned: 0, failed: 0,
};
const bareSimulatorApp: Bare<SimulatorApp> = {
  apps: [], chosen: null, configuration: 'Debug', bundleId: null, relaunch: false, outdated: true, phase: 'idle', step: null, file: '', since: at, took: 0, failure: null,
  errors: [], output: '', metro: null, beside: {}, warned: 0, failed: 0,
};

const simulatorSettings: Full<SimulatorSettings> = {
  appearance: 'dark', contrast: true, textSize: 'accessibility-large', sizes: ['small', 'large'], place: 'City Run', bundleId: 'com.example.app',
  permissions: {
    photos: 'granted', location: 'denied', contacts: 'ask', calendar: 'ask', reminders: 'ask', microphone: 'ask', motion: 'ask', 'media-library': 'ask', camera: 'granted',
    notifications: 'denied',
  },
};
const bareSimulatorSettings: Bare<SimulatorSettings> = { appearance: null, contrast: null, textSize: null, place: null, bundleId: null, permissions: null };

const element = { type: 'Button', role: 'button', label: 'Go', value: '', named: true, enabled: true, x: 0.1, y: 0.2, width: 0.3, height: 0.4 };

type Tab = Extract<Said<'terminalOpened'>, { terminalId: string }>;

type ServerLines = {
  [T in Exclude<ServerMessage['t'], 'ev' | 'terminalOpened' | 'inspection' | 'appUpdate' | 'claudeUpdate'>]: Lines<Said<T>>;
} & {
  ev: Said<'ev'>[];
  /** its tab, or why none was opened */
  terminalOpened: [Full<Tab>, Bare<Tab>, ...Lines<Extract<Said<'terminalOpened'>, { error: string }>>];
  inspection: Said<'inspection'>[];
  appUpdate: Said<'appUpdate'>[];
  claudeUpdate: Said<'claudeUpdate'>[];
};

const inspections = {
  mcp: [
    { view: 'mcp', servers: [{ name: 'tracker', state: 'failed', source: 'project', transport: 'http', tools: 0, error: 'no answer' }] },
    { view: 'mcp', servers: [{ name: 'tracker', state: 'connected', source: 'user', transport: 'stdio', tools: 3 }] },
  ],
  context: [{ view: 'context', usage: { model: 'claude-opus-5', used: 100, max: 200_000, categories: [{ name: 'Messages', tokens: 100, kind: 'used' }], memoryFiles: [{ path: `${cwd}/CLAUDE.md`, kind: 'project', tokens: 10 }], autoCompactAt: null } }],
  usage: [{
    view: 'usage',
    report: {
      plan: 'max', limits: [{ kind: 'weeklyModel', model: 'Opus', percent: 40, resetsAt: at }], session: { costUsd: 1.5, durationMs: 1000, apiMs: 500, linesAdded: 10, linesRemoved: 2 },
      week: { requests: 10, sessions: 2, skills: [{ name: 'deploy', percent: 1 }], agents: [{ name: 'developer', percent: 2 }], mcpServers: [{ name: 'tracker', percent: 3 }] },
    },
  }, {
    view: 'usage',
    report: { plan: '', limits: [{ kind: 'session', percent: 0, resetsAt: null }], session: { costUsd: 0, durationMs: 0, apiMs: 0, linesAdded: 0, linesRemoved: 0 }, week: null },
  }],
} satisfies { [V in Said<'inspection'>['inspection']['view']]: Extract<Said<'inspection'>['inspection'], { view: V }>[] };

const appUpdates = {
  checking: [{ state: 'checking' }], upToDate: [{ state: 'upToDate' }], failed: [{ state: 'failed', text: 'No network.' }],
  downloading: [{ state: 'downloading', version: '2.8.0', percent: 40 }], ready: [{ state: 'ready', version: '2.8.0' }],
} satisfies Variants<Said<'appUpdate'>['update'], 'state'>;

const claudeUpdates = {
  checking: [{ state: 'checking' }], upToDate: [{ state: 'upToDate', version: '2.1.337' }], updated: [{ state: 'updated', from: '2.1.336', version: '2.1.337' }], failed: [{ state: 'failed', text: 'No network.' }],
} satisfies Variants<Said<'claudeUpdate'>['update'], 'state'>;

const hello: Full<Said<'hello'>> = {
  modCatalog: [catalogMod], simulators: { [sessionId]: simulator }, simulatorApps: { [sessionId]: simulatorApp }, simulatorSupport: 'ready', androidSupport: 'ready', iosFolders: [cwd],
  t: 'hello', machine: machineId, claude, roots: ['/home/sam/work'], sessions: [fullSession, bareSession, ...mergeSessions] as Full<SessionInfo>[], commands: [slash],
  folderCommands: { [cwd]: [slash] }, models: [model], quota, build: 'build-1', absence: { from: at, to: at }, activeAt: at, capabilities: ['made-up'], crew, preferences: fullPreferences,
  onboarded: true, rootsLocked: false, claudeDefaults, appUpdate: { state: 'ready', version: '2.8.0' }, workerStatus: { codex: 'ready', gemini: 'signedOut' }, workerDetails,
  catalogFound: ['acme'], needsNode: ['codex', 'browser'], limitQuestions: [limitQuestion], browsers: { [sessionId]: browserState }, browserAvailable: true,
  machines: [{ ...machine, sessions: [fullSession] }], mods: [mod], editors: [{ id: 'vscode', name: 'VS Code' }], computers: { [sessionId]: computer }, computerSupport: 'yes',
  version: '2.7.1', boot: 'boot-1', device: { id: deviceId, name: 'Phone', scope: deviceScope, push: { key: 'made-up', on: true } },
};
const bareHello: Bare<Said<'hello'>> = {
  t: 'hello', claude: { found: false }, roots: [], sessions: [], commands: [], folderCommands: {}, models: [], quota: null, build: 'build-1', crew: [], preferences: barePreferences,
  onboarded: false, rootsLocked: false, claudeDefaults: { current: {}, outputStyles: [] }, appUpdate: null, browsers: {}, browserAvailable: false,
};

/** what a hello may hold, each optional object with its own optional fields left out */
const leanHello: Said<'hello'> = {
  ...bareHello, sessions: [leanSession], commands: [{ name: 'clear' }], folderCommands: { [cwd]: [{ name: 'clear' }] }, models: [{ value: 'default', label: 'Default', efforts: [] }],
  quota: bareQuota, crew: [{ name: 'Robin' }], workerDetails: { codex: { models: [], limits: [] } }, limitQuestions: [{ id: 'limit-2', account: '', direction: 'back', resetsAt: null, sessions: [] }],
  machines: [{ id: machineId, name: 'Box', state: 'offline', sessions: [] }], computers: { [sessionId]: { on: false, phase: 'off', app: null, card: null, holder: null, hidden: null, missing: [], host: 'Snowkite' } },
  device: { id: deviceId, name: 'Phone', scope: { messages: [], preferences: [] } },
  simulators: { [sessionId]: bareSimulator }, simulatorApps: { [sessionId]: bareSimulatorApp }, modCatalog: [],
  // a linked device never sees the line that launches an added agent
  preferences: { ...barePreferences, agents: [{ id: 'acp-acme', name: 'Acme', on: true, model: '' }] },
};

const account = {
  loggedIn: true, email: 'sam@example.com', org: 'Acme', orgId: 'org-1', plan: 'max', via: 'claude.ai', signedInUntil: '2027-01-01', busy: 'login' as const, failed: 'No network.',
};
const api = { provider: 'bedrock' as const, url: '', region: 'us-east-1', models: { opus: 'big', sonnet: 'medium', haiku: 'small' }, budget: 20 };
const conversation = { id: otherId, title: 'The button', preview: 'Fix the button.', updatedAt: at, name: 'Alpha', tags: ['Pro'], archived: true, match: { text: 'the button', start: 4, length: 6 }, cwd, provider: 'codex' as const };
const branchRow = { branch: 'os/alpha', folder: cwd, base: 'main', name: 'Alpha', conversation: sessionId, at, head: commit, ahead: 1, dirty: 0, localFiles: ['local.sqlite'], unread: true as const, merged: false, claude: false, inUse: true as const };
const run = { id: runId, sessionId: otherId, cwd, status: 'running' as const, pid: null, startedAt: at, endedAt: null, role: 'developer', task: 'Build' };

const server = {
  machines: [
    { t: 'machines', machine: machineId, machines: [{ ...machine }], linking: { code: '123-456', error: 'No answer.' } },
    { t: 'machines', machines: [{ id: machineId, name: 'Box', state: 'offline' }], linking: null },
    { t: 'machines', machines: [], linking: {} },
  ],
  machine: [
    {
      t: 'machine', machine: machineId, id: machineId, sessions: [fullSession],
      hello: {
        models: [model], commands: [slash], folderCommands: { [cwd]: [slash] }, roots: ['/home/sam/work'], quota, claude, preferences: fullPreferences, workerStatus: { codex: 'ready' }, needsNode: ['browser'],
        workerDetails, browserAvailable: true, browsers: { [sessionId]: browserState }, device: { scope: deviceScope },
      },
    },
    {
      t: 'machine', id: machineId, sessions: [],
      hello: { models: [], commands: [], folderCommands: {}, roots: [], quota: null, claude: { found: false }, preferences: barePreferences, browserAvailable: false, browsers: {}, device: { scope: { messages: [], preferences: [] } } },
    },
  ],
  hello: [hello, bareHello, leanHello],
  workerStatus: [{ t: 'workerStatus', machine: machineId, workers: { codex: 'ready' }, details: workerDetails, catalogFound: ['acme'], needsNode: ['codex'] }, { t: 'workerStatus', workers: {} }],
  limitQuestions: [
    { t: 'limitQuestions', machine: machineId, questions: [limitQuestion] },
    { t: 'limitQuestions', questions: [{ id: 'limit-2', account: '', direction: 'back', resetsAt: null, sessions: [] }] },
  ],
  absence: [{ t: 'absence', machine: machineId, absence: { from: at, to: at } }, { t: 'absence', absence: { from: at, to: at } }],
  took: [{ t: 'took', machine: machineId, mid: sessionId }, { t: 'took', mid: sessionId }],
  coming: [{ t: 'coming', machine: machineId, bytes: 120_000 }, { t: 'coming', bytes: 120_000 }],
  deviceScope: [{ t: 'deviceScope', machine: machineId, scope: deviceScope }, { t: 'deviceScope', scope: { messages: [], preferences: [] } }],
  push: [{ t: 'push', machine: machineId, on: true }, { t: 'push', on: false }],
  trustNeeded: [
    { t: 'trustNeeded', machine: machineId, cwd, code: { hooks: ['Stop : ./done.sh'], mcpServers: ['tracker : npx tracker'], settings: ['apiKeyHelper'], instructions: true } },
    { t: 'trustNeeded', cwd, code: { hooks: [], mcpServers: [], settings: [], instructions: false } },
  ],
  preferences: [
    { t: 'preferences', machine: machineId, preferences: fullPreferences, roots: ['/home/sam/work'], onboarded: true, claudeDefaults },
    { t: 'preferences', preferences: barePreferences, roots: [], onboarded: false, claudeDefaults: { current: {}, outputStyles: [] } },
  ],
  rootSuggestions: [{ t: 'rootSuggestions', machine: machineId, suggestions: [{ path: '/home/sam/work', projects: 3 }] }, { t: 'rootSuggestions', suggestions: [{ path: '/', projects: -1 }] }],
  otherApps: [
    {
      t: 'otherApps', machine: machineId, apps: [{ id: 'vscode', name: 'VS Code', projects: ['/home/sam/work/app'], theme: { name: 'Night Owl', text: '{}' } }],
      conversations: { claude: 3, codex: 1 }, recent: [],
    },
    { t: 'otherApps', apps: [{ id: 'orca', name: 'Orca', projects: [] }], conversations: { claude: 0, codex: 0 }, recent: [] },
  ],
  setup: [{ t: 'setup', machine: machineId, git: '2.50.0', agents: { codex: { version: '1.2.3', updates: true } } }, { t: 'setup', git: null }],
  forges: [
    { t: 'forges', machine: machineId, forges: [{ forge: 'github', cli: 'gh', version: '2.105.0', accounts: [{ host: 'github.com', user: 'sam' }], error: 'signed out' }] },
    { t: 'forges', forges: [{ forge: 'gitea', cli: 'gt', accounts: [] }] },
  ],
  terminals: [{ t: 'terminals', machine: machineId, choices: [{ id: 'git-bash', name: 'Git Bash', path: 'C:\\Git\\bin\\bash.exe' }] }, { t: 'terminals', choices: [] }],
  terminalTabs: [
    { t: 'terminalTabs', machine: machineId, available: true, tabs: [{ id: terminalId, sessionId, title: 'zsh', exitCode: 1, shell: 'posix', run: 'dev' }] },
    { t: 'terminalTabs', available: false, tabs: [{ id: terminalId, sessionId, title: 'zsh' }] },
  ],
  pointedElement: [
    { t: 'pointedElement', machine: machineId, sessionId, lane: 0, pick: true, element: { label: 'button#pay', box: { x: 0.1, y: 0.2, width: 0.3, height: 0.05 }, text: 'An element', picture: 'aGVsbG8=' } },
    { t: 'pointedElement', sessionId, lane: 0, pick: false, element: null },
  ],
  projectCommands: [{ t: 'projectCommands', machine: machineId, sessionId, commands: [{ name: 'dev', command: 'npm run dev' }] }, { t: 'projectCommands', sessionId, commands: [{ name: 'dev', command: 'npm run dev' }] }],
  devServers: [{ t: 'devServers', machine: machineId, servers: [{ sessionId, port: 5173, name: 'dev', taskId: 'b1' }] }, { t: 'devServers', servers: [{ sessionId, port: 8000, name: 'python3' }] }],
  terminalOpened: [
    { t: 'terminalOpened', machine: machineId, requestId, terminalId }, { t: 'terminalOpened', requestId, terminalId },
    { t: 'terminalOpened', machine: machineId, requestId, error: 'No terminal here.' }, { t: 'terminalOpened', requestId, error: 'No terminal here.' },
  ],
  terminalOutput: [{ t: 'terminalOutput', machine: machineId, terminalId, data: '\u001B[32m$\u001B[0m ', replay: true }, { t: 'terminalOutput', terminalId, data: 'app\r\n' }],
  crew: [{ t: 'crew', machine: machineId, crew }, { t: 'crew', crew: [{ name: 'Sam' }] }],
  agents: [
    { t: 'agents', machine: machineId, agents: [{ id: 'developer', name: 'Pico', role: 'Developer', prompt: 'Build.', model: '', effort: '', skills: ['deploy'], preset: true, modified: false }] },
    { t: 'agents', agents: [] },
  ],
  conversations: [
    { t: 'conversations', machine: machineId, cwd, query: 'button', everywhere: true, conversations: [conversation] },
    { t: 'conversations', cwd, conversations: [{ id: otherId, title: 'The button', preview: '', updatedAt: at }] },
  ],
  startPoints: [
    {
      t: 'startPoints', machine: machineId, cwd, points: {
        worktrees: [{ folder: `${cwd}-pay`, branch: 'pay' }], remote: ['next'], repo: 'acme/web', why: 'gh said no',
        pulls: [{ number: 12, title: 'Round the total', url: 'https://github.com/acme/web/pull/12', author: 'lea' }],
        issues: [{ number: 7, title: 'Export is slow', url: 'https://github.com/acme/web/issues/7', author: 'sam' }],
      },
    },
    { t: 'startPoints', cwd, points: { worktrees: [], remote: [], pulls: [], issues: [] } },
  ],
  folderInfo: [
    { t: 'folderInfo', machine: machineId, cwd, repo: { root: cwd, sub: '', branch: 'main', branches: ['main', 'os/alpha'], dirty: 1, merged: 3, project: { provider: 'codex', model: 'gpt-6', permissionMode: 'manual', isolate: true } } },
    { t: 'folderInfo', cwd, repo: null },
  ],
  branches: [
    { t: 'branches', machine: machineId, cwd, root: cwd, branches: [branchRow], failed: ['os/beta'] },
    { t: 'branches', cwd, root: cwd, branches: [{ branch: '', folder: null, base: 'main', at, head: commit, ahead: 0, dirty: 0, merged: true, claude: true }] },
  ],
  session: [{ t: 'session', machine: machineId, session: fullSession }, { t: 'session', session: bareSession }, { t: 'session', session: leanSession }],
  forgotten: [{ t: 'forgotten', machine: machineId, sessionId }, { t: 'forgotten', sessionId }],
  ev: [
    ...allEvents.map((ev, index) => ({ t: 'ev' as const, sessionId, seq: index + 1, at, ev }) as Bare<Said<'ev'>>),
    { t: 'ev', machine: machineId, sessionId, seq: 1, at, ev: events.start[0] },
  ],
  aside: [
    { t: 'aside', machine: machineId, sessionId, aside: { question: 'Why?', answer: 'Because.', state: 'answered', earlier: [{ question: 'What?', answer: 'This.' }] } },
    { t: 'aside', sessionId, aside: null },
    { t: 'aside', sessionId, aside: { question: 'Why?', answer: '', state: 'asking' } },
  ],
  partial: [{ t: 'partial', machine: machineId, sessionId, who: 'chef', text: 'Still writing' }, { t: 'partial', sessionId, who: 'chef', text: 'Still writing' }],
  log: [{ t: 'log', machine: machineId, sessionId, events: logged, truncated: true, before: 900 }, { t: 'log', sessionId, events: [], truncated: false }],
  commands: [{ t: 'commands', machine: machineId, commands: [slash] }, { t: 'commands', commands: [{ name: 'clear' }] }],
  folderCommands: [{ t: 'folderCommands', machine: machineId, cwd, commands: [slash] }, { t: 'folderCommands', cwd, commands: [] }],
  models: [{ t: 'models', machine: machineId, models: [model] }, { t: 'models', models: [{ value: 'default', label: 'Default', efforts: [] }] }],
  directories: [{ t: 'directories', machine: machineId, directories: [cwd] }, { t: 'directories', directories: [] }],
  claude: [{ t: 'claude', machine: machineId, claude }, { t: 'claude', claude: { found: false } }],
  claudeUpdate: Object.values(claudeUpdates).flat().map((update, index) => ({ t: 'claudeUpdate' as const, ...(index === 0 ? { machine: machineId } : {}), update })),
  agentUpdate: [
    { t: 'agentUpdate', machine: machineId, cli: 'codex', update: { state: 'updated', from: '1.2.3', version: '1.3.0' } },
    { t: 'agentUpdate', cli: 'codex', update: { state: 'checking' } },
  ],
  claudeAccount: [{ t: 'claudeAccount', machine: machineId, account }, { t: 'claudeAccount', account: { loggedIn: false } }],
  accounts: [
    {
      t: 'accounts', machine: machineId,
      accounts: [{ ...account, expired: true as const, id: 'work', name: 'Work', quota, api, spent: 3.5, uncounted: ['some-model'], pinnedEmail: 'sam@example.com', color: 'violet' }],
    },
    { t: 'accounts', accounts: [{ loggedIn: false, id: '', name: 'Main', quota: bareQuota }] },
  ],
  appUpdate: Object.values(appUpdates).flat().map((update, index) => ({ t: 'appUpdate' as const, ...(index === 0 ? { machine: machineId } : {}), update })),
  changes: [
    { t: 'changes', machine: machineId, sessionId, changes: { files: [{ path: 'a.png', status: 'modified', added: 0, removed: 0, patch: '', binary: true, truncated: true }], added: 0, removed: 0, touched: 1 } },
    { t: 'changes', sessionId, changes: { files: [{ path: 'src/a.ts', status: 'added', added: 1, removed: 0, patch: '@@ -0,0 +1 @@\n+export {};' }], added: 1, removed: 0, touched: 1 } },
  ],
  folder: [
    { t: 'folder', machine: machineId, sessionId, folder: '', entries: [{ name: 'src', folder: true }, { name: 'a.ts', folder: false }] },
    { t: 'folder', sessionId, folder: 'gone', entries: null },
  ],
  file: [
    { t: 'file', machine: machineId, sessionId, file: { path: 'big.bin', text: null, unreadable: 'tooBig', notUtf8: true, version: '', size: 3_000_000 }, outcome: 'read' },
    { t: 'file', sessionId, file: { path: 'src/a.ts', text: 'export {};\n', version }, outcome: 'saved' },
  ],
  inspection: Object.values(inspections).flat().map((inspection, index) => ({ t: 'inspection' as const, ...(index === 0 ? { machine: machineId } : {}), sessionId, inspection })),
  quota: [{ t: 'quota', machine: machineId, quota }, { t: 'quota', quota: bareQuota }],
  notes: [{ t: 'notes', machine: machineId, folder: '/home/sam/Journal', files: [note] }, { t: 'notes', folder: '/home/sam/Journal', files: [] }],
  note: [
    { t: 'note', machine: machineId, note: { ...note, text: '# Ideas\n', version }, outcome: 'conflict' },
    { t: 'note', note: { ...note, text: '', version }, outcome: 'read' },
  ],
  noteMatches: [
    { t: 'noteMatches', machine: machineId, query: 'plan', matches: [{ name: 'ideas.md', count: 2, excerpt: 'a plan' }] },
    { t: 'noteMatches', query: 'plan', matches: [] },
  ],
  automata: [
    { t: 'automata', machine: machineId, state: { folder: 'ok', running: [run], recent: [{ ...run, status: 'done', pid: 123, endedAt: at }], roles: [{ name: 'developer', description: 'Builds', model: 'opus' }], agents: { [runId]: [{ id: 'task-1', role: 'developer', task: 'Look' }] } } },
    { t: 'automata', state: { folder: 'off', running: [], recent: [], roles: [], agents: {} } },
  ],
  automatonLog: [{ t: 'automatonLog', machine: machineId, runId, events: logged, truncated: true }, { t: 'automatonLog', runId, events: [], truncated: false }],
  automatonEvents: [{ t: 'automatonEvents', machine: machineId, runId, events: logged }, { t: 'automatonEvents', runId, events: [] }],
  triggers: [
    {
      t: 'triggers', machine: machineId,
      state: {
        triggers: [trigger],
        runs: [{ id: 'fire-1', triggerId, at, source: 'webhook', outcome: 'started', sessionId, error: 'No place.', end: 'capped', told: true, places: 8, script, times: 2 }],
        messengers: [bot], keys: { [triggerId]: ['API_KEY'] }, links: { [triggerId]: [{ name: 'API_KEY', scope: 'project', project: cwd, problem: 'otherProject' }] }, projects: { [triggerId]: cwd }, hookBase: 'http://127.0.0.1:4849/hooks', hooksPort: 4849, externalMcp: 'http://127.0.0.1:4848/mcp/external/made-up',
        history: {
          [triggerId]: [
            { at, by: { kind: 'session', name: 'Alpha' }, input: fullTrigger }, { at, by: { kind: 'messenger', name: 'Bot' }, input: fullTrigger },
            { at, by: { kind: 'external' }, input: fullTrigger }, { at, by: { kind: 'page' }, input: fullTrigger }, { at, by: { kind: 'restore' }, input: fullTrigger },
          ],
        },
        deleted: [{ at, by: { kind: 'page' }, trigger: { ...fullTrigger, id: 'trigger02', createdAt: at } }],
      },
    },
    { t: 'triggers', state: { triggers: [], runs: [{ id: 'fire-2', triggerId, at, source: 'cron', outcome: 'skipped' }], messengers: [], keys: {}, links: {}, projects: {}, hookBase: '', hooksPort: null, externalMcp: null, history: {}, deleted: [] } },
    {
      t: 'triggers',
      state: {
        triggers: [{ ...leanTrigger, id: 'trigger03', token: 'made-up', createdAt: at }], runs: [{ id: 'fire-3', triggerId, at, source: 'manual', outcome: 'script', script: { code: null, ms: 0, output: '' } }],
        messengers: [], keys: {}, links: { [triggerId]: [{ name: 'API_KEY', scope: 'all' }] }, projects: {}, hookBase: '', hooksPort: null, externalMcp: null, history: {}, deleted: [],
      },
    },
  ],
  teams: [
    {
      t: 'teams', machine: machineId,
      state: {
        teams: [team],
        runs: [{
          id: teamId, teamId, teamName: 'Build', leadName: 'Robin', at, task: 'Fix the button.', leadSessionId: sessionId, account: 'work', spawned: 'close',
          members: [{ memberId: 'm2', name: 'Kim', step: 'blocked', sessionId: otherId, approved: true, error: 'No place.', sentBack: 1, blockedAgain: true, returnTo: 'lead', takesBack: ['m1'], blocked: ['A key to give'], verdict: 'ko', reason: 'Red tests.', readyAt: at, startedAt: at, late: true, nudged: true, script, skipped: true, redo: ['m3'], kos: 2 }],
          error: 'No folder.', ended: true, reopened: true, auto: true, halted: true, cut: ['lead'],
          crew: {
            cwd, permissionMode: 'auto', language: 'en', lead, members: members as Full<TeamMember>[],
            agents: { m2: { name: 'Developer', role: 'developer', prompt: 'Build.', skills: ['deploy'], model: 'opus', effort: 'high' } },
          },
          feed: [{
            id: 1, at, kind: 'say', from: 'm2', text: 'Done.', members: ['m3'], files: [sentFile],
            result: { title: 'The button', labels: ['Before'], checks: [{ command: 'npm test', label: 'Tests', status: 'passed', output: { lines: ['ok'], total: 1, read: true, image: 'abc.png', end: ['done'], tests: { passed: 3, failed: 0 } }, fixed: true }] },
            generated: { by: 'codex', prompt: 'a cat', width: 512, height: 512, run: 'image-1' }, page: { title: 'Page', url: 'https://claude.ai/code/artifact/abc', stored: 'abc.html', bundle: 'abc' },
            images: ['abc.png'], uploads: [{ id: upload, name: 'notes.txt', size: 12 }], cut: true,
          }],
          replyDue: ['m2'], spoke: ['m2'], updated: ['m2'], askedBy: { m2: 'lead' }, chatter: 2, tags: ['Shop'], manual: { tags: true, section: true, added: ['Shop'], removed: ['Old'] },
        }],
      },
    },
    { t: 'teams', state: { teams: [], runs: [{ id: teamId, teamId, teamName: 'Build', at, task: '', members: [{ memberId: 'm1', step: 'waiting' }] }] } },
    {
      t: 'teams',
      state: {
        teams: [{ ...leanTeam, id: 'team0002', createdAt: at }],
        runs: [{ id: 'team0002', teamId: 'team0002', teamName: 'Small', at, task: '', members: [{ memberId: 'm1', step: 'failed', script: { code: 1, ms: 5, output: '' } }], feed: [{ id: 1, at, kind: 'halted' }, { id: 2, at, kind: 'say', result: { title: 'The tests', labels: [], checks: [{ command: 'npm test', status: 'stale', output: { lines: [], total: 0 } }] }, generated: { by: 'codex', prompt: 'a cat' } }], manual: {} }],
      },
    },
  ],
  teamError: [{ t: 'teamError', machine: machineId, error: 'cycle' }, { t: 'teamError', error: 'cycle' }],
  keys: [
    {
      t: 'keys', machine: machineId,
      state: {
        storage: 'keychain', keys: [{ id: 'key-1', name: 'API_KEY', scope: 'project', owner: cwd, usedIn: ['app'], triggers: [triggerId], unreadable: true, unsaved: true, lastUsed: { at, by: 'Alpha' } }],
        trashedMods: { sales: 'Sales' }, unreachable: { triggers: { [triggerId]: ['API_KEY'] }, mods: { sales: ['API_KEY'] } },
      },
    },
    { t: 'keys', state: { storage: 'memory', keys: [{ id: 'key-2', name: 'API_KEY', scope: 'all', usedIn: [] }] } },
  ],
  triggerError: [{ t: 'triggerError', machine: machineId, error: 'cron' }, { t: 'triggerError', error: 'cron' }],
  agentRoles: [{ t: 'agentRoles', machine: machineId, cwd, roles: [{ name: 'developer', description: 'Builds', model: '' }] }, { t: 'agentRoles', cwd, roles: [] }],
  searchResults: [
    { t: 'searchResults', machine: machineId, id: 1, query: 'button', hits: [{ sessionId, seq: 2, at, who: 'agent', snippet: 'the button', start: 4, length: 6 }] },
    { t: 'searchResults', id: 1, query: 'button', hits: [] },
  ],
  paths: [{ t: 'paths', machine: machineId, id: 1, query: 'app', paths: [{ path: 'src/app.ts', folder: false }] }, { t: 'paths', id: 1, query: 'app', paths: [] }],
  textFound: [
    { t: 'textFound', machine: machineId, id: 1, sessionId, query: 'total', matches: [{ path: 'src/app.ts', line: 12, text: 'const total = 1;', start: 6, length: 5 }], more: true },
    { t: 'textFound', id: 1, sessionId, query: 'total', matches: [], more: false },
  ],
  costs: [
    {
      t: 'costs', machine: machineId,
      report: {
        generatedAt: at, scanning: false, models: [{ day: '2027-01-15', model: 'claude-opus-5', fast: true, tokens, turns: 2 }],
        projects: [{ day: '2027-01-15', project: cwd, model: 'claude-opus-5', fast: true, tokens }], recent: [{ hour: at, project: cwd, model: 'claude-opus-5', fast: true, tokens, turns: 1 }],
        hours: [{ day: '2027-01-15', hour: 10, minutes: 30 }], conversations: [{ id: sessionId, project: cwd, start: at, end: at, minutes: 5, days: ['2027-01-15'] }],
        rebuilds: [{ day: '2027-01-15', project: cwd, model: 'claude-opus-5', count: 1, usd: 0.2 }],
        agents: [{ hour: at, provider: 'codex', model: 'gpt-5', project: cwd, turns: 1, tokens: 100, costUsd: 0.1 }],
      },
    },
    { t: 'costs', report: { generatedAt: at, scanning: true, models: [], projects: [], hours: [], conversations: [] } },
    {
      t: 'costs',
      report: {
        generatedAt: at, scanning: false, models: [{ day: '2027-01-15', model: 'claude-opus-5', tokens, turns: 1 }], projects: [{ day: '2027-01-15', project: cwd, model: 'claude-opus-5', tokens }],
        recent: [{ hour: at, project: cwd, model: 'claude-opus-5', tokens, turns: 1 }], hours: [], conversations: [], agents: [{ hour: at, provider: 'codex', model: 'gpt-5', project: cwd, turns: 1 }],
      },
    },
  ],
  mods: [{ t: 'mods', machine: machineId, mods: [mod] }, { t: 'mods', mods: [] }],
  modCreated: [{ t: 'modCreated', machine: machineId, id: 'sales', sessionId }, { t: 'modCreated', id: 'sales', sessionId }],
  modEnv: [{ t: 'modEnv', machine: machineId, id: 'sales', env: { API_KEY: 'made-up' } }, { t: 'modEnv', id: 'sales', env: {} }],
  modStore: [{ t: 'modStore', machine: machineId, id: 'sales', name: 'totals', value: { today: 3 } }, { t: 'modStore', id: 'sales', name: 'totals', value: null }],
  toast: [{ t: 'toast', machine: machineId, kind: 'error', text: 'No such folder.', ref: 'ref-1', back: [{ sessionId, text: 'hello' }] }, { t: 'toast', kind: 'info', text: 'Saved.' }],
  memory: [{ t: 'memory', machine: machineId, projects: ['/home/sam/work/app'], project: '/home/sam/work/app', notes: [{ name: 'stop.md', title: 'Stop', description: 'By its port', agent: 'codex', at }] }, { t: 'memory', projects: [], project: null, notes: [] }],
  memoryNote: [{ t: 'memoryNote', machine: machineId, project: '/home/sam/work/app', name: 'stop.md', text: 'By its port.' }, { t: 'memoryNote', project: '/home/sam/work/app', name: 'stop.md', text: 'By its port.' }],
  logs: [{ t: 'logs', machine: machineId, entries: [{ at, level: 'error', source: 'server', text: 'It failed.' }], cleared: true }, { t: 'logs', entries: [] }],
  logEntry: [{ t: 'logEntry', machine: machineId, entry: { at, level: 'info', source: 'toast', text: 'Saved.' } }, { t: 'logEntry', entry: { at, level: 'info', source: 'toast', text: 'Saved.' } }],
  browser: [{ t: 'browser', machine: machineId, sessionId, lane: 1, browser: browserState }, { t: 'browser', sessionId, lane: 0, browser: null }],
  computerApps: [{ t: 'computerApps', machine: machineId, apps: [{ bundleId: 'com.example.app', name: 'Example' }] }, { t: 'computerApps', apps: [] }],
  computer: [{ t: 'computer', machine: machineId, sessionId, computer }, { t: 'computer', sessionId, computer: null }, { t: 'computer', sessionId, computer: leanHello.computers![sessionId] }],
  devices: [
    {
      t: 'devices', machine: machineId,
      state: {
        devices: [{ id: deviceId, name: 'Phone', kind: 'mobile', via: 'tailscale', createdAt: at, lastSeenAt: at, lastAddress: '192.0.2.1', notifications: true }],
        pairing: { via: 'tailscale', kind: 'mobile', url: 'https://box.example.ts.net/device#made-up', expiresAt: at, request: { id: 'request-1', name: 'Phone', code: '123456', approved: true } },
        max: 10, access: { tailscale: { state: 'waiting', reason: 'failed', detail: 'No answer.' } },
      },
    },
    { t: 'devices', state: { devices: [], pairing: null, max: 10, access: { tailscale: { state: 'off' } } } },
    { t: 'devices', state: { devices: [], pairing: { via: 'tailscale', kind: 'computer', url: '', expiresAt: at, request: { id: 'request-1', name: 'Laptop', code: '123456' } }, max: 10, access: { tailscale: { state: 'waiting', reason: 'starting' } } } },
    { t: 'devices', state: { devices: [], pairing: null, max: 10, access: { tailscale: { state: 'ready', address: 'box.example.ts.net' } } } },
  ],
  places: [
    { t: 'places', machine: machineId, live: 8, max: 8, shared: 4, locked: true, memory: 16_000_000_000, waiting: [{ title: 'Nightly', since: at }] },
    { t: 'places', live: 0, max: 8, shared: 4, locked: false, memory: 16_000_000_000, waiting: [] },
  ],
  machineCut: [{ t: 'machineCut', machine: machineId, id: machineId }, { t: 'machineCut', id: machineId }],
  tools: [{ t: 'tools', machine: machineId, state: toolsState }, { t: 'tools', state: bareToolsState }],
  git: [{ t: 'git', machine: machineId, sessionId, state: gitState }, { t: 'git', sessionId, state: bareGitState }, { t: 'git', sessionId, state: leanGitState }],
  gitStale: [{ t: 'gitStale', machine: machineId, sessionId }, { t: 'gitStale', sessionId }],
  gitFiles: [
    { t: 'gitFiles', machine: machineId, sessionId, root: cwd, range: { kind: 'commit', sha: commit }, files: [gitFile] },
    { t: 'gitFiles', sessionId, root: cwd, range: { kind: 'branch' }, files: [bareGitFile] },
  ],
  gitDone: [
    { t: 'gitDone', machine: machineId, id: 'act-1', outcome: { ok: true, undo: 'undo-1', text: 'Fix the button.', title: 'Fix the button', url: 'https://github.com/acme/app/pull/12' } },
    { t: 'gitDone', id: 'act-1', outcome: { ok: true } },
    { t: 'gitDone', id: 'act-1', outcome: { ok: false, why: 'The hook refused.', refused: 'push', conflict: ['a.ts'] } },
    { t: 'gitDone', id: 'act-1', outcome: { ok: false, why: 'No remote.' } },
  ],
  pr: [
    { t: 'pr', machine: machineId, sessionId, url: prDetail.url, detail: prDetail, pilot: prPilot, error: 'Not read again.' },
    { t: 'pr', sessionId, url: prDetail.url, pilot: barePrPilot },
    { t: 'pr', sessionId, url: prDetail.url, detail: barePrDetail, pilot: leanPrPilot },
  ],
  prFiles: [
    { t: 'prFiles', machine: machineId, sessionId, url: prDetail.url, files: [gitFile], error: 'Cut short.' },
    { t: 'prFiles', sessionId, url: prDetail.url, files: [bareGitFile] },
  ],
  modAnswer: [
    { t: 'modAnswer', machine: machineId, call: 'call-1', answer: { ok: true, value: [1] } },
    { t: 'modAnswer', call: 'call-1', answer: { ok: false, reason: 'failed', message: 'No answer.' } },
    { t: 'modAnswer', call: 'call-1', answer: { ok: false, reason: 'disconnected', message: 'Connect it again.', fields: ['summary'] } },
  ],
  rewindPreview: [
    { t: 'rewindPreview', machine: machineId, sessionId, before: 3, exchanges: 2, files: null, why: 'No checkpoint.' },
    { t: 'rewindPreview', sessionId, before: 3, exchanges: 1, files: ['a.ts'] },
  ],
  simulator: [
    { t: 'simulator', machine: machineId, sessionId, simulator },
    { t: 'simulator', sessionId, simulator: bareSimulator },
    { t: 'simulator', sessionId, simulator: null },
  ],
  simulatorDevices: [
    { t: 'simulatorDevices', machine: machineId, devices: [{ udid: 'avd:Pixel', name: 'Pixel', version: 'Android 16', platform: 'android', family: 'ipad', broken: 'No image.', booted: true, sessionId, last: false }] },
    { t: 'simulatorDevices', devices: [{ udid: 'avd:Pixel', name: 'Pixel', version: 'Android 16', family: 'iphone', booted: false, sessionId: null, last: true }] },
  ],
  simulatorElements: [
    { t: 'simulatorElements', machine: machineId, sessionId, udid: 'avd:Pixel', elements: [element] },
    { t: 'simulatorElements', sessionId, udid: 'avd:Pixel', elements: null },
  ],
  simulatorSupport: [{ t: 'simulatorSupport', machine: machineId, support: 'intel' }, { t: 'simulatorSupport', support: 'ready' }],
  androidSupport: [{ t: 'androidSupport', machine: machineId, support: 'noEmulator' }, { t: 'androidSupport', support: 'noSdk' }],
  simulatorApp: [
    { t: 'simulatorApp', machine: machineId, sessionId, app: simulatorApp },
    { t: 'simulatorApp', sessionId, app: bareSimulatorApp },
    { t: 'simulatorApp', sessionId, app: null },
  ],
  simulatorSettings: [{ t: 'simulatorSettings', machine: machineId, sessionId, settings: simulatorSettings }, { t: 'simulatorSettings', sessionId, settings: bareSimulatorSettings }],
  simulatorLog: [
    { t: 'simulatorLog', machine: machineId, sessionId, entries: [{ n: 1, at, level: 'warn', text: 'Slow.' }], cleared: false },
    { t: 'simulatorLog', sessionId, entries: [], cleared: true },
  ],
  installedApps: [
    { t: 'installedApps', machine: machineId, sessionId, apps: [{ bundleId: 'com.example.app', name: 'Example', version: '1.0', own: true, running: false }] },
    { t: 'installedApps', sessionId, apps: [] },
  ],
  iosFolders: [{ t: 'iosFolders', machine: machineId, folders: [cwd] }, { t: 'iosFolders', folders: [] }],
} satisfies ServerLines;

// A member told apart from another by more than its `t` still needs a line of its own.
type Missing<Member, Line> = Member extends unknown ? ([Extract<Line, Member>] extends [never] ? Member : never) : never;
type ClientLine = (typeof client)[keyof typeof client][number];
type ServerLine = (typeof server)[keyof typeof server][number];
export const complete: [Missing<ClientMessage, ClientLine>, Missing<ServerMessage, ServerLine>] extends [never, never] ? true : never = true;

export const clientSamples: ClientMessage[] = Object.values(client).flat();
export const serverSamples: ServerMessage[] = Object.values(server).flat();

export const jsonl = (messages: readonly object[]) => messages.map((message) => `${JSON.stringify(message)}\n`).join('');

export const FILES: Record<string, readonly object[]> = {
  [path.join(import.meta.dirname, 'samples', 'client.jsonl')]: clientSamples,
  [path.join(import.meta.dirname, 'samples', 'server.jsonl')]: serverSamples,
};

if (import.meta.main) for (const [file, messages] of Object.entries(FILES)) writeFileSync(file, jsonl(messages));
