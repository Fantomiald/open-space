// One place of Snowkite in the page and in the native window, on the same made up data, side by side in one picture:
// 1440 and 900 px wide, in French and English. No window opens. macOS, where headless.sh draws without the screen.
//
//   node native/tools/pictures.ts --place conversation --out <folder>
import type { ChildProcess } from 'node:child_process';
import { createHash } from 'node:crypto';
import { once } from 'node:events';
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import http from 'node:http';
import type { AddressInfo } from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import { parseArgs } from 'node:util';
import { WebSocket, WebSocketServer } from 'ws';
import { openChrome, sleep, until } from '../../scripts/bench/chrome.ts';
import { connectDesk } from '../../scripts/bench/server.ts';
import { type Throwaway, throwaway } from '../../scripts/bench/throwaway.ts';
import { buildHere } from '../../scripts/server.ts';
import { PRESETS } from '../../shared/agents.ts';
import { DEFAULT_TRIGGER } from '../../shared/triggers.ts';

interface Place {
  /** what is clicked in the page, in turn, once it shows the session; "hover:", "menu:" and "focus:" before a selector point at it, ask for its menu or give it the keyboard */
  page: string[];
  /** when the window is pictured, in seconds: later than usual for what moves */
  after?: number;
  /** what is typed then, in the field that has the keyboard */
  types?: string;
  /** there once the page has got there: nothing is pictured before */
  shows?: string;
  /** the piece of the window shown alone (--part) */
  part?: string;
  /** the settings the place needs, told to the server: the page and the window read them */
  preferences?: object;
  /** what the server is made to say of its sessions, by their rank, that made up data cannot: one that asks, a phone */
  says?: Record<number, object>;
  /** more of the server's hello */
  hello?: (sessions: { cwd: string }[]) => object;
  /** the automations of the server, in place of its own */
  triggers?: (sessions: { cwd: string }[]) => object;
  /** the pipelines of the server, in place of its own */
  teams?: (sessions: { id: string; cwd: string }[]) => object;
  /** the tools of the server, in place of its own */
  tools?: object;
  /** what brings the window there, as events of Rune's --script ({"t": 1, "type": "tap", "key": ...}), before 3 s */
  script?: object[];
}

/** A screen not written in the window yet has nothing to bring it there: its picture shows the window as it starts. */
export const PLACES: Record<string, Place> = {
  conversation: { page: [] },
  pipelines: { page: ['.cp-header__tabs button[aria-label="Pipelines"]'], shows: '.cp-pipe-card', script: [{ t: 1, type: 'tap', key: 'rail-pipelines' }] },
  settings: { page: ['.cp-header__settings', '.cp-settings__nav-group:nth-of-type(2) button'], shows: '.cp-settings__nav [aria-current]' },
  'new-session': { page: ['.cp-list__new'], shows: '.cp-launcher__page', script: [{ t: 1, type: 'tap', key: 'list-new' }] },
  palette: { page: ['.cp-header__search'], shows: '.cp-find', script: [{ t: 1, type: 'tap', key: 'header-search' }] },
  'palette-search': { page: ['.cp-header__search'], types: 'part', shows: '.cp-find__detail mark', script: [{ t: 1, type: 'tap', key: 'header-search' }, { t: 1.2, type: 'type', text: 'part' }] },
  shortcuts: {
    page: ['.cp-header__settings', '.cp-settings__nav-group:nth-of-type(1) button:nth-of-type(3)'], shows: '.cp-keys__row',
    script: [{ t: 1, type: 'tap', key: 'header-settings' }, { t: 1.5, type: 'tap', key: 'settings-to-shortcuts' }],
  },
};

/** The first made up sessions of serve.ts, by their rank. */
const session = (n: number) => {
  const h = createHash('sha256').update(`s${n}`).digest('hex');
  return `${h.slice(0, 8)}-${h.slice(8, 12)}-4${h.slice(13, 16)}-a${h.slice(17, 20)}-${h.slice(20, 32)}`;
};
const tap = (key: string, t = 1) => ({ t, type: 'tap', key });
/** The groups of the settings' menu, in the order of the page (`NAV` of SettingsDialog). */
const SETTINGS = [['general', 'office', 'shortcuts'], ['sessions', 'memory', 'claude', 'browser', 'tags'], ['folders', 'worktrees', 'git'], ['accounts', 'keys', 'devices', 'connections'], ['usage', 'logs', 'about']];
for (const [group, sections] of SETTINGS.entries()) {
  for (const [at, section] of sections.entries()) {
    PLACES[`settings-${section}`] = {
      page: ['.cp-header__settings', `.cp-settings__nav-group:nth-of-type(${group + 1}) button:nth-of-type(${at + 1})`], shows: '.cp-settings__nav [aria-current]',
      script: [tap('header-settings'), tap(`settings-to-${section}`, 1.5)],
    };
  }
}

const question = (prompt: object) => ({ state: 'perm', permissions: [{ requestId: 'r1', who: 'chef', tool: 'Bash', detail: '', canAlways: true, ...prompt }] });
const ASKING = {
  1: question({ tool: 'AskUserQuestion', questions: [{ question: 'Which payment provider do we keep?', header: '', options: [{ label: 'Stripe', description: '' }, { label: 'Adyen', description: '' }], multiSelect: false }] }),
  2: question({ detail: 'npm test -- cart --watch=false' }),
  3: { state: 'error', lastMessage: 'The usage limit is reached.' },
  4: { title: 'A very long title that no list is wide enough for, however far its edge goes', tags: ['one', 'two', 'three', 'four', 'five'] },
};
const pull = (number: number, checks: string, state = 'open') => ({ url: `https://example.test/pull/${number}`, number, title: 'Pull request', state, checks });
const helpers = (...names: string[]) => names.map((name, at) => ({ id: `h${at}`, name, type: 'Explore' }));
/** Every shape of a line of the list: what it asks, its tags with and without a colour, what it works with, nothing. */
const LINES = {
  ...ASKING,
  3: { ...ASKING[3], tags: ['urgent'] },
  4: { ...ASKING[4], state: 'work', subagents: helpers('Reads the routes', 'Writes the tests'), pullRequests: [pull(1418, 'pending')] },
  5: { state: 'work', tags: ['taf', 'review'], pullRequests: [pull(1417, 'success')] },
  6: { state: 'work', tags: [], subagents: helpers('Reads the routes') },
  7: { state: 'wait', unread: true, tags: ['snowkite', 'design'] },
  8: { tags: [], pullRequests: [pull(88, 'failure')] },
  9: { tags: [] },
};
const COLOURED = { savedTags: [{ name: 'taf', hint: '', hue: 6 }, { name: 'urgent', hint: '', hue: 0 }, { name: 'snowkite', hint: '', hue: 8 }, { name: 'one', hint: '', hue: 4 }] };
const KEY = question({ tool: 'os-secret', detail: 'The password of the staging account, to try the new page', canAlways: false, secrets: ['STAGING_PASSWORD'], keys: { stored: [], canSave: true, project: '/work/app' } });
const QUEUED = { queued: [{ id: 'q1', text: 'Then update the changelog too.' }, { id: 'q2', text: 'And check the French texts.', held: true }] };
const LIMIT = { state: 'wait', pausedUntil: Date.now() + 3 * 3_600_000 };
const FULL = { context: { used: 182_000, max: 200_000 } };
const PENDING = { pending: [{ id: 'p1', text: 'Add the key of the store' }] };
const ended = (text: string, minutes: number) => ({ state: 'wait', unread: true, turns: 2, stateSince: Date.now() - minutes * 60_000, result: { turn: 2, text } });
const works = (lastMessage: string, minutes: number) => ({ state: 'work', lastMessage, stateSince: Date.now() - minutes * 60_000, busySince: Date.now() - minutes * 60_000 });
const TODAY = {
  1: { ...ASKING[1], stateSince: Date.now() - 18 * 60_000 },
  2: { ...ASKING[2], stateSince: Date.now() - 6 * 60_000 },
  3: { ...ASKING[3], unread: true, stateSince: Date.now() - 52 * 60_000 },
  4: works('Applies the discount before the split.', 24),
  5: works('Loads the owners in one query.', 9),
  6: works('Checks the 214 links.', 3),
  7: ended('The release notes are ready to publish.', 40),
  8: ended('The product page loads in 0.9 s, down from 2.4 s.', 90),
};
const automations = (sessions: { cwd: string }[]) => {
  const one = (at: number, name: string, prompt: string, more: object) => ({ ...DEFAULT_TRIGGER, id: `trigger0000${at}`, token: 'key', createdAt: 1, name, cwd: sessions[0].cwd, prompt, kind: 'cron', cron: '0 8 * * *', enabled: true, model: 'sonnet', permissionMode: 'auto', ...more });
  return {
    triggers: [
      one(1, 'Morning report', 'Sum up what changed since yesterday', {}),
      one(2, 'Error triage', 'Find the cause of the new errors', { kind: 'webhook' }),
      one(3, 'Weekly changelog', 'Write what was merged this week', { cron: '0 9 * * 5' }),
      one(4, 'Dependency updates', 'Update the packages and run the tests', { cron: '0 10 * * 1', enabled: false }),
    ],
    runs: [], hookBase: 'http://127.0.0.1:1/hooks',
  };
};
const step = (id: string, name: string, job: string, after: string[], more: object = {}) => ({ id, name, job, command: '', prompt: 'Does its part.', model: '', effort: '', after, finish: 'verdict', ...more });
const DELIVERY = [
  step('m1', 'Interface', 'What you see', [], { afterKo: ['m3'] }), step('m2', 'Server', 'What you don’t see', [], { afterKo: ['m3'] }), step('m3', 'Review', 'Refuses a missing case', ['m1', 'm2']),
  step('m4', 'Tests', 'Runs the app for real', ['m3']), step('m5', 'Delivery', 'With your go', ['m4'], { wait: { kind: 'you', label: 'Publish it?' } }),
];
const APP = [step('m1', 'Research', 'Reads what exists', []), step('m2', 'Design', 'Draws three directions', ['m1']), step('m3', 'Copy', 'Writes the listing', ['m1']), step('m4', 'Pricing', 'Compares the prices', ['m1']), step('m5', 'Code', 'Writes and tests', ['m2', 'm3', 'm4']), step('m6', 'Tests', 'Runs the app', ['m5'])];
/** As many agents as said, all at work at once. */
const abreast = (count: number) => Array.from({ length: count }, (_, at) => step(`m${at + 1}`, `Batch ${at + 1}`, 'Takes its part', []));
/** The pipelines, the first with a run under way: who works, and what it hands in. */
const pipelines = (...steps: [step: string, verdict?: string][]) => (sessions: { id: string; cwd: string }[]) => {
  const one = (id: string, name: string, note: string, members: object[]) => ({ id, createdAt: 1, name, note, cwd: sessions[0].cwd, permissionMode: 'auto', lead: { name: 'Lead', prompt: 'Splits the work.', model: '', effort: '' }, members });
  const run = (id: string, teamId: string, teamName: string, minutes: number, members: object[], more: object) => ({ id, teamId, teamName, at: Date.now() - minutes * 60_000, task: 'Add a promo code to the cart', leadSessionId: sessions[0].id, members, ...more });
  const live = steps.map(([step, verdict], at) => ({ memberId: DELIVERY[at].id, name: DELIVERY[at].name, step, ...(step === 'waiting' ? {} : { sessionId: sessions[at + 4]?.id }), ...(verdict ? { verdict, reason: 'The empty cart crashes' } : {}) }));
  return {
    teams: [one('pipe00000001', 'Delivery', 'From the ticket to the checked PR', DELIVERY), one('pipe00000002', 'New app', 'Research, mockup, code, listing', APP), one('pipe00000003', 'Five at once', '', abreast(5)), one('pipe00000004', 'Eight at once', '', abreast(8))],
    runs: [...(live.length ? [run('piperun00001', 'pipe00000001', 'Delivery', 12, live, {})] : []), run('piperun00002', 'pipe00000002', 'New app', 26 * 60, APP.map(({ id, name }) => ({ memberId: id, name, step: 'done', verdict: 'ok' })), { ended: true })],
  };
};
const PIPELINES = '.cp-header__tabs button[aria-label="Pipelines"]';
/** The runs of several days, one of each kind. */
const allRuns = (sessions: { id: string; cwd: string }[]) => {
  const at = (hours: number) => Date.now() - hours * 3_600_000;
  const run = (id: number, team: 1 | 2, task: string, hours: number, steps: string[], more: object = {}) => {
    const members = team === 1 ? DELIVERY : APP;
    return { id: `piperun0010${id}`, teamId: `pipe0000000${team}`, teamName: team === 1 ? 'Delivery' : 'New app', at: at(hours), task, leadSessionId: sessions[0].id, members: members.map(({ id: memberId, name }, place) => ({ memberId, name, step: steps[place] ?? 'waiting', ...(steps[place] === 'started' ? { sessionId: sessions[place + 4]?.id } : {}), ...(steps[place] === 'done' ? { verdict: 'ok' } : {}) })), ...more };
  };
  const done = ['done', 'done', 'done', 'done', 'done', 'done'];
  const { teams } = pipelines()(sessions) as { teams: object[] };
  return { teams, runs: [
    run(1, 1, 'Add a promo code to the cart', 0.7, ['done', 'done', 'started']), run(2, 1, 'Show the delivery date before paying', 1.2, ['done', 'done', 'done', 'done', 'ready']), run(3, 2, 'An app to split the bills of a trip', 0.2, ['started']),
    run(4, 1, 'The search finds nothing with an accent', 3, ['done', 'failed']), run(5, 1, 'Export the orders as CSV', 5, done, { ended: true }), run(6, 2, 'A reading list shared by a couple', 27, done, { ended: true }), run(7, 1, 'Dark mode of the account page', 30, ['done', 'done', 'started'], { ended: true }), run(8, 1, '', 76, [], { ended: true, error: 'The folder is not there any more' }),
  ] };
};
const RUNNING = { 4: ended('The cart screen is ready.', 9), 5: ended('The /promo route answers.', 8), 6: works('Reads the 6 files changed.', 2), 7: works('48 of 121 tests pass.', 1) };
const live = (...steps: [step: string, verdict?: string][]): Place => ({ page: [PIPELINES, '.cp-pipes__bar [role="tab"]:nth-child(2)', '.cp-run__open'], teams: pipelines(...steps), says: RUNNING, shows: '.cp-run-view .cp-live__card', script: [tap('rail-pipelines'), tap('pipes-view-runs', 1.5), tap('run-piperun00001', 2)] });
const pipeline = (teams: Place['teams'], more: string[] = [], script: object[] = [], shows = '.cp-pipe .react-flow__node'): Place => ({ page: [PIPELINES, '.cp-pipe-card__open', ...more], teams, shows, says: RUNNING, script: [tap('rail-pipelines'), tap('pipe-pipe00000001', 1.5), ...script] });
const NAMES = ['Morning report', 'Error triage', 'Fresh packages', 'Release notes', 'Flaky tests', 'Missing translations', 'Customer reviews', 'Broken links', 'Heavy images', 'Ticket summary', 'Backup check', 'Load time'];
/** Eighty automations over the folders of the sessions: some paused, some by webhook, with two weeks of runs, a few gone wrong. */
const manyAutomations = (sessions: { cwd: string }[]) => {
  const folders = ['shop', 'mobile', 'site', 'content', 'watch', 'cleaning'].map((name) => path.join(sessions[0].cwd, name));
  const now = Date.now();
  const triggers = Array.from({ length: 80 }, (_, at) => ({
    ...DEFAULT_TRIGGER,
    id: `trigger${String(at).padStart(5, '0')}`, token: 'key', createdAt: 1, name: NAMES[at % NAMES.length], cwd: folders[(at * 7) % folders.length], prompt: 'Read what is new, sort it and sum it up in five lines.',
    kind: at % 7 === 3 ? 'webhook' : 'cron', cron: `${at % 2 ? 30 : 0} ${6 + ((at * 5) % 17)} * * *`, enabled: at % 11 !== 5, model: 'sonnet', permissionMode: 'auto',
  }));
  const runs = triggers.flatMap(({ id }, at) => Array.from({ length: 14 }, (_, day) => ({ id: `${id}-${day}`, triggerId: id, at: now - day * 86_400_000 - (at + 1) * 300_000, source: 'cron', outcome: 'started', end: (at === 14 || at === 51) && day === 0 ? 'errored' : (at + day) % 9 === 4 ? 'capped' : 'succeeded' })));
  return { triggers, runs: runs.filter((run) => !(run.end === 'capped' && run.id.endsWith('-0'))).sort((a, b) => b.at - a.at), hookBase: 'http://127.0.0.1:1/hooks' };
};
const AUTOMATIONS = '.cp-header__tabs button[aria-label="Automations"], .cp-header__tabs button[aria-label="Automatons"], .cp-header__tabs button[aria-label="Automates"]';
const QUOTA = { fiveHour: 0.36, resetsAt: Date.now() + 5_400_000, windows: [{ name: 'five_hour', utilization: 0.36, resetsAt: Date.now() + 5_400_000 }, { name: 'seven_day', utilization: 0.58, resetsAt: Date.now() + 3 * 86_400_000 }] };
const DOCKED: Record<string, object> = {
  key: KEY,
  permission: ASKING[2],
  question: ASKING[1],
  queue: { state: 'work', ...QUEUED },
  limit: LIMIT,
  context: FULL,
  pending: PENDING,
  several: { ...LIMIT, ...QUEUED, ...FULL, ...PENDING },
  'key-and-more': { ...KEY, ...QUEUED, ...FULL },
};
const MODS = '.cp-header__tabs button[aria-label="Mods"]';
const TOOLS = '.cp-header__tabs button[aria-label="Tools"], .cp-header__tabs button[aria-label="Outils"]';
const DASHBOARDS = '.cp-header__tabs button[aria-label="Dashboards"], .cp-header__tabs button[aria-label="Tableaux de bord"]';
const tile = (mod: string, x: number, y: number, w: number, h: number) => ({ mod, x, y, w, h });
const BOARDS = [
  { id: 'day', name: 'My day', tiles: [tile('sales', 0, 0, 7, 11), tile('kanban', 7, 0, 5, 11), tile('costs', 0, 11, 12, 11)] },
  { id: 'release', name: 'Release', tiles: [tile('sales', 0, 0, 6, 16), tile('sentry', 6, 0, 6, 16)] },
];
const signedTo = (name: string, status = 'connected') => ({ name, tool: name, url: `https://${name}.example.test/mcp`, connections: [{ id: createHash('sha256').update(name).digest('hex').slice(0, 16), label: '', status }] });
/** Three tools signed in to, one that is not any more, and a server of the user's own. */
const CONNECTED = { servers: [], working: [], found: [{ name: 'weather', from: 'codex', kind: 'remote' }], connected: [signedTo('linear'), signedTo('sentry'), signedTo('notion', 'signedOut'), { ...signedTo('my-shop'), tool: null }] };
const tool = (name: string, row: number) => ({ page: ['.cp-panel-button', `.cp-session-card__row:nth-of-type(${row})`], script: [tap(`tools-${session(0)}-trigger`), tap(`tools-${session(0)}-row-${name}`, 1.5)] });

PLACES.pipelines.teams = pipelines(['done'], ['done'], ['started'], ['waiting'], ['waiting']);
for (const [name, says] of Object.entries(DOCKED)) PLACES[`dock-${name}`] = { says: { 0: says }, page: [] };
Object.assign(PLACES, {
  today: { says: TODAY, hello: () => ({ quota: QUOTA }), page: ['.cp-header__home'], shows: '.cp-recap', script: [tap('rail-recap')] },
  tabs: { page: [], preferences: { sessionLayout: 'tabs' } },
  'row-menu': { page: ['menu:.cp-listed'], script: [{ t: 1, type: 'secondary-click', key: session(5) }] },
  'switch-off': { page: [], script: [{ t: 1, type: 'secondary-click', key: session(5) }, { t: 1.5, type: 'key', name: 'Up' }, { t: 1.8, type: 'key', name: 'Enter' }] },
  automations: { page: [AUTOMATIONS], triggers: automations, script: [tap('rail-automations')] },
  'automations-none': { page: [AUTOMATIONS], triggers: () => ({ triggers: [], runs: [], deleted: [], hookBase: 'http://127.0.0.1:1/hooks' }), shows: '.cp-autos__template', script: [tap('rail-automations')] },
  'automations-light': { page: [AUTOMATIONS, '.cp-autos__rows .cp-filed__fold'], preferences: { windowStyle: 'light' }, triggers: manyAutomations, shows: '.cp-autos__rows .cp-autos__row', script: [tap('rail-automations'), tap('auto-group-0', 1.6)] },
  'automations-open': { page: [AUTOMATIONS, '.cp-autos__row .cp-autos__name button'], triggers: automations, script: [tap('rail-automations'), tap('auto-trigger00002-name', 1.6)] },
  'automations-settings': { page: [AUTOMATIONS, '.cp-autos__row .cp-autos__name button', '.cp-slide .cp-autos__tabs button:nth-child(2)'], triggers: automations, shows: '.cp-slide textarea', script: [tap('rail-automations'), tap('auto-trigger00002-name', 1.5), tap('auto-tab-settings', 2)] },
  'automations-advanced': { page: [AUTOMATIONS, '.cp-autos__row .cp-autos__name button', '.cp-slide .cp-autos__tabs button:nth-child(3)'], triggers: automations, shows: '#setting-trigger-once', script: [tap('rail-automations'), tap('auto-trigger00002-name', 1.5), tap('auto-tab-advanced', 2)] },
  'automations-new': { page: [AUTOMATIONS, '.cp-shell .cp-button[data-variant="create"]'], triggers: automations, shows: '.cp-slide textarea', script: [tap('rail-automations'), tap('auto-new', 1.6)] },
  'automations-template': { page: [AUTOMATIONS, '.cp-autos__template button'], triggers: automations, shows: '.cp-slide textarea', script: [tap('rail-automations'), tap('template-errors', 1.6)] },
  'automations-many': { page: [AUTOMATIONS, '.cp-autos__rows .cp-filed__fold'], preferences: { automationSections: { sections: [], placed: {} } }, triggers: manyAutomations, shows: '.cp-autos__rows .cp-autos__row', script: [tap('rail-automations'), tap('auto-group-0', 1.6)] },
  'automations-filed': { page: [AUTOMATIONS], triggers: automations, preferences: { automationSections: { sections: [{ id: 'morning', name: 'Morning' }, { id: 'later', name: 'Later' }], placed: { trigger00001: 'morning', trigger00002: 'morning' } } }, script: [tap('rail-automations')] },
  'automations-all-filed': { page: [AUTOMATIONS], triggers: automations, preferences: { automationSections: { sections: [{ id: 'morning', name: 'Morning' }, { id: 'later', name: 'Later' }], placed: { trigger00001: 'morning', trigger00002: 'morning', trigger00003: 'later', trigger00004: 'later' } } }, script: [tap('rail-automations')] },
  'automations-taken': { page: [AUTOMATIONS, 'drag:.cp-autos__row'], triggers: automations, preferences: { automationSections: { sections: [{ id: 'morning', name: 'Morning' }, { id: 'later', name: 'Later' }], placed: { trigger00001: 'morning', trigger00002: 'morning', trigger00003: 'later', trigger00004: 'later' } } }, script: [tap('rail-automations'), { t: 2, type: 'move', key: 'auto-trigger00001' }, { t: 2.2, type: 'down', key: 'auto-trigger00001' }, { t: 2.4, type: 'move', x: 700, y: 420 }, { t: 2.6, type: 'move', x: 700, y: 400 }] },
  'pipelines-all-filed': { page: [PIPELINES], teams: pipelines(), preferences: { automationSections: { sections: [{ id: 'morning', name: 'Morning' }, { id: 'later', name: 'Later' }], placed: Object.fromEntries([1, 2, 3, 4].map((at) => [`pipe0000000${at}`, at % 2 ? 'morning' : 'later'])) } }, shows: '.cp-pipe-card', script: [tap('rail-pipelines')] },
  'agents-filed': { page: [PIPELINES, '.cp-pipes__bar [role="tab"]:nth-child(3)'], teams: pipelines(), preferences: { automationSections: { sections: [{ id: 'morning', name: 'Morning' }, { id: 'later', name: 'Later' }], placed: { developer: 'morning', designer: 'morning' } } }, shows: '.cp-tile', script: [tap('rail-pipelines'), tap('pipes-view-agents', 1.6)] },
  'agents-all-filed': { page: [PIPELINES, '.cp-pipes__bar [role="tab"]:nth-child(3)'], teams: pipelines(), preferences: { automationSections: { sections: [{ id: 'morning', name: 'Morning' }, { id: 'later', name: 'Later' }], placed: Object.fromEntries(PRESETS.map(({ id }, at) => [id, at % 2 ? 'morning' : 'later'])) } }, shows: '.cp-tile', script: [tap('rail-pipelines'), tap('pipes-view-agents', 1.6)] },
  'automations-many-filed': { page: [AUTOMATIONS], triggers: manyAutomations, preferences: { automationSections: { sections: [{ id: 'morning', name: 'Morning' }, { id: 'later', name: 'Later' }], placed: { trigger00001: 'morning', trigger00002: 'morning' } } }, shows: '.cp-autos__rows .cp-autos__row', script: [tap('rail-automations')] },
  'automations-filters': { page: [AUTOMATIONS], triggers: automations, script: [tap('rail-automations'), tap('auto-filter-trigger', 1.8)] },
  'pipelines-taken': { page: [PIPELINES, 'drag:.cp-pipe-card'], teams: pipelines(), preferences: { automationSections: { sections: [{ id: 'morning', name: 'Morning' }, { id: 'later', name: 'Later' }], placed: { pipe00000001: 'morning' } } }, script: [tap('rail-pipelines'), { t: 2.1, type: 'move', key: 'pipe-pipe00000001' }, { t: 2.3, type: 'down', key: 'pipe-pipe00000001' }, { t: 2.5, type: 'move', x: 700, y: 420 }, { t: 2.7, type: 'move', x: 700, y: 400 }] },
  'agents-taken': { page: [PIPELINES, '.cp-pipes__bar [role="tab"]:nth-child(3)', 'drag:.cp-agents__tile'], teams: pipelines(), preferences: { automationSections: { sections: [{ id: 'morning', name: 'Morning' }, { id: 'later', name: 'Later' }], placed: { developer: 'morning' } } }, script: [tap('rail-pipelines'), tap('pipes-view-agents', 1.6), { t: 2.1, type: 'move', key: 'agent-code-reviewer' }, { t: 2.3, type: 'down', key: 'agent-code-reviewer' }, { t: 2.5, type: 'move', x: 700, y: 420 }, { t: 2.7, type: 'move', x: 700, y: 400 }] },
  'automations-search': { page: [AUTOMATIONS, 'focus:.cp-pipes__bar input'], types: 'link', triggers: manyAutomations, shows: '.cp-autos__row', script: [tap('rail-automations'), tap('auto-search', 1.5), { t: 1.8, type: 'type', text: 'link' }] },
  'automations-history': { page: [AUTOMATIONS, '.cp-pipes__bar [role="tab"]:nth-child(2)'], triggers: manyAutomations, shows: '.cp-autos__run', script: [tap('rail-automations'), tap('auto-view-history', 1.6)] },
  'pipelines-empty': { page: [PIPELINES], teams: () => ({ teams: [], runs: [] }), shows: '.cp-pipes__template', script: [tap('rail-pipelines')] },
  'pipelines-filed': { page: [PIPELINES], teams: pipelines(), preferences: { automationSections: { sections: [{ id: 'shop', name: 'Shop' }, { id: 'later', name: 'Later' }], placed: { pipe00000001: 'shop', pipe00000003: 'shop', developer: 'shop', designer: 'shop' } } }, shows: '.cp-pipe-card', script: [tap('rail-pipelines')] },
  'agents-ready': { page: [PIPELINES, '.cp-pipes__bar [role="tab"]:nth-child(3)', '.cp-agents__ready button'], teams: pipelines(), shows: '.cp-slide', script: [tap('rail-pipelines'), tap('pipes-view-agents', 1.5), tap('agent-ready-security', 2)] },
  'pipelines-agents': { page: [PIPELINES, '.cp-pipes__bar [role="tab"]:nth-child(3)'], teams: pipelines(), shows: '.cp-tile', script: [tap('rail-pipelines'), tap('pipes-view-agents', 1.6)] },
  'pipelines-agent': { page: [PIPELINES, '.cp-pipes__bar [role="tab"]:nth-child(3)', '.cp-tile__open'], teams: pipelines(), shows: '.cp-slide', script: [tap('rail-pipelines'), tap('pipes-view-agents', 1.5), tap('agent-developer', 2)] },
  'pipelines-new': { page: [PIPELINES, '.cp-shell [data-variant="create"]'], teams: pipelines(), shows: '.cp-pipe__panel', script: [tap('rail-pipelines'), tap('pipe-new', 1.6)] },
  'pipelines-template': { page: [PIPELINES, '.cp-pipes__templates .cp-pipe-card__open'], teams: pipelines(), shows: '.cp-pipe .react-flow__node', script: [tap('rail-pipelines'), tap('pipe-template-ticket', 1.6)] },
  pipeline: pipeline(pipelines()),
  'pipeline-live': live(['done'], ['done'], ['started'], ['waiting'], ['waiting']),
  'pipeline-ko': live(['done'], ['done'], ['done', 'ko'], ['waiting'], ['waiting']),
  'pipeline-go': live(['done'], ['done'], ['done'], ['done'], ['ready']),
  'pipeline-step': pipeline(pipelines(), ['.react-flow__node[data-id="m3"] .cp-flow__card'], [tap('flow-pipe00000001:node:m3', 2)], '.cp-flow__inspector'),
  'pipeline-lead': { ...pipeline(pipelines(), ['.react-flow__node[data-id="lead"] .cp-flow__card', '.cp-flow__inspector .cp-pipes__tabs button:nth-child(2)'], [tap('flow-pipe00000001:node:lead', 2), tap('panel-pipe00000001-tabs-run', 2.6)], '.cp-pipes__run'), preferences: { agents: [{ id: 'acp-goose', name: 'Goose', command: '/bin/cat', on: true, model: '' }], defaultProvider: 'acp-goose' } },
  'pipeline-settings': { ...pipeline(pipelines(), ['.cp-pipe__head [aria-pressed]'], [tap('pipe-settings-open', 2)], '.cp-pipe__panel') },
  'pipeline-runs': pipeline(allRuns, ['.cp-pipe__views [role="tab"]:nth-child(2)'], [tap('pipe-views-runs', 2)], '.cp-run'),
  runs: { page: [PIPELINES, '.cp-pipes__bar [role="tab"]:nth-child(2)'], teams: allRuns, says: RUNNING, shows: '.cp-run', script: [tap('rail-pipelines'), tap('pipes-view-runs', 1.6)] },
  'runs-empty': { page: [PIPELINES, '.cp-pipes__bar [role="tab"]:nth-child(2)'], teams: (sessions) => ({ ...pipelines()(sessions), runs: [] }), shows: '.cp-pipe-card', script: [tap('rail-pipelines'), tap('pipes-view-runs', 1.6)] },
  git: { page: ['.cp-head-button[aria-expanded]'], script: [tap(`head-git-${session(0)}`)] },
  'head-tools': { page: ['.cp-panel-button'], shows: '.cp-session-card', script: [tap(`tools-${session(0)}-trigger`)] },
  'pull-request': { page: ['.cp-pr-chip, .cp-detail__line [aria-haspopup="dialog"]'], script: [tap(`chip-${session(0)}-pull-requests-trigger`)] },
  'message-menu': { page: ['menu:.cp-feed__item:nth-last-child(1 of [data-kind="user"])'], script: [{ t: 1, type: 'secondary-click', key: 'said-1040' }] },
  rows: { says: ASKING, page: [] },
  lines: { says: LINES, preferences: COLOURED, page: [] },
  'row-card': { says: ASKING, page: ['hover:.cp-listed[data-status="question"]'], script: [{ t: 1, type: 'move', key: session(1) }] },
  question: { says: ASKING, page: ['.cp-listed[data-status="question"]'], script: [tap(session(1))] },
  dictation: { page: ['.cp-composer [aria-label^="Dictate"], .cp-composer [aria-label^="Dicter"]'], script: [tap(`dictate-${session(0)}`)] },
  'mac-apps': tool('computer', 3),
  browser: tool('browser-0', 2),
  files: tool('files', 1),
  // no phone of this computer is listed nor started: what would reach one stops on the way (drivesAPhone)
  simulator: { ...tool('simulator', 3), hello: (sessions: { cwd: string }[]) => ({ iosFolders: [sessions[0].cwd], simulatorSupport: 'ready' }) },
  // the card of the files sent, with what one of its checks wrote
  'result-card': { page: ['button.cp-result__check'], script: [tap(`feed-${session(0)}-row-1042-check-0`)] },
  'mod-connect': { page: ['.cp-header__tabs button[aria-label="Mods"]', '.cp-own-mod button.cp-tool__open[aria-label$="sentry"]'], script: [tap('rail-mods'), tap('mod-own-sentry', 2)] },
  tools: { page: ['.cp-header__tabs button[aria-label="Tools"], .cp-header__tabs button[aria-label="Outils"]'], script: [tap('rail-tools')] },
  mods: { page: [MODS], shows: '.cp-cards .cp-picture', script: [tap('rail-mods')] },
  'mod-settings': { page: [MODS, '.cp-own-mod [aria-label$="Sales"].cp-icon-button'], shows: '.cp-slide', script: [tap('rail-mods'), { t: 1.5, type: 'move', key: 'mod-own-sales' }, tap('mod-own-sales-settings', 2)] },
  dashboards: { page: [DASHBOARDS], preferences: { dashboards: BOARDS }, shows: '.cp-plan', script: [tap('rail-dashboards')] },
  dashboard: { page: [DASHBOARDS, '.cp-show .cp-tile__open'], preferences: { dashboards: BOARDS }, shows: '.cp-dashboards__tile', script: [tap('rail-dashboards'), tap('dash-open-day', 1.8)] },
  'dashboard-edit': { page: [DASHBOARDS, '.cp-show .cp-tile__open', '.cp-dashboards__head > .cp-button'], preferences: { dashboards: BOARDS }, shows: '[data-arranging]', script: [tap('rail-dashboards'), tap('dash-open-day', 1.8), tap('dash-edit', 2.3)] },
  'tools-connected': { page: [TOOLS], tools: CONNECTED, shows: '.cp-tool-row', script: [tap('rail-tools')] },
  'tool-panel': { page: [TOOLS, '.cp-tool-row .cp-tile__open'], tools: CONNECTED, shows: '.cp-slide', script: [tap('rail-tools'), tap('tool-linear', 1.8)] },
  'sand-mods': { page: [MODS], preferences: { windowStyle: 'custom', customStyleId: 'sand', customStyles: [{ id: 'sand', name: 'Sand', colors: { bg: '#ead9b5', surface: '#f6e9c8', border: '#d8c598', text: '#3b2f1e', muted: '#83704f', accent: '#b3541e' } }] }, shows: '.cp-show', script: [tap('rail-mods')] },
  'sand-dashboards': { page: [DASHBOARDS], preferences: { windowStyle: 'custom', customStyleId: 'sand', customStyles: [{ id: 'sand', name: 'Sand', colors: { bg: '#ead9b5', surface: '#f6e9c8', border: '#d8c598', text: '#3b2f1e', muted: '#83704f', accent: '#b3541e' } }], dashboards: BOARDS }, shows: '.cp-plan', script: [tap('rail-dashboards')] },
  'plum-mods': { page: [MODS], preferences: { windowStyle: 'custom', customStyleId: 'plum', customStyles: [{ id: 'plum', name: 'Plum', colors: { bg: '#1a0b2e', surface: '#2a1545', border: '#4a2a73', text: '#ffe9c9', muted: '#b394d6', accent: '#ff7ac6', more: { working: '#5ef2e0', reply: '#b6ff6b' } } }] }, shows: '.cp-show', script: [tap('rail-mods')] },
  'plum-dashboards': { page: [DASHBOARDS], preferences: { windowStyle: 'custom', customStyleId: 'plum', customStyles: [{ id: 'plum', name: 'Plum', colors: { bg: '#1a0b2e', surface: '#2a1545', border: '#4a2a73', text: '#ffe9c9', muted: '#b394d6', accent: '#ff7ac6', more: { working: '#5ef2e0', reply: '#b6ff6b' } } }], dashboards: BOARDS }, shows: '.cp-plan', script: [tap('rail-dashboards')] },
  'light-mods': { page: [MODS], preferences: { windowStyle: 'light' }, shows: '.cp-show', script: [tap('rail-mods')] },
  'light-tools': { page: [TOOLS], preferences: { windowStyle: 'light' }, tools: CONNECTED, shows: '.cp-tool-row', script: [tap('rail-tools')] },
  'light-dashboards': { page: [DASHBOARDS], preferences: { dashboards: BOARDS, windowStyle: 'light' }, shows: '.cp-plan', script: [tap('rail-dashboards')] },
  'mods-none': { page: [MODS], hello: () => ({ mods: [] }), shows: '.cp-show', script: [tap('rail-mods')] },
  'dashboards-none': { page: [DASHBOARDS], hello: () => ({ mods: [] }), preferences: { dashboards: [] }, shows: '.cp-show', script: [tap('rail-dashboards')] },
  'dashboard-empty': { page: [DASHBOARDS, '.cp-show .cp-tile__open'], preferences: { dashboards: [{ id: 'day', name: 'My day', tiles: [] }] }, shows: '.cp-dashboards__first', script: [tap('rail-dashboards'), tap('dash-open-day', 1.8)] },
  'tool-add': { page: [TOOLS, '.cp-sheet__actions .cp-button'], shows: '.cp-slide', script: [tap('rail-tools'), tap('tools-add', 1.8)] },
} satisfies Record<string, Place>);

/** The tour of a page, asked for by its question mark, at each of its steps. */
const TOURS: Record<string, [rail: string, page: string, steps: number]> = {
  automations: ['rail-automations', 'button[aria-label="Automations"], .cp-header__tabs button[aria-label="Automates"]', 4],
  pipelines: ['rail-pipelines', 'button[aria-label="Pipelines"]', 5],
  tools: ['rail-tools', 'button[aria-label="Tools"], .cp-header__tabs button[aria-label="Outils"]', 4],
  mods: ['rail-mods', 'button[aria-label="Mods"]', 4],
  dashboards: ['rail-dashboards', 'button[aria-label="Dashboards"], .cp-header__tabs button[aria-label="Tableaux de bord"]', 4],
};
for (const [name, [rail, page, steps]] of Object.entries(TOURS)) {
  for (let step = 1; step <= steps; step++) {
    PLACES[`tour-${name}-${step}`] = {
      page: [`.cp-header__tabs ${page}`, '.cp-tour-button', `.cp-tour__words li:nth-child(${step}) button`], shows: '.cp-tour__scene',
      script: [tap(rail), tap('tour-open', 1.6), tap(`tour-step-${step}`, 2.2)], after: step === 3 && name === 'pipelines' ? 8.2 : 9.2,
    };
  }
}
/** The first steps, asked for by the menu of the list. */
const firstSteps = (more: Partial<Place> = {}): Place => ({ page: ['.cp-list__grouping > button', '.cp-list__grouping [data-item="first-steps"]', ...(more.page ?? [])], shows: '.cp-first', script: [tap('list-options-trigger'), tap('list-first-steps', 1.5), ...(more.script ?? [])], ...(more.says && { says: more.says }) });
const AT_REST = Object.fromEntries(Array.from({ length: 14 }, (_, at) => [at + 6, { resting: true }]));
Object.assign(PLACES, {
  'first-steps': firstSteps(),
  'first-steps-card': firstSteps({ page: ['hover:.cp-first li:not([data-done]) button'], script: [{ t: 2, type: 'move', key: 'first-step-tool' }] }),
  'first-steps-resting': firstSteps({ says: AT_REST }),
  'first-steps-resting-open': firstSteps({ says: AT_REST, page: ['.cp-list__rest'], script: [tap('list-rest', 2)] }),
} satisfies Record<string, Place>);

const WIDTHS = [1440, 900];
const LANGUAGES = ['fr', 'en'];
const HEIGHT = 900;
/** the fewest serve.ts takes: the list shows no more */
const SESSIONS = 130;
const USAGE = 'usage: node native/tools/pictures.ts --place <place>[,<place>] --out <folder> [--width 1440] [--language fr]';

export const namesOf = (place: string, widths = WIDTHS, languages = LANGUAGES) => widths.flatMap((width) => languages.map((language) => `${place}-${width}-${language}.png`));

/** What a picture never lets through to the server: it would list or start a phone of this computer. */
export const drivesAPhone = (type: string) => /^(?:simulator|android)/.test(type);

type Told = { t: string; sessions?: { id: string }[]; session?: { id: string } };

/** A message of the server with its sessions made to say what the place needs, by their rank in `ids`. */
export function worn(message: Told, ids: string[], says: Record<number, object>): Told {
  const dressed = (each: { id: string }) => ({ ...each, ...says[ids.indexOf(each.id)] });
  if (message.t === 'hello') return { ...message, sessions: message.sessions!.map(dressed) };
  return message.t === 'session' ? { ...message, session: dressed(message.session!) } : message;
}

/** The server as the place asked needs it: both the page and the window reach it through here. */
async function between(server: Server, place: () => Place) {
  const { port: real, ids, sessions } = server;
  const heads = (from: http.IncomingHttpHeaders) => ({ ...from, host: `127.0.0.1:${real}`, ...(from.origin && { origin: `http://127.0.0.1:${real}` }) });
  let modsPort = 0;
  const near = () => `127.0.0.1:${(proxy.address() as AddressInfo).port}`;
  const proxy = http.createServer((asked, answer) => {
    // the page of a mod, at its own name: it lets the page that is pictured frame it
    const ofMod = /^[a-z0-9-]+\.localhost(?=:)/.exec(asked.headers.host ?? '')?.[0];
    const to = ofMod ? { port: modsPort, headers: { ...asked.headers, host: `${ofMod}:${modsPort}` } } : { port: real, headers: heads(asked.headers) };
    const on = http.request({ ...to, host: '127.0.0.1', method: asked.method, path: asked.url }, (told) => {
      const policy = told.headers['content-security-policy'];
      const [, here] = near().split(':');
      if (policy) told.headers['content-security-policy'] = ofMod ? String(policy).replace('frame-ancestors', `frame-ancestors http://${near()}`) : String(policy).replace(/(?<=\.localhost:)\d+/, here);
      answer.writeHead(told.statusCode!, told.headers);
      told.pipe(answer);
    });
    on.on('error', () => answer.destroy());
    asked.pipe(on);
  });
  new WebSocketServer({ server: proxy }).on('connection', (page, asked) => {
    const far = new WebSocket(`ws://127.0.0.1:${real}${asked.url}`, { headers: { cookie: asked.headers.cookie ?? '', origin: `http://127.0.0.1:${real}` } });
    const early: string[] = [];
    far.on('open', () => {
      for (const each of early) far.send(each);
    });
    page.on('message', (data) => {
      const text = String(data);
      if (drivesAPhone((JSON.parse(text) as { t: string }).t)) return;
      if (far.readyState === WebSocket.OPEN) far.send(text);
      else early.push(text);
    });
    far.on('message', (data) => {
      const { says = {}, hello, triggers, teams, tools } = place();
      const text = String(data).replaceAll(/(?<=\.localhost:)\d+(?=\/mods\/)/g, (port) => { modsPort = Number(port); return near().split(':')[1]; });
      const message = worn(JSON.parse(text), ids, says);
      if (message.t === 'tools' && tools) page.send(JSON.stringify({ t: 'tools', state: tools }));
      else if (message.t === 'teams' && teams) page.send(JSON.stringify({ t: 'teams', state: { ...(message as { state?: object }).state, ...teams(sessions) } }));
      else if (message.t === 'triggers' && triggers) page.send(JSON.stringify({ t: 'triggers', state: { ...(message as { state?: object }).state, ...triggers(sessions) } }));
      else page.send(JSON.stringify(message.t === 'hello' ? { ...message, ...hello?.(sessions) } : message));
    });
    far.on('close', () => page.close());
    page.on('close', () => far.close());
    far.on('error', () => page.close());
  });
  proxy.listen(0, '127.0.0.1');
  await once(proxy, 'listening');
  proxy.unref();
  return (proxy.address() as AddressInfo).port;
}

/** The window shows the first session that is not at rest: the page is given the same one. */
export function layoutOf(sessions: { id: string; resting?: boolean }[]) {
  const first = sessions.find((session) => !session.resting);
  if (!first) throw new Error('the made up data has no session to show');
  return { columns: [[first.id]], selectedId: first.id };
}

export function sheetOf(page: string, native: string, width: number) {
  const side = (name: string, file: string) => `<figure><figcaption>${name}</figcaption><img src="${file}" width="${width}" height="${HEIGHT}"></figure>`;
  return `<!doctype html><meta charset="utf-8"><style>
body { margin: 0; display: flex; gap: 16px; background: #c0307a; font: 16px/32px system-ui, sans-serif; color: #fff }
figure { margin: 0 } figcaption { padding-left: 12px } img { display: block }
</style>${side('Page', page)}${side('Window', native)}`;
}

/** Waits for a program to end well; what it said otherwise. */
async function done(child: ChildProcess, what: string, seconds?: number) {
  let said = '';
  const hear = (chunk: Buffer) => { said = `${said}${chunk.toString()}`.slice(-4000); };
  child.stdout?.on('data', hear);
  child.stderr?.on('data', hear);
  const signal = seconds ? AbortSignal.timeout(seconds * 1000) : undefined;
  const [code] = await once(child, 'close', { signal }).catch((error: unknown) => {
    throw new Error(`${what} did not end:\n${said}`, { cause: error });
  }) as [number | null];
  if (code !== 0) throw new Error(`${what} failed:\n${said}`);
}

/** The server of serve.ts, its link and its sessions. It removes its own folder when stopped. */
async function serve(here: Throwaway) {
  const child = here.run(process.execPath, [path.join(import.meta.dirname, 'serve.ts'), String(SESSIONS)], { env: { ...process.env, TMPDIR: here.root }, stdio: ['ignore', 'pipe', 'pipe'] });
  let said = '';
  const hear = (chunk: Buffer) => { said = `${said}${chunk.toString()}`.slice(-10_000); };
  child.stdout!.on('data', hear);
  child.stderr!.on('data', hear);
  const [pair, root] = await until('the server to start', 90, () => {
    if (child.exitCode !== null) throw new Error(`the server stopped:\n${said}`);
    const link = /SNOWKITE_PAIR='([^']+)'/.exec(said)?.[1];
    const folder = /Its data is under (.+)\. In another terminal/.exec(said)?.[1];
    return link && folder ? [link, folder] : null;
  });
  const { sessions } = JSON.parse(readFileSync(path.join(root, 'office', 'sessions.json'), 'utf8')) as { sessions: { id: string; title: string; cwd: string; resting?: boolean }[] };
  const layout = layoutOf(sessions);
  return { child, pair, port: Number(new URL(pair).port), layout, sessions, ids: sessions.map((each) => each.id), title: sessions.find((session) => session.id === layout.selectedId)!.title };
}

type Server = Awaited<ReturnType<typeof serve>>;

async function build(here: Throwaway, project: string) {
  console.error('building the page and the window');
  await done(here.run(process.execPath, [path.join(project, 'node_modules/vite/bin/vite.js'), 'build', '--logLevel', 'error'], { cwd: project, stdio: 'pipe' }), 'the build of the page');
  await done(here.run('/bin/sh', [path.join(project, 'native/preview.sh')], { stdio: 'inherit' }), 'the build of the window');
  if (typeof buildHere() !== 'string') throw new Error('the server could not be built');
}

/** The page in a headless Chrome, showing the server's session: what takes its picture and lays two side by side. */
async function openPage(here: Throwaway, server: Server) {
  const chrome = await openChrome(here, `if (location.protocol !== 'file:') {
    localStorage.clear();
    localStorage.setItem('poste:layout', ${JSON.stringify(JSON.stringify(server.layout))});
    localStorage.setItem('poste:onboarded-2', 'true');
    localStorage.setItem('poste:sound', 'false');
    // the news of the version would open over the page
    localStorage.setItem('poste:whats-new', '"999.0.0"');
    // the tours of the pages and the first steps too: the window, which remembers nothing here, shows neither by itself
    localStorage.setItem('poste:tours', '["automata","pipelines","tools","mods","dashboards"]');
    localStorage.setItem('poste:first-steps', '{"done":[],"closed":true}');
  }`);
  // a headless page may leave what opens with a motion at its first frame, unseen
  await chrome.page('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-color-scheme', value: 'dark' }, { name: 'prefers-reduced-motion', value: 'reduce' }] });
  const size = (width: number, height: number) => chrome.page('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 0, mobile: false });
  const shoot = async (file: string) => writeFileSync(file, Buffer.from((await chrome.page<{ data: string }>('Page.captureScreenshot')).data, 'base64'));
  const there = (selector: string) => until(`the page to show ${selector}`, 30, () => chrome.evaluate<boolean>(`!!document.querySelector(${JSON.stringify(selector)})`));
  const open = async () => {
    await chrome.page('Page.navigate', { url: server.pair });
    await there('[id^="composer-field-"]');
  };

  await size(WIDTHS[0], HEIGHT);
  await open();
  const { cookies } = await chrome.page<{ cookies: { name: string; value: string }[] }>('Network.getCookies', { urls: [`http://127.0.0.1:${server.port}`] });
  const desk = await connectDesk(server.port, cookies.map((cookie) => `${cookie.name}=${cookie.value}`).join('; '));

  return {
    /** The server keeps it, and tells the page and the window. */
    speak: (language: string, preferences: object = {}) => desk.send({ t: 'preferences', preferences: { language, ...preferences } }),
    async picture(place: Place, width: number, language: string, file: string) {
      await size(width, HEIGHT);
      await open();
      await until(`the page to speak ${language}`, 30, () => chrome.evaluate<boolean>(`document.documentElement.lang === '${language}'`));
      for (const step of place.page) {
        const [, action = 'click', selector = step] = /^(hover|menu|focus|drag):(.*)$/.exec(step) ?? [];
        await there(selector);
        const found = `document.querySelector(${JSON.stringify(selector)})`;
        if (action === 'click' || action === 'focus') await chrome.evaluate(`${found}.${action}()`);
        else {
          const [x, y] = await chrome.evaluate<[number, number]>(`(() => { const box = ${found}.getBoundingClientRect(); return [box.x + Math.min(40, box.width / 2), box.y + Math.min(14, box.height / 2)]; })()`);
          if (action === 'drag') {
            for (const [type, down] of [['mousePressed', 0], ['mouseMoved', 6], ['mouseMoved', 20], ['mouseMoved', 30]] as const) {
              await chrome.page('Input.dispatchMouseEvent', { type, x, y: y + down, button: 'left', buttons: 1, clickCount: 1 });
              await sleep(100);
            }
          } else if (action === 'hover') await chrome.page('Input.dispatchMouseEvent', { type: 'mouseMoved', x, y });
          else await chrome.evaluate(`${found}.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, button: 2, clientX: ${x}, clientY: ${y} }))`);
        }
        await sleep(300);
      }
      if (place.types) await chrome.page('Input.insertText', { text: place.types });
      if (place.shows) await there(place.shows);
      // what opens with a motion is at rest
      await sleep(1000);
      await shoot(file);
      // what is held would be held in the next one too
      if (place.page.some((step) => step.startsWith('drag:'))) await chrome.page('Input.dispatchMouseEvent', { type: 'mouseReleased', x: 0, y: 0, button: 'left', clickCount: 1 });
    },
    async sideBySide(page: string, native: string, width: number, file: string) {
      const sheet = path.join(here.root, 'sheet.html');
      writeFileSync(sheet, sheetOf(pathToFileURL(page).href, pathToFileURL(native).href, width));
      await size(width * 2 + 16, HEIGHT + 32);
      await chrome.page('Page.navigate', { url: pathToFileURL(sheet).href });
      await until('both pictures to show', 30, () => chrome.evaluate<boolean>(`location.protocol === 'file:' && document.images.length === 2 && [...document.images].every((image) => image.complete && image.naturalWidth > 0)`));
      await sleep(100);
      await shoot(file);
    },
  };
}

async function windowPicture(here: Throwaway, project: string, server: Server, place: Place, width: number, file: string) {
  const tree = path.join(here.root, 'tree.json'), script = path.join(here.root, 'script.json');
  for (const each of [file, tree]) rmSync(each, { force: true });
  const options = ['--shot', file, '--tree', tree, '--size', `${width}x${HEIGHT}`, '--theme', 'dark'];
  if (place.part) options.push('--part', place.part);
  if (place.after) options.push('--after', String(place.after));
  if (place.script) {
    writeFileSync(script, JSON.stringify(place.script));
    options.push('--script', script);
  }
  await done(here.run('/bin/sh', [path.join(project, 'native/headless.sh'), ...options], {
    // nothing of the user's is read by the window; cargo keeps its own folders
    env: { ...process.env, SNOWKITE_PAIR: server.pair, HOME: path.join(here.root, 'home'), CARGO_HOME: process.env.CARGO_HOME ?? path.join(os.homedir(), '.cargo'), RUSTUP_HOME: process.env.RUSTUP_HOME ?? path.join(os.homedir(), '.rustup') },
    stdio: 'pipe',
  }), 'the window', 600);
  if (server.child.exitCode !== null) throw new Error('the server stopped');
  if (!existsSync(file)) throw new Error('the window wrote no picture');
  // a part shown alone has no list
  if (!place.part && !readFileSync(tree, 'utf8').includes(server.title)) throw new Error('the window does not show the data of the server');
}

async function take(here: Throwaway, { places: names, out, widths, languages }: ReturnType<typeof options>) {
  let place = PLACES[names[0]];
  const project = path.join(import.meta.dirname, '..', '..');
  for (const folder of ['home', 'tmp']) mkdirSync(path.join(here.root, folder));
  mkdirSync(out, { recursive: true });
  // a picture of an earlier run must not pass for one of this run
  for (const file of names.flatMap((name) => namesOf(name, widths, languages))) rmSync(path.join(out, file), { force: true });

  await build(here, project);
  console.error('starting the server and Chrome');
  const served = await serve(here);
  const port = await between(served, () => place);
  const server = { ...served, port, pair: served.pair.replace(`:${served.port}/`, `:${port}/`) };
  const page = await openPage(here, server);
  const [left, right] = ['page.png', 'window.png'].map((each) => path.join(here.root, each));
  for (const name of names) {
    place = PLACES[name];
    for (const language of languages) {
      page.speak(language, place.preferences);
      for (const width of widths) {
        const file = `${name}-${width}-${language}.png`;
        console.error(file);
        await page.picture(place, width, language, left);
        await windowPicture(here, project, server, place, width, right);
        await page.sideBySide(left, right, width, path.join(out, file));
      }
    }
  }
}

function options() {
  const { values } = parseArgs({ options: { place: { type: 'string' }, out: { type: 'string' }, width: { type: 'string' }, language: { type: 'string' } } });
  if (!values.place || !values.out) throw new Error('--place and --out are both needed');
  const places = values.place.split(',');
  const unknown = places.find((place) => !Object.hasOwn(PLACES, place));
  if (unknown !== undefined) throw new Error(`no place "${unknown}": ${Object.keys(PLACES).join(', ')}`);
  if (process.platform !== 'darwin') throw new Error('the pictures are taken on macOS: headless.sh draws there without the screen');
  const widths = values.width ? values.width.split(',').map(Number) : WIDTHS;
  const languages = values.language ? values.language.split(',') : LANGUAGES;
  if (!widths.every((width) => width >= 320) || !languages.every((language) => LANGUAGES.includes(language))) throw new Error('--width takes pixels, --language fr or en');
  return { places, out: path.resolve(values.out), widths, languages };
}

async function main() {
  let asked: ReturnType<typeof options>;
  try {
    asked = options();
  } catch (error) {
    console.error(`${(error as Error).message}\n${USAGE}`);
    process.exit(2);
  }
  const here = throwaway();
  try {
    await take(here, asked);
    console.log(asked.places.flatMap((place) => namesOf(place, asked.widths, asked.languages)).map((file) => path.join(asked.out, file)).join('\n'));
  } catch (error) {
    // after Ctrl+C everything fails at once: that is no news
    if (!here.interrupted()) console.error((error as Error).message);
    process.exitCode = 1;
  } finally {
    await here.remove();
  }
  // the sockets to what was stopped would hold the process open
  if (!here.interrupted()) process.exit();
}

if (process.argv[1] && path.resolve(process.argv[1]) === import.meta.filename) await main();
