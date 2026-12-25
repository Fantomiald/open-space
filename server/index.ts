// The bridge between Open Space (the browser) and Claude Code. It serves the compiled UI and opens a
// WebSocket on /ws. It listens on 127.0.0.1 only, checks Host and Origin, and requires the session cookie
// that the /pair link printed at startup gives to a browser (once: the secret behind it is kept in OFFICE_DIR), or,
// under the phone's Tailscale name, a linked device's cookie and proof (server/devices.ts), whose messages are limited
// to what server/device-scope.ts allows.
//
//   node server/index.ts            Open Space on http://127.0.0.1:4848
//   node server/index.ts --open     ... and opens it in the browser, unless a tab reconnects within a few seconds
//   node server/index.ts --dev      only the bridge (the UI is served by Vite, port 5174)
import type { SecretEntry } from '../shared/secrets.ts';
import { execFile } from 'node:child_process';
import { randomUUID } from 'node:crypto';
import { existsSync, mkdirSync, readFileSync, realpathSync, statSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { inspect } from 'node:util';
import type { WebSocket } from 'ws';
import { defaultFolder } from '../shared/folders.ts';
import { CAPABILITIES } from '../shared/capabilities.ts';
import { sameScript } from '../shared/scripts.ts';
import { keepsScripts, LEAD, parseTeamInput, repoMatches, type TeamRun } from '../shared/teams.ts';
import { machineOf } from '../shared/machines.ts';
import { keepOpenSessions, NO_SECTIONS, renameTagSections, sectionTags } from '../shared/list-sections.ts';
import { isSavedTag, renamedSavedTags } from '../shared/tags.ts';
import { imageOrder, isPermissionMode, MAIN_ACCOUNT, type AccountInfo, type AccountsBrowser, type AppUpdate, type AttentionKind, type ClaudeAccount, type ClaudeInfo, type ClaudeUpdate, type ClientMessage, type LimitQuestion, type ServerMessage, type SessionInfo, type SessionOptions } from '../shared/protocol.ts';
import { countsAtEnd, isFreeApi, KEY_NAMES, runsClaude } from '../shared/api-accounts.ts';
import { Accounts, mainConfig } from './accounts.ts';
import { ACCESS_CHECK_MS, ACCESS_RETRY_MS, accessNews, serveAgain, tailscaleState, type AccessState, type AccessWatch, type TailscaleSeen } from '../shared/access.ts';
import { createAsideRunner } from './aside.ts';
import { createTagger } from './auto-tag.ts';
import { createTitler } from './auto-title.ts';
import { AbsenceWatch } from './absence.ts';
import { createResultWriter } from './turn-result.ts';
import { AWAY_MS } from '../shared/absence.ts';
import { type ClaudeBinary, createCatalogProbe, createProcessFactory, findClaude, readAccount, readVersion, runAuth, runUpdate } from './claude-process.ts';
import { loadConfig } from './config.ts';
import { Crew } from './crew.ts';
import { Agents } from './agents.ts';
import { changedSettings } from '../shared/claude-settings.ts';
import { readClaudeDefaults } from './claude-settings.ts';
import { buildClaudeEnvironment, withoutClaudeOnly } from './environment.ts';
import { accountRelay, agentClis, BUILT_IN_CLIS, newSessionProvider, savedRelays } from '../shared/providers.ts';
import { DEFAULT_MAX_LIVE, sharedPlaces } from '../shared/places.ts';
import { agentLabel, setAddedAgents, Workers } from './workers/registry.ts';
import { codexHome, readCodexDetails } from './workers/codex-info.ts';
import { composeWorkerDetails } from './workers/worker-details.ts';
import { createUsageRefresher } from './workers/reread.ts';
import { agentFile, agentProgram, updateAgent } from './workers/agent-updates.ts';
import { type AgentLaunch, codexAcpScript, createAcpDriver, findAddedAgent, findAgents, findCatalog, findNode, signInState, specOf } from './workers/run.ts';
import { createAcpProcessFactory } from './workers/acp-session.ts';
import { agentModel, agentOn, type WorkerCli, type WorkerDetails, type WorkerLimit, type WorkerModel, type WorkerOption, type WorkerSignIn, workerModelKey } from '../shared/protocol.ts';
import { effortsOf } from '../shared/agent-options.ts';
import type { WorkerDriver } from './workers/types.ts';
import { createWebServer } from './http.ts';
import { mobileUpdatesFolder } from './mobile-updates.ts';
import { closedToExplorer, hiddenPaths, isHiddenPath, keyPaths } from './hidden-files.ts';
import { parseClientMessage, refusal } from './messages.ts';
import { Once } from './once.ts';
import { machineFiles } from './machine-files.ts';
import { MachineRelays } from './machine-relays.ts';
import { Machines } from './machines.ts';
import { allowPhone, forgetPhone, loopbackPolicy, readOrCreateSecret, type Principal } from './security.ts';
import { Devices, offerUrl } from './devices.ts';
import { DeviceAnswers } from './device-answers.ts';
import { deviceMay, deviceMaySwitch, deviceScope, deviceSession } from './device-scope.ts';
import { computerMay, computerScope, fanOut, shownTo, type Caller } from './computer-scope.ts';
import { ApnsTokens, http2Transport, readApnsConfig } from './apns.ts';
import { glanceOf } from './glance.ts';
import { GlanceSender } from './glance-sender.ts';
import { allowable, deniable, parsePushSubscription, PushSender, readOrCreateVapidKeys, type VapidKeys } from './push.ts';
import { isJson } from './json.ts';
import { deviceName, MAX_DEVICES, type DeviceInfo, type DeviceVia } from '../shared/devices.ts';
import { bridgeServed, findTailscale, readTailscale, serveBridge, serveMods, stopServing } from './tailscale.ts';
import { listProjectDirectories, resolveAllowedDirectory, resolveInside, suggestRoots } from './paths.ts';
import { changeFiles, fileAt, listFolder, readSessionFile, revealFile, writeSessionFile } from './files.ts';
import { pathFinder } from './file-mentions.ts';
import { windowsKnownFolders } from './system-folders.ts';
import { SessionManager, TrustNeeded } from './sessions.ts';
import { fromAutomation } from './session-agent.ts';
import { TagRuleRunner, usesPullRequests } from './tag-rule-runner.ts';
import { homeRelativePath } from '../shared/tag-rules.ts';
import { UsageLedger } from './usage.ts';
import { AgentUsage } from './agent-usage.ts';
import { prepareSounds, soundsFolder } from './sounds.ts';
import { attachmentsFolder, keptImage, saveAttachment, SHOWN_EXTENSIONS } from './attachments.ts';
import { saveUpload, uploadPath, uploadsFolder } from './uploads.ts';
import { Messengers } from './messengers.ts';
import { Dictation, dictationHost } from './dictation.ts';
import { ModelStore } from './dictation-model.ts';
import { createTranscriber } from './voice.ts';
import { commitFiles, commitsSince, dropCommits, headOf, inTurn, pushBranch, runGit } from './git.ts';
import { GitPanel } from './git-panel.ts';
import { Awake } from './awake.ts';
import { Lid, macLid } from './lid.ts';
import { wantsNews } from '../shared/app-preferences.ts';
import { askHaiku, haikuArgs, readHaikuAnswer } from './haiku.ts';
import { Autopilot } from './autopilot.ts';
import { Pilots } from './pilot.ts';
import { GithubPullRequests } from './pull-request.ts';
import { nameOfAccount } from './account-names.ts';
import { Forges, PULL_REQUEST_POLL_MS, PullRequests, runCli } from './forges.ts';
import { createMessengerAgent } from './messenger-agent.ts';
import { notify, notifyText, tellDesk } from './notifier.ts';
import { setServerLanguage, st } from './i18n/index.ts';
import type { TurnEnd } from './session.ts';
import { Settings } from './settings.ts';
import { findTerminals, installedEditors, openFolder, openInEditor, openTerminal, openWebPage } from './desktop.ts';
import { createScripts } from './scripts.ts';
import { createShellRunner } from './shell.ts';
import { TerminalManager, type TerminalListener } from './terminal.ts';
import { deleteNote, listNotes, readNote, renameNote, searchNotes, writeNote } from './journal.ts';
import { AutomataWatch } from './automata-watch.ts';
import { rolesFor } from './agent-roles.ts';
import { clockOf, runFirstMessage, runRefusal, Triggers } from './triggers.ts';
import { Teams } from './teams.ts';
import { ModelMemory, OptionMemory } from './worker-models.ts';
import { Seats, SeatTimeout } from './seats.ts';
import { Wakes } from './wakes.ts';
import { KeyFile } from './key-file.ts';
import { TriggerKeys } from './trigger-keys.ts';
import { ACCOUNT_KEY, migrateShelf, pruneShelf, readVaultOwners, Vault, VaultShelf, writeVaultOwners, type KeyShelf, type ShelfKind } from './vault.ts';
import { projectOf } from './worktrees.ts';
import { hookChoices } from './hook-choices.ts';
import { ExternalKey, handleMcp, MCP_SERVER, MCP_SETTINGS, messengerMcpKey, openSpaceMcpConfig, sessionMcpKey, type OpenSpaceApi } from './mcp.ts';
import { changedFields, inputOf, parseTriggerInput, ROLE_NAME, USE_MAC_APPS_TOOL, type RunTune, type Trigger, type TriggersState } from '../shared/triggers.ts';
import { parsePreferences } from './settings.ts';
import type { GhRunner } from './mod-github.ts';
import { callService, ServiceError, type ServiceDeps } from './mod-services.ts';
import { MOD_ACTED, toolOfMod, type ModInfo } from '../shared/mods.ts';
import { ToolCalls } from './tool-calls.ts';
import { Connections } from './connections.ts';
import { relay, relayKey } from './tool-relay.ts';
import { Tools } from './tools.ts';
import { agentRunner, connectionFor, deniedServers, forgetHidden, forgetUses, leaveConnection, namedTools, serversOf, TOOLS, type ToolRunner, type ToolsState } from '../shared/tools.ts';
import { modKey, Mods, modsFolder } from './mods.ts';
import { appCipher, appPort, vaultPlace } from './app-port.ts';
import { installFilter } from './playwright-filter.ts';
import { answerSecrets, installScript, SecretStore, secretsKey } from './secrets.ts';
import { computerCommand, computerHost, computerKey, computerMcpConfig, computerSupport, followSessions, handleComputer, mayUseComputer, translatedDriver } from './computer-mcp.ts';
import { Computers, macDriver } from './computer.ts';
import { AgreedApps } from './computer-agreed.ts';
import { appIcon, appNames, ComputerWatch } from './computer-watch.ts';
import { accountsBrowserOf, Browsers, browserKey, browserMcpConfig, findChrome, openUserChrome, testerAgents, testerLane, userMcpServers } from './browser.ts';
import { IosProjects, SessionPlaces } from './ios-projects.ts';
import { DroppedApps } from './dropped-apps.ts';
import { SimulatorSettingsControl } from './simulator-settings.ts';
import { SimulatorApps, starter } from './simulator-apps.ts';
import { nodeFolder } from './project-node.ts';
import { sourceMark } from './source-mark.ts';
import { androidHome } from './android-sdk.ts';
import { Emulators } from './emulators.ts';
import { Phones } from './phones.ts';
import { run, runDetached, runIn, simulatorHost, Simulators } from './simulators.ts';
import { browserId, keptSitesOf, laneOf, sessionOfBrowser } from '../shared/browser.ts';
import type { SimulatorAppAction } from '../shared/simulator-app.ts';
import { MEDIA } from '../shared/simulator-settings.ts';
import { placeOfSimulator, sessionOfSimulator, SHARED_BUTTONS, type SimulatorState } from '../shared/simulator.ts';
import { maskKnown, redact } from '../shared/redact.ts';
import { ServerLog } from './server-log.ts';

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const VERSION = (() => { try { return String(JSON.parse(readFileSync(path.join(ROOT, 'package.json'), 'utf8')).version); } catch { return '0'; } })();
const DIST = path.join(ROOT, 'dist');
const HOST = '127.0.0.1';
const DEV_PORT = 5174;
const DEV = process.argv.includes('--dev');
const ARC = '/Applications/Arc.app';
const PING_INTERVAL_MS = 25_000;
const MAX_BUFFERED_BYTES = 8_000_000;
/** an open tab retries every 2 s at most, so it is back within this delay; only then does --open open a new one */
const OPEN_IF_ALONE_AFTER_MS = 3000;
/** how often the numbers file is looked at, for the badge on the numbers object (scripts or sessions rewrite it now and then) */
/** how often the installed Claude Code is asked its version */
const CLAUDE_CHECK_MS = 10 * 60_000;
const CONNECTION_CHECK_MS = 30_000;
const WORKER_CHECK_MS = 5 * 60_000;
const REFUSED_CHECK_MS = 30_000;

/** Each place a key of Open Space lives, set as soon as it is made: Settings > Logs masks their values from the first line on. */
const keyStores: { secret?: string; vault?: Vault | null; secretStore?: SecretStore; externalKey?: ExternalKey; triggerKeys?: KeyShelf; modKeys?: KeyShelf; accountKeys?: KeyShelf; toolKeys?: KeyShelf; messengers?: Messengers } = {};
/** The values of a shelf's keys, every owner's. */
const shelfValues = (shelf?: KeyShelf) => (shelf ? Object.keys(shelf.all()).flatMap((owner) => shelf.entries(owner).map((entry) => entry.value)) : []);
/** Every key at hand now: the server's own, the MCP's, those given to the sessions, the vault's, the triggers', the mods' and the chat bots'. */
const knownSecrets = (): string[] => [
  keyStores.secret ?? '', keyStores.externalKey?.current ?? '', ...(keyStores.secretStore?.values() ?? keyStores.vault?.values() ?? []),
  ...shelfValues(keyStores.triggerKeys), ...shelfValues(keyStores.modKeys), ...shelfValues(keyStores.accountKeys), ...shelfValues(keyStores.toolKeys), ...(keyStores.messengers?.tokens() ?? []),
];
/** set while a line goes to the pages: a failure there must not come back as one more line to send */
let pushingLog = false;
const serverLog = new ServerLog({
  known: knownSecrets, home: os.homedir(),
  onAdd: (entry) => {
    if (pushingLog) return;
    pushingLog = true;
    try { sendTo(logReaders, { t: 'logEntry', entry }); } catch { /* never logged: it would come back here */ } finally { pushingLog = false; }
  },
});
/** `live` false: kept for Settings > Logs, not sent to the pages (a failure of their own connection). */
function record(message: string, error: unknown, live: boolean) {
  const detail = error instanceof Error ? error.message : (error ?? '');
  console.error(`  !  ${message}`, detail);
  // a line Settings > Logs cannot keep is still on the console, and never throws from here (uncaughtException)
  try {
    const kept = error instanceof Error ? errorText(error) : typeof detail === 'string' ? detail : inspect(detail);
    serverLog.add('error', 'server', kept === '' ? message : `${message} ${kept}`, { live });
  } catch { /* the console has it */ }
}
/** What Settings > Logs keeps of an error: its stack (else its message), then its cause's. */
function errorText(error: Error): string {
  const own = error.stack ?? error.message;
  if (error.cause === undefined) return own;
  return `${own}\nCaused by: ${error.cause instanceof Error ? (error.cause.stack ?? error.cause.message) : inspect(error.cause)}`;
}
// An unexpected error is logged, never fatal: one bad request must not kill running sessions.
const log = (message: string, error?: unknown) => record(message, error, true);
process.on('unhandledRejection', (reason) => log('unhandled rejection', reason));
process.on('uncaughtException', (error) => log('uncaught exception', error));

const config = loadConfig(process.env, os.homedir());
const secret = readOrCreateSecret(path.join(config.dataDir, 'secret'));
keyStores.secret = secret;
const policy = loopbackPolicy(DEV ? [config.port, DEV_PORT] : [config.port], secret);
let claude = await findClaude();
// the compiled UI's version: an open tab reloads itself when it changes
const BUILD = (() => { try { return String(Math.round(statSync(path.join(DIST, 'index.html')).mtimeMs)); } catch { return 'dev'; } })();

/** this run of the server, told to a linked computer (hello.boot): what it sent to another run is not sent again */
const BOOT = randomUUID();
/** every open WebSocket, and who it is: a browser of this computer, or a linked device (whose messages go through shownTo) */
const clients = new Map<WebSocket, Caller>();
/** the messages of the linked computers already applied (server/once.ts) */
const once = new Once();
const logReaders = new Set<WebSocket>();
/**
 * per tab: whether it is in front, and when its user last touched it (a browser of this computer only); no macOS
 * notification while one is in front (the page rings instead), none to the phones while this computer's is in use (server/push.ts)
 */
const presence = new Map<WebSocket, { active: boolean; inputAt: number; inBrowser: boolean }>();
/** the phones' notifications for a session's event (pushSender, set up once the devices are): nothing before */
let pushAttention: (kind: AttentionKind, session: SessionInfo) => void = () => {};
/** a session or a phone changed: the native app's Live Activity and widget may have to (glanceSender, set up once the devices are): nothing before */
let glanceChanged: () => void = () => {};
/** the phones' notification for a question of Claude's usage limit (pushSender): nothing before */
let pushLimitQuestion: (question: LimitQuestion, words: { title: string; body: string }) => void = () => {};
/** The pages of Atrium in front: a notification is then for them, not a macOS banner. */
const pagesInFront = () => [...presence].flatMap(([socket, page]) => (page.active ? [socket] : []));
const pageInFront = () => pagesInFront().length > 0;
/** A notice about a session to the phones (pushSender, set up once the devices are): nothing before. */
let pushNotice: (title: string, body: string, sessionId: string | undefined, kind: AttentionKind, brief?: string) => void = () => {};
const settings = new Settings(path.join(config.dataDir, 'settings.json'));
await settings.load();
setServerLanguage(settings.preferences.language ?? 'fr');
// the folders sessions may run in: OFFICE_ROOTS when set, else the user's choice (the session manager reads config.roots)
const applyRoots = () => { if (!config.rootsLocked) config.roots = settings.preferences.roots.filter((root) => existsSync(root)); };
applyRoots();
// how many sessions may be alive at once: OFFICE_MAX_LIVE when set, else the user's choice (read live, like the roots)
const applyMaxLive = () => { if (!config.maxLiveLocked) config.maxLive = settings.preferences.maxLive ?? DEFAULT_MAX_LIVE; };
applyMaxLive();
// the mods' folder, where sessions run too (server/mods.ts), by its real path: what a session running there has as its own
mkdirSync(modsFolder(config.dataDir), { recursive: true, mode: 0o700 });
const modsRoot = realpathSync(modsFolder(config.dataDir));
/** The mods' folder and the one the user chose for the worktrees: sessions run there too. */
const applyOwnRoots = () => {
  const { worktreesFolder } = settings.preferences;
  try {
    if (worktreesFolder) mkdirSync(worktreesFolder, { recursive: true });
    config.ownRoots = [modsRoot, ...(worktreesFolder ? [realpathSync(worktreesFolder)] : [])];
  } catch (error) {
    config.ownRoots = [modsRoot];
    console.error(`Atrium: cannot use the worktrees' folder ${worktreesFolder}`, error);
  }
};
applyOwnRoots();
/** set once a stop signal arrived: no new message is handled, no new process starts */
let stopping = false;

/** A new Open Space the Mac app found, as it last said. */
let appUpdate: AppUpdate | null = null;
appPort?.on('message', ({ data }) => {
  if (data.t !== 'update') return;
  appUpdate = data.update;
  broadcast({ t: 'appUpdate', update: appUpdate });
});

/**
 * A message about to be sent (called once per send): a toast leaves with the keys it might name masked (those of 4
 * characters or more: shorter ones would hide ordinary words on screen) and is kept once for Settings > Logs; any
 * other message as it is. Never throws: when the keys cannot be read, the toast still goes, redacted without them.
 */
function outgoing(message: ServerMessage): ServerMessage {
  if (message.t !== 'toast') return message;
  try {
    const known = knownSecrets();
    serverLog.add(message.kind, 'toast', message.text, { known });
    return { ...message, text: maskKnown(message.text, known, { short: false }) };
  } catch {
    return { ...message, text: redact(message.text) };
  }
}

/** the machines this computer drives, and what passes between its pages and them (server/machine-relays.ts) */
const machines = new Machines(path.join(config.dataDir, 'machines.json'));
const machineRelays = new MachineRelays({
  machines, version: VERSION,
  as: deviceName(os.hostname().replace(/\.local$/i, '')) ?? 'Atrium',
  onChange: () => broadcast(machineRelays.message()),
  onAttention: tellAttention,
});

/** A session, of this computer or of a machine, starts to wait for the user: the desktop when no page is in front, and the phones. */
function tellAttention(kind: AttentionKind, session: SessionInfo) {
  if (!wantsNews(kind, settings.preferences)) return;
  if (settings.notifications && !pageInFront()) notify(session, kind, log);
  pushAttention(kind, session);
}

/** What the desktop lets the linked devices do now (Settings > Devices): read at each message, so a change applies at once. */
const devicePermissions = () => settings.preferences.devicePermissions;

function broadcast(message: ServerMessage, to: 'all' | 'master' = 'all') {
  sendTo(clients.keys(), message, to);
  if (message.t === 'session' || message.t === 'forgotten') glanceChanged();
  if (message.t === 'session' && iosPlaces.moved(message.session.id, isOver(message.session) ? null : message.session.cwd)) setImmediate(lookForIosFolders);
  if (message.t === 'forgotten') iosPlaces.forget(message.sessionId);
}

function sendTo(targets: Iterable<WebSocket>, message: ServerMessage, to: 'all' | 'master' = 'all') {
  const sent = outgoing(message);
  const payload = JSON.stringify(sent);
  // what a phone and a linked computer get of it, each worked out once (computer-scope.ts, device-scope.ts)
  const payloadFor = fanOut(message, payload, devicePermissions(), to);
  for (const client of targets) {
    const caller = clients.get(client);
    if (!caller || client.readyState !== client.OPEN) continue;
    // a client that does not read (frozen tab) must not make the bridge accumulate memory
    if (client.bufferedAmount > MAX_BUFFERED_BYTES) { client.terminate(); continue; }
    const found = payloadFor(caller);
    if (found) client.send(found);
  }
}

// the apps of the Mac, for the sessions the user turned them on for (server/computer.ts, server/computer-mcp.ts)
const sessionOf = (sessionId: string) => sessions.list().find((session) => session.id === sessionId);
const planMode = (sessionId: string) => sessionOf(sessionId)?.permissionMode === 'plan';
const computerFolder = path.join(config.dataDir, 'computer');
const computerSupported = computerSupport(process.platform, os.release());
const cardsTold = new Set<string>();
/** the sessions that have them on, as last told: their processes change only when this does */
const computerOn = new Set<string>();
const computers = new Computers({
  folder: computerFolder,
  driver: translatedDriver(macDriver(computerFolder), (message, error) => log(message, error)),
  watch: (onReading) => new ComputerWatch(onReading),
  support: computerSupported,
  // read with each state: a terminal without a name is named in the language of the settings
  get host() { return computerHost(!!appPort, process.env); },
  planMode,
  atriumInBrowser: () => [...presence].some(([socket, page]) => page.inBrowser && clients.get(socket)?.kind === 'master'),
  isAtriumPage: (url) => ['127.0.0.1', 'localhost'].some((host) => url.startsWith(`http://${host}:${config.port}/`)),
  inTurn: (sessionId) => ['starting', 'work', 'perm'].includes(sessionOf(sessionId)?.state ?? ''),
  appNames,
  appIcon,
  always: new AgreedApps(path.join(config.dataDir, 'computer-apps.json'), (message) => log(message, null)),
  onApps: (apps) => broadcast({ t: 'computerApps', apps }, 'master'),
  interrupt: (sessionId) => sessions.interrupt(sessionId),
  onState: (sessionId, computer) => {
    broadcast({ t: 'computer', sessionId, computer });
    const on = computer?.on === true;
    if (on !== computerOn.has(sessionId)) {
      if (on) computerOn.add(sessionId);
      else computerOn.delete(sessionId);
      // not from within a session's own news, which may be what turned it off
      if (!stopping) queueMicrotask(() => sessions.computerChanged(sessionId));
    }
    const card = computer?.card;
    if (!card || cardsTold.has(card.id)) return;
    cardsTold.add(card.id);
    tellScreen(sessionOf(sessionId)?.name ?? '', st.computer.asks(card.app.name), sessionId);
  },
  log: (message, error) => log(message, error),
});
const followComputer = followSessions(computers);
/** the sessions whose use_mac_apps the user just allowed at the Mac: a yes from a phone, Telegram or the Claude app is none */
const macAgreed = new Set<string>();
const computerMcp = (sessionId: string) => (computers.state(sessionId)?.on ? computerMcpConfig(`http://${HOST}:${config.port}/computer/${sessionId}/${computerKey(secret, sessionId)}`) : undefined);

const browsers = new Browsers({
  chrome: findChrome(process.env),
  folder: path.join(config.dataDir, 'browsers'),
  onState: (id, browser) => broadcast({ t: 'browser', sessionId: sessionOfBrowser(id), lane: laneOf(id), browser }),
  log,
  keptSites: () => settings.preferences.keptSites,
});
function phoneChanged(sessionId: string, simulator: SimulatorState | null) {
  broadcast({ t: 'simulator', sessionId, simulator });
  if (placeOfSimulator(sessionId)) simulatorApps.besideChanged(sessionOfSimulator(sessionId), simulator);
  else simulatorApps.deviceChanged(sessionId, simulator);
}
const SIMULATOR_HOST = path.join(import.meta.dirname, 'simulator-host.ts');
const iosSimulators: Simulators = new Simulators({
  platform: process.platform, arch: process.arch,
  file: path.join(config.dataDir, 'simulators.json'),
  host: simulatorHost(SIMULATOR_HOST), lightHost: simulatorHost(SIMULATOR_HOST, true),
  run, runDetached,
  onState: phoneChanged, held: (sessionId) => emulators.holding(sessionId),
  onSupport: (support) => broadcast({ t: 'simulatorSupport', support }),
  log,
});
const emulators: Emulators = new Emulators({
  platform: process.platform, env: process.env, file: path.join(config.dataDir, 'emulators.json'), run, runDetached,
  held: (sessionId) => iosSimulators.holding(sessionId), onState: phoneChanged,
  onSupport: (support) => broadcast({ t: 'androidSupport', support }), log,
});
const simulators = new Phones(iosSimulators, emulators, (sessionId) => phoneChanged(sessionId, null));
/** The device live in a session, or beside its own. */
const liveSimulator = (id: string) => { const shown = simulators.states()[id]; return shown?.phase === 'live' ? shown.udid : null; };
/** what a build of a project may read: never the server's own environment */
const codeEnvironment = { ...androidHome(process.env), ...withoutClaudeOnly(buildClaudeEnvironment(process.env, config.passthrough)), EXPO_NO_TELEMETRY: '1' };
const simulatorApps: SimulatorApps = new SimulatorApps({
  file: path.join(config.dataDir, 'simulator-apps.json'), timesFile: path.join(config.dataDir, 'simulator-launches.json'), nodeFor: (root) => nodeFolder(root, runIn(codeEnvironment)),
  run: runIn(codeEnvironment), start: starter(codeEnvironment),
  folderOf: (sessionId) => (sessions.list().some((session) => session.id === sessionId && !isOver(session)) ? sessions.codeFolder(sessionId) : null),
  device: (sessionId, kind) => simulators.ensure(sessionId, kind),
  adb: (udid) => emulators.adbOf(udid),
  followAdb: (udid, args, onLine) => { const { program, before, env } = emulators.adbFor(udid); return starter(env)(program, [...before, ...args], { onLine }); },
  liveDevice: liveSimulator,
  beside: (sessionId) => simulators.liveOf(sessionId).filter((id) => id !== sessionId).flatMap((id) => liveSimulator(id) ?? []),
  mark: sourceMark,
  onState: (sessionId, app) => broadcast({ t: 'simulatorApp', sessionId, app }),
  onLog: (sessionId, entries, cleared) => broadcast({ t: 'simulatorLog', sessionId, entries, cleared }),
  log,
});
const droppedApps = new DroppedApps();
const simulatorSettings = new SimulatorSettingsControl({
  run, devices: path.join(os.homedir(), 'Library', 'Developer', 'CoreSimulator', 'Devices'),
  liveDevice: liveSimulator,
  adb: (udid) => emulators.adbOf(udid),
  appOf: (id) => simulatorApps.states()[sessionOfSimulator(id)]?.bundleId ?? null,
  media: (upload) => { const file = uploadPath(uploadsFolder(config.dataDir), upload); return file && MEDIA.test(file) ? file : null; },
  erase: (sessionId) => simulators.erase(sessionId),
  onState: (sessionId, settings) => broadcast({ t: 'simulatorSettings', sessionId, settings }),
});
Promise.all([iosSimulators.init(), emulators.init()]).catch((error: unknown) => log('cannot look for the simulators', error));
/** the sessions' folders with an iOS app: their windows show the Simulator tab */
const iosProjects = new IosProjects();
const iosPlaces = new SessionPlaces();
let iosFolders: string[] = [];
function lookForIosFolders() {
  const found = iosProjects.among(sessions.list().filter((session) => !isOver(session)).map((session) => session.cwd));
  if (found.join('\n') === iosFolders.join('\n')) return;
  iosFolders = found;
  broadcast({ t: 'iosFolders', folders: found });
}
const mcpServers = userMcpServers(path.join(os.homedir(), '.claude.json'));
/** A session at rest or ended: no simulator for it, nothing would shut it down. */
const isOver = (session: SessionInfo) => session.state === 'closed' || session.resting === true;
const stopSimulator = (sessionId: string) => { simulatorApps.leave(sessionId, true); simulators.stopAll(sessionId).catch((error: unknown) => log('cannot stop the simulator of a session', error)); };
/** the key to the shared browser (server/shared-browser.ts), apart from the session's own: a restricted session never gets it */
const sharedKey = (sessionId: string) => browserKey(secret, `shared:${sessionId}`);
/**
 * where a session's Playwright finds its browser: Open Space launches it on the first call (see server/browser.ts); and
 * the browser of the user's own accounts chosen in the settings, the shared one or their Chrome through Claude in Chrome,
 * unless the session's folder was not trusted
 */
function browserMcp(sessionId: string, untrusted: boolean, chosen: AccountsBrowser) {
  const accounts = accountsBrowserOf(chosen, untrusted);
  const chrome = accounts === 'chrome' ? { chrome: true } : {};
  if (!browsers.available) return chrome;
  const endpoint = `http://${HOST}:${config.port}/browser/${sessionId}/cdp/${browserKey(secret, sessionId)}`;
  const shared = accounts === 'shared' ? `http://${HOST}:${config.port}/browser/${sessionId}/shared/${sharedKey(sessionId)}` : undefined;
  return { ...chrome, mcpConfig: browserMcpConfig(endpoint, mcpServers(), shared, playwrightFilter), agents: testerAgents(endpoint, mcpServers(), st.prompt.tester, shared, accounts === 'chrome', playwrightFilter) };
}

/** the keys kept beyond a session (server/vault.ts): only inside the desktop app, with a real keyring; otherwise every key stays in memory */
const vaultAt = vaultPlace(process.env);
const vault = vaultAt && appPort ? await Vault.open(vaultAt.file, appCipher(appPort), vaultAt.storage) : null;
keyStores.vault = vault;
/** the keys the user gives the sessions, and the os-secret command that uses them (server/secrets.ts) */
const secretStore = new SecretStore((sessionId) => sessions.secretsChanged(sessionId), Date.now, {
  vault,
  place: (sessionId) => {
    const place = sessions.placeOf(sessionId);
    // a session an agent or a program started gets the box every time, like one of a folder not trusted
    return place && { name: place.name, project: place.project ?? projectOf(place.cwd), trigger: place.trigger, untrusted: place.untrusted || place.spawned };
  },
  // the API accounts of Settings > Accounts, offered under the variable their provider's programs read (accounts: below, read at each ask)
  accounts: () => accounts.list().flatMap((account) => {
    const envName = account.api && KEY_NAMES[account.api.provider];
    return envName ? [{ envName, account: account.id, name: account.name }] : [];
  }),
});
keyStores.secretStore = secretStore;
setInterval(() => secretStore.sweep(), 60_000).unref();
/** Where the keys of each trigger or each mod live: the vault, once the file they were in is moved there; else that file. */
async function keyShelf(kind: ShelfKind, file: string): Promise<KeyShelf> {
  const own = new KeyFile(path.join(config.dataDir, file));
  if (!vault) return own;
  try {
    await migrateShelf(path.join(config.dataDir, file), own, new VaultShelf(vault, kind), vault);
  } catch (error) {
    // the file stays the keys' home for this start: the next one tries again, never over a value the vault holds
    log(`cannot move ${file} into the keys vault`, error);
    return own;
  }
  return new VaultShelf(vault, kind);
}
/** the names of the vault's trigger and mod keys, for Open Space started without its app (server/vault.ts VaultOwners) */
const VAULT_OWNERS = path.join(config.dataDir, 'vault-keys.json');
const vaultElsewhere = vault ? null : readVaultOwners(VAULT_OWNERS);
/** Whether a JSON file reads, or is not there yet. */
function readableOrMissing(file: string) {
  try { JSON.parse(readFileSync(file, 'utf8')); return true; } catch (error) { return (error as NodeJS.ErrnoException).code === 'ENOENT'; }
}
const keysMessage = (): ServerMessage => ({ t: 'keys', state: { storage: vault?.storage ?? 'memory', keys: vault?.list() ?? [], trashedMods: mods.inTrash(), ...(vaultElsewhere ? { unreachable: vaultElsewhere } : {}) } });
const secretsBin = installScript(config.dataDir);
/** the filter around the sessions' Playwright servers, which hides their keys in what those answer (server/playwright-filter.ts) */
const playwrightFilter = installFilter(config.dataDir);
function secretsEnv(sessionId: string): Record<string, string> {
  const searchPath = buildClaudeEnvironment(process.env, config.passthrough).PATH;
  return {
    OPEN_SPACE_SECRETS: `http://${HOST}:${config.port}/secrets/${sessionId}/${secretsKey(secret, sessionId)}`,
    PATH: searchPath ? `${secretsBin}${path.delimiter}${searchPath}` : secretsBin,
  };
}

const HIDDEN_FILES = [...hiddenPaths(config.dataDir), ...(vaultAt ? [vaultAt.file] : [])];
const KEY_FILES = [...keyPaths(config.dataDir), ...(vaultAt ? [vaultAt.file] : [])];

const crew = new Crew(path.join(config.dataDir, 'crew.json'));
await crew.load();
const agents = new Agents(path.join(config.dataDir, 'agents.json'));
await agents.load();
const adoptedAgents = await agents.adopt(crew.legacyAgents());
await crew.dropLegacyAgents();
const agentsMessage = (): ServerMessage => ({ t: 'agents', agents: agents.list() });

const accountKeys = await keyShelf('account', 'account-keys.json');
keyStores.accountKeys = accountKeys;
const accountKey = (id: string) => accountKeys.entries(id).find((entry) => entry.name === ACCOUNT_KEY)?.value ?? '';
const accounts = new Accounts({ dataDir: config.dataDir, env: process.env, keyOf: accountKey });
await accounts.load();
/** what `claude auth status` last said of each added account, and a sign-in under way or failed */
const accountStates = new Map<string, ClaudeAccount>();
const accountName = (id: string) => accounts.list().find((each) => each.id === id)?.name ?? '';
/** the default account, while it is still there */
const defaultAccount = () => (accounts.has(settings.preferences.defaultAccount) ? settings.preferences.defaultAccount : MAIN_ACCOUNT);
/** The account a trigger's run starts on: its own, else the automatons' one, else none (the default account, with its fallback). */
function runAccount(own: string): { account?: string } {
  const chosen = own || settings.preferences.automataAccount;
  const id = chosen === 'main' ? MAIN_ACCOUNT : chosen;
  return chosen && accounts.has(id) ? { account: id } : {};
}
const stateOf = (id: string) => (id ? accountStates.get(id) : account);
const foundEmail = (id: string) => {
  const state = stateOf(id);
  return state?.loggedIn ? state.email || undefined : undefined;
};
/** Signed in now as another email than the one it was first seen with: nothing starts on it until the user confirms. */
function movedAccount(id: string): { was: string; now: string } | undefined {
  const now = foundEmail(id);
  const was = accounts.pinnedEmail(id);
  return now && was && now.toLowerCase() !== was.toLowerCase() ? { was, now } : undefined;
}
async function pinFirstEmail(id: string) {
  const email = foundEmail(id);
  if (email && !accounts.pinnedEmail(id)) await accounts.pin(id, email);
}
const pinned = (id: string) => {
  const email = accounts.pinnedEmail(id);
  return email ? { pinnedEmail: email } : {};
};
const refused = (id: string): { expired?: true } => (sessions.signedOutAccounts().has(id) ? { expired: true } : {});
const accountsList = (): AccountInfo[] => [
  { ...(account ?? { loggedIn: false }), id: MAIN_ACCOUNT, name: accounts.mainName(), quota: sessions.quotaOf(MAIN_ACCOUNT), color: accounts.colorOf(MAIN_ACCOUNT), ...pinned(MAIN_ACCOUNT), ...refused(MAIN_ACCOUNT) },
  ...accounts.list().map((each) => (each.api
    ? { loggedIn: !!accountKey(each.id), id: each.id, name: each.name, quota: null, api: each.api, spent: accounts.spentOf(each.id, Date.now()), uncounted: accounts.uncountedOf(each.id, Date.now()) }
    : { ...(accountStates.get(each.id) ?? { loggedIn: false }), id: each.id, name: each.name, quota: sessions.quotaOf(each.id), color: accounts.colorOf(each.id), ...pinned(each.id), ...refused(each.id) })),
];
const broadcastAccounts = () => broadcast({ t: 'accounts', accounts: accountsList() });
const accountEnv = (id: string) => ({ ...buildClaudeEnvironment(process.env, config.passthrough), ...accounts.env(id) });
/** Reads again who each added account is signed in as. */
async function checkAccounts() {
  if (!claude) return;
  const { path: file } = claude;
  await Promise.all(accounts.list().map(async ({ id, api }) => {
    if (api || accountStates.get(id)?.busy) return;
    accountStates.set(id, await readAccount(file, accountEnv(id)) ?? { loggedIn: false });
    await pinFirstEmail(id);
  }));
  broadcastAccounts();
}
const signings = new Map<string, AbortController>();
/** A login asked again starts over: the page of the one before may have been closed. `superseded`: another one took its place. */
async function runSigning(id: string, action: 'login' | 'logout'): Promise<{ failed?: string; superseded?: true }> {
  if (!claude) return { superseded: true };
  signings.get(id)?.abort();
  const own = new AbortController();
  signings.set(id, own);
  let failed: string | undefined;
  try {
    await runAuth(claude.path, accountEnv(id), action, own.signal);
  } catch (error) {
    failed = error instanceof Error ? error.message : String(error);
  }
  if (signings.get(id) !== own) return { superseded: true };
  signings.delete(id);
  return { failed };
}
const canSign = (id: string, action: 'login' | 'logout') => !!claude && !accounts.apiOf(id) && (action === 'login' || !signings.has(id));
/** The sessions its refused sign-in had stopped go on, unless it is now signed in as someone else (confirmAccount). */
function resumeSignedIn(id: string) {
  if (stateOf(id)?.loggedIn && !movedAccount(id)) sessions.accountSignedIn(id);
}
/** what the sign-in of each refused account said of its end when it was refused: another end is a new sign-in, made in a terminal */
const refusedUntil = new Map<string, string | undefined>();
function resumeSignedInElsewhere() {
  const refusedNow = sessions.signedOutAccounts();
  for (const id of refusedUntil.keys()) if (!refusedNow.has(id)) refusedUntil.delete(id);
  for (const id of refusedNow) {
    const until = stateOf(id)?.signedInUntil;
    if (!refusedUntil.has(id)) refusedUntil.set(id, until);
    else if (until && until !== refusedUntil.get(id)) resumeSignedIn(id);
  }
}
/** Signs an added account in or out (the browser opens for a sign-in), then reads it again. */
async function signAccount(id: string, action: 'login' | 'logout') {
  if (!claude || !canSign(id, action)) return;
  accountStates.set(id, { ...(accountStates.get(id) ?? { loggedIn: false }), busy: action, failed: undefined });
  broadcastAccounts();
  const { failed, superseded } = await runSigning(id, action);
  if (superseded) return;
  accountStates.set(id, { ...(await readAccount(claude.path, accountEnv(id)) ?? { loggedIn: false }), ...(failed ? { failed } : {}) });
  await pinFirstEmail(id);
  if (action === 'login' && !failed) resumeSignedIn(id);
  broadcastAccounts();
}
/** the tools Open Space is signed in to itself, for every agent (the Tools page); their tokens in the vault, else in a file */
const toolKeys = await keyShelf('tool', 'tool-keys.json');
keyStores.toolKeys = toolKeys;
const connections = new Connections({
  file: path.join(config.dataDir, 'connections.json'), keys: toolKeys, redirect: `http://${HOST}:${config.port}/relay/callback`, openBrowser: openWebPage, log,
  changed: () => tellTools(),
  removed: (gone) => {
    const { toolUses } = settings.preferences;
    const runners = [MAIN_ACCOUNT, ...accounts.list().map((each) => each.id), ...agentsReady().map(agentRunner)];
    void applyPreferences({ toolUses: gone.last ? forgetUses(toolUses, gone) : leaveConnection(toolUses, runners, gone) });
    mods.announce();
  },
  taken: (name) => tools.state().servers.some((server) => server.name === name),
  nameFor: ({ id, tool }) => nameOfAccount(tool, (name, args) => toolCalls.call(id, name, args)),
});
pruneShelf(toolKeys, (id) => connections.has(id));
const toolCalls = new ToolCalls(connections);
const toolsState = (): ToolsState => ({ ...tools.state(), connected: connections.tools() });
function tellTools() { broadcast({ t: 'tools', state: toolsState() }); }
/** the connection a session of `runner` uses of each tool, by the tool's name */
const connectionsOf = (runner: ToolRunner) => connections.tools().flatMap((tool) => {
  const used = connectionFor(tool, settings.preferences.toolUses, runner);
  return used ? [{ name: tool.name, id: used.id }] : [];
});
/** whether a session may reach a connection now: its tool not turned off since for the account or agent it is on */
function reachesTool(sessionId: string, connection: string): boolean {
  const session = sessions.list().find((each) => each.id === sessionId), name = connections.nameOf(connection);
  if (!session || session.untrusted || !name) return false;
  return connectionsOf(session.provider ? agentRunner(session.provider) : session.account ?? MAIN_ACCOUNT).some((used) => used.name === name);
}
/** the MCP servers the user's Claude Code has (the Tools page), removed and signed in to by Claude Code itself */
const tools = new Tools({
  claude: () => claude?.path,
  env: accountEnv,
  accounts: () => [MAIN_ACCOUNT, ...accounts.list().map((each) => each.id)],
  file: mainConfig(process.env).globalFile,
  folder: path.join(config.dataDir, 'empty'),
  changed: () => tellTools(),
  removed: (name) => { if (settings.preferences.hiddenServers) void applyPreferences({ hiddenServers: forgetHidden(settings.preferences.hiddenServers, { server: name }) }); },
});
/** the integrated terminal's shells (server/terminal.ts): the environment Claude Code gets, so no key of the shell that started the bridge */
const terminals = new TerminalManager({ environment: buildClaudeEnvironment(process.env, config.passthrough), kind: () => settings.preferences.terminal, broadcast, log });
await terminals.init();

let teamsLater: Teams | undefined;
let tagRuleRunner: TagRuleRunner | undefined;
let gitPanel: GitPanel | undefined;
let pilots: Pilots | undefined;
let autopilots: Autopilot | undefined;
let pipelineRuns: () => readonly TeamRun[] = () => [];
/** the agents found and signed in, once they are looked for (below) */
const updatingAgents = new Set<WorkerCli>();
let agentsReady = (): WorkerCli[] => [];
let agentsFound = (): WorkerCli[] => [];
const claudeRunners = (binary: ClaudeBinary) => {
  const environment = buildClaudeEnvironment(process.env, config.passthrough);
  return { spawnProcess: createProcessFactory(binary, environment), probeCatalog: createCatalogProbe(binary, environment), askAside: createAsideRunner(binary, environment), tagger: createTagger(binary, environment), resultWriter: createResultWriter(binary, environment), titler: createTitler(binary, environment) };
};
const agentUsage = new AgentUsage({ file: path.join(config.dataDir, 'agent-usage.json'), log });
const sessions = new SessionManager({
  agentTurn: (turn) => agentUsage.record(turn),
  config,
  teamNames: (runId) => teams.namesOf(runId),
  pipelines: () => pipelineRuns().flatMap((run) => (!run.ended && run.leadSessionId ? [{ id: run.id, name: run.teamName, tags: run.tags ?? [], leadSessionId: run.leadSessionId }] : [])),
  accounts: {
    env: (id) => accounts.env(id), has: (id) => accounts.has(id), nameOf: (id) => (id ? accountName(id) : accounts.mainName()) || account?.email || 'main',
    ids: () => accounts.list().map((each) => each.id), signedIn: (id) => (id ? accountStates.get(id)?.loggedIn : account?.loggedIn) === true && !movedAccount(id) && !sessions.signedOutAccounts().has(id),
    moved: movedAccount,
    onKey: (id) => !!accounts.apiOf(id), runsClaude: (id) => runsClaude(accounts.apiOf(id)), overBudget: (id) => accounts.overBudget(id, Date.now()), free: (id) => isFreeApi(accounts.apiOf(id)),
    settles: (id) => countsAtEnd(accounts.apiOf(id)),
    spend: (id, dollars, uncounted) => { if (accounts.apiOf(id)) void accounts.spend(id, dollars, Date.now(), uncounted).then(broadcastAccounts); },
  },
  accountFallback: () => settings.preferences.accountFallback,
  providerFallback: () => settings.preferences.providerFallback,
  providerFallbackOrder: () => savedRelays(settings.preferences),
  relaysOff: () => settings.preferences.relaysOff ?? [],
  defaultProvider: () => settings.preferences.defaultProvider ?? 'claude',
  agentsReady: () => agentsReady(),
  agentsFound: () => agentsFound(),
  agentOff: (cli) => !agentOn(cli, settings.preferences),
  onLimitQuestion: (question, words) => pushLimitQuestion(question, words),
  defaultAccount,
  hiddenServers: (id) => deniedServers(toolsState(), id, settings.preferences.hiddenServers),
  toolServers: (sessionId, runner) => Object.fromEntries(connectionsOf(runner).map(({ name, id }) => [name, `http://${HOST}:${config.port}/relay/${sessionId}/${id}/${relayKey(secret, sessionId, id)}`])),
  tools: (runner, claude) => namedTools(serversOf(toolsState(), runner, claude, { uses: settings.preferences.toolUses, hidden: settings.preferences.hiddenServers }), !!settings.preferences.forges?.github),
  onAccountQuota: () => broadcastAccounts(),
  onSignInChanged: () => broadcastAccounts(),
  ...(claude ? claudeRunners(claude) : { spawnProcess: null }),
  autoTag: () => settings.preferences.autoTag,
  tagRule: () => settings.preferences.autoTagRule,
  tagChoices: () => {
    const { savedTags, sectionsByTag, listSections } = settings.preferences;
    const fromSections = sectionsByTag ? sectionTags(listSections ?? NO_SECTIONS).filter((name) => !isSavedTag(savedTags, name)).map((name) => ({ name, hint: '' })) : [];
    return [...savedTags, ...fromSections];
  },
  tagFallback: () => (settings.preferences.savedTags.length ? settings.preferences.autoTagFallback : 'set'),
  remoteByDefault: () => settings.preferences.remoteByDefault,
  accountsBrowser: () => settings.preferences.accountsBrowser,
  openUserChrome: () => openUserChrome(),
  runShell: createShellRunner(buildClaudeEnvironment(process.env, config.passthrough)),
  identity: () => ({ user: crew.selfName ?? '', note: settings.preferences.agentNote }),
  agentWays: (id) => { const agent = agents.get(id); return agent ? { prompt: agent.prompt, skills: agent.skills } : undefined; },
  claudeSettings: () => settings.preferences.claude,
  hidden: HIDDEN_FILES,
  promptSuggestions: () => settings.preferences.promptSuggestions,
  runPermissionMs: () => settings.preferences.runPermissionMinutes * 60_000,
  // a forgotten session's tabs go with it, whatever forgot it (a merge, a failed first message)...
  broadcast: (message) => {
    if (message.t === 'session') {
      tagRuleRunner?.consider(message.session);
      followComputer(message.session);
      // however it ends (rest, end, a run capped, a branch merged), its simulator goes with it
      if (isOver(message.session)) stopSimulator(message.session.id);
    }
    if (message.t === 'forgotten') {
      computers.forget(message.sessionId);
      tagRuleRunner?.forget(message.sessionId);
      terminals.closeSession(message.sessionId);
      stopSimulator(message.sessionId);
      dropClosedFromSections().catch((error: unknown) => log('cannot update the list sections', error));
    }
    broadcast(message);
  },
  // ...and before its worktree is removed, once that is safe: a shell standing in the folder would keep Windows from removing it
  beforeWorktreeRemoval: (sessionId) => terminals.closeSession(sessionId),
  log,
  onFiles: (sessionId, caption, files, result, generated) => { void teams.filesSent(sessionId, caption, files, result, generated); },
  onPage: (sessionId, page) => { void teams.pagePublished(sessionId, page); },
  onAttention: tellAttention,
  browserMcp,
  computerMcp,
  // the open-space MCP server (server/mcp.ts), for the sessions whose folder was trusted: a restricted one could
  // otherwise start sessions or triggers elsewhere
  openSpaceMcp: (sessionId, untrusted) => (untrusted ? undefined : openSpaceMcpConfig(`http://${HOST}:${config.port}/mcp/${sessionId}/${sessionMcpKey(secret, sessionId)}`)),
  secrets: { store: secretStore, env: secretsEnv },
  keepCheckpoints: () => settings.preferences.keepCheckpoints !== false,
  worktrees: () => settings.preferences,
  // a tester is done (its report given, or stopped): its browser goes with it, rather than staying in the views
  onTurnEnd: (sessionId, how) => {
    simulatorApps.turnEnded(sessionId).catch((error: unknown) => log('cannot launch the app again', error));
    void teamsLater?.turnEnded(sessionId, how);
    computers.turnEnded(sessionId);
    macAgreed.delete(sessionId);
    gitTurnEnded(sessionId, how).catch((error: unknown) => log('git panel', error));
    refreshUsageOf(sessions.list().find((session) => session.id === sessionId)?.provider);
  },
  onRestedAlone: (sessionId) => { browsers.stopSession(sessionId).catch((error: unknown) => log('cannot stop the browser of a session at rest', error)); },
  onSubagentLeft: (sessionId, type) => {
    const lane = testerLane(type);
    if (lane) browsers.stop(browserId(sessionId, lane));
  },
});
await sessions.init();
tagRuleRunner = new TagRuleRunner({
  rules: () => settings.preferences.tagRules,
  sessions: () => sessions.list(),
  setTags: (sessionId, tags) => sessions.setTags(sessionId, tags),
  runs: () => pipelineRuns(),
  setRunTags: (runId, tags) => { teams.setTags(runId, tags).catch((error: unknown) => log('cannot tag a pipeline by its rules', error)); },
  sections: () => settings.preferences.listSections,
  saveSections: (listSections) => applyPreferences({ listSections }),
  relative: homeRelativePath(os.homedir()),
  log,
});
const WORKER_DETAILS_EVERY_MS = 60_000;
const workerEnv = withoutClaudeOnly(buildClaudeEnvironment(process.env, config.passthrough));
const workerClient = { name: 'Atrium', version: VERSION };
const agentTools = async () => ({ node: process.versions.electron ? await findNode(workerEnv) : process.execPath, codexScript: codexAcpScript(ROOT) });
const workerLaunches: Partial<Record<WorkerCli, AgentLaunch>> = await findAgents(await agentTools(), workerEnv);
const workerStatus: Partial<Record<WorkerCli, WorkerSignIn>> = Object.fromEntries(Object.keys(workerLaunches).map((cli) => [cli, 'ready']));
let workerDetails: Partial<Record<WorkerCli, WorkerDetails>> = {};
/** the catalog's agents whose program is on this computer (shared/agent-catalog-data.ts) */
let catalogFound = await findCatalog(workerEnv);
const setWorkerStatus = (cli: WorkerCli, state: WorkerSignIn) => {
  if (workerStatus[cli] === state) return;
  workerStatus[cli] = state;
  broadcast({ t: 'workerStatus', workers: { ...workerStatus }, details: workerDetails });
};
/** what codex-info read, and the models each agent offered its sessions (ACP's `model` option), which the model menu lists */
let codexDetails: Partial<Record<WorkerCli, WorkerDetails>> = {};
const agentModels: Partial<Record<WorkerCli, WorkerModel[]>> = {};
/** the usage windows an agent said in a session's traffic (ACP quota), fresher than what its files hold */
const liveLimits: Partial<Record<WorkerCli, WorkerLimit[]>> = {};
const modelMemory = new ModelMemory(path.join(config.dataDir, 'worker-models.json'));
/** what each agent's sessions can be set to besides the model (effort, speed…), as a session last heard it */
const agentOptions: Partial<Record<WorkerCli, WorkerOption[]>> = {};
const optionMemory = new OptionMemory(path.join(config.dataDir, 'worker-options.json'));
const tellWorkerDetails = () => {
  const details = composeWorkerDetails(codexDetails, agentModels, liveLimits, agentOptions);
  if (JSON.stringify(details) === JSON.stringify(workerDetails)) return;
  workerDetails = details;
  broadcast({ t: 'workerStatus', workers: { ...workerStatus }, details });
};
const readWorkerDetails = async () => {
  if (!workerLaunches.codex) return;
  codexDetails = { codex: await readCodexDetails(codexHome(workerEnv)) };
  tellWorkerDetails();
};
await readWorkerDetails().catch(() => {});
/** a turn on Codex (or a worker run of it) just ended: its usage windows moved, not worth waiting for the timer */
const refreshUsageOf = createUsageRefresher({ codex: readWorkerDetails });
setInterval(() => { readWorkerDetails().catch(() => {}); }, WORKER_DETAILS_EVERY_MS).unref();
const makeWorkerDriver = (cli: WorkerCli, launch: AgentLaunch) => createAcpDriver({ spec: specOf(cli), launch, client: workerClient, hidden: KEY_FILES, onSignIn: (state) => setWorkerStatus(cli, state) });
const workerDrivers: Partial<Record<WorkerCli, WorkerDriver>> = Object.fromEntries(Object.entries(workerLaunches).map(([cli, launch]) => [cli, makeWorkerDriver(cli as WorkerCli, launch as AgentLaunch)]));
const workersFound = () => Object.keys(workerDrivers) as WorkerCli[];
/** The command each added agent was last looked for with. */
const addedCommands = new Map<WorkerCli, string>();
const tellWorkers = () => broadcast({ t: 'workerStatus', workers: { ...workerStatus }, details: workerDetails, catalogFound });
const forgetAgent = (cli: WorkerCli) => {
  delete workerLaunches[cli];
  delete workerDrivers[cli];
  delete workerStatus[cli];
  delete agentModels[cli];
  modelMemory.forget(cli);
  optionMemory.forget(cli);
  delete agentOptions[cli];
};
/** The agents the user added (Preferences.agents) are their command lines: found again when one changes, so sessions started afterwards take the new launch. */
const refreshAddedAgents = async (again = false) => {
  const added = settings.preferences.agents ?? [];
  setAddedAgents(added);
  const gone = [...addedCommands.keys()].filter((cli) => !added.some((agent) => agent.id === cli));
  const changed = added.filter((agent) => addedCommands.get(agent.id) !== agent.command || (again && !workerLaunches[agent.id]));
  if (!gone.length && !changed.length) return;
  for (const cli of gone) { addedCommands.delete(cli); forgetAgent(cli); }
  for (const { id, command = '' } of changed) addedCommands.set(id, command);
  const { node } = await agentTools();
  const found = await Promise.all(changed.map(async ({ id, command = '' }) => ({ id, command, launch: await findAddedAgent(command, workerEnv, node) })));
  for (const { id, command, launch } of found) {
    if (addedCommands.get(id) !== command) continue;
    if (!launch) { forgetAgent(id); continue; }
    workerLaunches[id] = launch;
    workerDrivers[id] = makeWorkerDriver(id, launch);
    workerStatus[id] = 'ready';
  }
  tellWorkerDetails();
  tellWorkers();
  checkWorkersSignIn(found.filter(({ launch }) => launch).map(({ id }) => id)).catch((error: unknown) => log('cannot read the external agents sign-in', error));
};
const checkWorkersSignIn = async (only?: readonly WorkerCli[]) => {
  await Promise.all(Object.entries(workerLaunches).map(async ([cli, launch]) => {
    if (only && !only.includes(cli as WorkerCli)) return;
    const state = await signInState({ launch: launch as AgentLaunch, client: workerClient });
    if (state) setWorkerStatus(cli as WorkerCli, state);
  }));
};
const refreshAgents = async () => {
  const found = await findAgents(await agentTools(), workerEnv);
  for (const [cli, launch] of Object.entries(found) as [WorkerCli, AgentLaunch][]) {
    if (workerLaunches[cli]) continue;
    workerLaunches[cli] = launch;
    workerDrivers[cli] = makeWorkerDriver(cli, launch);
    workerStatus[cli] = 'ready';
  }
  catalogFound = await findCatalog(workerEnv);
  tellWorkers();
  await refreshAddedAgents(true);
  await checkWorkersSignIn();
  await readWorkerDetails();
  tellWorkers();
};
await refreshAddedAgents();
Object.assign(agentModels, await modelMemory.load(workersFound()));
Object.assign(agentOptions, await optionMemory.load(workersFound()));
tellWorkerDetails();
const workerChosen = (cli: WorkerCli) => ({ on: agentOn(cli, settings.preferences), model: agentModel(cli, settings.preferences) });
const workers = new Workers({
  host: (sessionId) => sessions.workerHost(sessionId),
  drivers: () => Object.fromEntries(workersFound().filter((cli) => workerChosen(cli).on).map((cli) => [cli, workerDrivers[cli]])),
  model: (cli) => workerChosen(cli).model,
  onFinished: refreshUsageOf,
  imageOrder: (available) => imageOrder(settings.preferences, available),
  saveImage: (image) => {
    const name = saveAttachment(attachmentsFolder(config.dataDir), image);
    return { name, path: path.join(attachmentsFolder(config.dataDir), name), size: Buffer.byteLength(image.data, 'base64') };
  },
});
sessions.attachWorkers(workers);
const spawnAgent = createAcpProcessFactory({ launches: workerLaunches, client: workerClient, keyFiles: KEY_FILES, onModels: (cli, models) => { agentModels[cli] = models; modelMemory.set(cli, models); tellWorkerDetails(); }, onOptions: (cli, options) => { agentOptions[cli] = options; optionMemory.set(cli, options); tellWorkerDetails(); }, onLimits: (cli, limits) => { liveLimits[cli] = limits; tellWorkerDetails(); } });
agentsReady = () => workersFound().filter((cli) => workerStatus[cli] === 'ready' && workerChosen(cli).on !== false);
agentsFound = () => workersFound();
sessions.attachAgents(spawnAgent, (cli) => workerChosen(cli).model);
browsers.sweepProfiles(new Set(sessions.list().map((session) => session.id))).catch((error: unknown) => log('cannot sweep the browser profiles', error));
const usage = new UsageLedger({ home: os.homedir(), cacheFile: path.join(config.dataDir, 'usage-cache.json'), log });

/** Writes, renames and deletes of notes one after the other: a save sent just before a rename lands on the old name first. */
let noteChanges: Promise<unknown> = Promise.resolve();
function changeNotes<T>(change: () => Promise<T>): Promise<T> {
  const run = noteChanges.then(change);
  noteChanges = run.catch(() => undefined);
  return run;
}
const notesMessage = async (): Promise<ServerMessage> => ({ t: 'notes', folder: settings.preferences.journalFolder, files: await listNotes(settings.preferences.journalFolder) });
// on Windows, looking for the players takes PowerShell a few seconds: the page learns them once found
/** the user's automatons, watched read-only from the folder of the settings (server/automata-watch.ts) */
const automata = new AutomataWatch({ folder: () => settings.preferences.automataFolder, broadcast, log });
automata.start();

async function startSession(options: SessionOptions, started: Parameters<typeof sessions.create>[1] = {}) {
  const asked = options.name?.trim();
  // a name asked for and taken (a second run of the same trigger) gets a number: "Chiffres 2"
  const name = asked ? sessions.freeName(asked) : undefined;
  // a trigger's run: its identity gives the trigger's name (one system prompt for all its runs), its first message its own
  const text = started.trigger && name && options.text ? runFirstMessage(name, options.text) : options.text;
  const session = await sessions.create({ ...options, text, name: name || undefined }, started);
  return { session, takenName: asked && name !== asked ? asked : null };
}

const PIPELINE_TOOLS = ['list_pipelines', 'update_pipeline', 'create_pipeline', 'list_agents', 'create_agent'].map((tool) => `mcp__${MCP_SERVER}__${tool}`);

function asAgent({ agent: id, ...options }: SessionOptions): SessionOptions {
  const agent = id ? agents.get(id) : undefined;
  if (!agent) return options;
  return { ...options, agent: agent.id, name: options.name || agent.name };
}

/** The user's chat bots (server/messengers.ts): Open Space's only outgoing connection, to Telegram, once one is added. */
const transcribe = createTranscriber();
const dictationStore = new ModelStore(path.join(config.dataDir, 'dictation', 'parakeet-ultra'));
const dictation = new Dictation({ store: dictationStore, host: dictationHost(path.join(import.meta.dirname, 'dictation-host.ts'), dictationStore.folder), log });
/** The agent answering the bots' plain words: its `claude -p` still running are stopped with Atrium. */
const messengerAgent = claude
  ? createMessengerAgent(claude, buildClaudeEnvironment(process.env, config.passthrough), {
    folder: path.join(config.dataDir, 'messenger-agent'), hidden: HIDDEN_FILES, failed: st.messengers.agentFailed,
    mcpUrl: (botId) => `http://${HOST}:${config.port}/mcp/messenger/${botId}/${messengerMcpKey(secret, botId)}`,
  })
  : null;
const messengers = new Messengers({
  transcribe,
  file: path.join(config.dataDir, 'messengers.json'),
  sessions: () => sessions.list(),
  events: (sessionId, after) => sessions.logSince(sessionId, after).events,
  // the name the pipelines know the user by (their prompts): a mention of it goes to the chats
  user: () => crew.selfName ?? '',
  lastWords: (sessionId) => mcpApi.lastWords(sessionId),
  quiet: (sessionId) => sessions.finishesQuietly(sessionId),
  triggers: () => triggers.list(),
  wholeRequest: (sessionId, requestId) => sessions.wholeRequest(sessionId, requestId),
  answer: (sessionId, requestId, decision) => sessions.answer(sessionId, requestId, decision),
  reply: (sessionId, requestId, answers) => sessions.reply(sessionId, requestId, answers),
  send: (sessionId, text, files) => sessions.send(sessionId, text, [], files),
  interrupt: (sessionId) => sessions.interrupt(sessionId),
  remote: (sessionId, enabled) => mcpApi.remote(sessionId, enabled),
  fire: (triggerId, payload) => triggers.fire(triggerId, 'manual', payload),
  startSession: (cwd, prompt) => mcpApi.startSession({ cwd, prompt, remote: true }),
  folders: () => listProjectDirectories(config.roots),
  saveUpload: (name, bytes) => saveUpload(uploadsFolder(config.dataDir), name, bytes),
  attachment: (stored) => resolveInside(attachmentsFolder(config.dataDir), path.basename(stored)),
  agent: messengerAgent ?? (async (_bot, _text, conversation) => ({ text: st.messengers.agentFailed, conversation })),
  // the same path as the box in Open Space (the page's `secrets` message)
  giveSecrets: (sessionId, requestId, entries) => sessions.giveSecrets(sessionId, requestId, entries),
  teamGo: (runId, memberId, go, words) => (go ? teams.approve(runId, memberId, words) : teams.decline(runId, memberId, words)),
  limitQuestions: () => sessions.openLimitQuestions(),
  limitWords: (question) => sessions.limitWords(question),
  limitOptions: (question) => sessions.limitOptions(question, false),
  limitAnswer: (questionId, choice) => sessions.limitAnswer(questionId, choice),
  onChange: () => broadcast(triggersMessage()),
  log,
});
keyStores.messengers = messengers;

/**
 * The forges' CLIs (server/forges.ts): with Telegram, Open Space's only way out, through gh and gt and only for a forge
 * turned on in the settings. The pull requests the sessions link are read through them, the watched ones every minute.
 */
const forges = new Forges({ enabled: () => settings.preferences.forges ?? {} });
const pullRequests = new PullRequests({
  forges,
  sessions: () => sessions.list(),
  setLinks: (sessionId, links) => sessions.setPullRequests(sessionId, links),
  // the path of a reply from Telegram: queued during a turn, and a resting session wakes up; an automaton's or a
  // pipeline's waits for a place first
  wake: (sessionId, text) => {
    const session = sessionOf(sessionId);
    if (session?.trigger || session?.team) wakes.send(sessionId, () => sessions.send(sessionId, text), true);
    else sessions.send(sessionId, text);
  },
  notify: (sessionId, text) => { messengers.tellFollowers(sessionId, text).catch((error: unknown) => log('messengers: cannot tell the bots', error)); },
  show: showNews,
  log,
  followsAll: () => usesPullRequests(settings.preferences.tagRules),
  driven: (sessionId, url) => pilots?.isAuto(sessionId, url) ?? false,
  drive: async (sessionId, url) => { await pilots?.drive(sessionId, url); },
});
/** The Git panel (server/git-panel.ts) and the pull requests' pilots (server/pilot.ts). */
const github = new GithubPullRequests((command, args) => { if (!forges.isOn('github')) throw new Error(st.forges.off('github')); return runCli(command, args); });
const infoOf = (sessionId: string) => sessions.list().find((session) => session.id === sessionId);
const gitStale = (sessionId: string) => broadcast({ t: 'gitStale', sessionId });
/** News of a session's branch or pull request, on this computer and the phones. */
function showNews(sessionId: string, text: string) {
  const session = infoOf(sessionId);
  if (!session) return;
  const title = session.title || session.name;
  tellScreen(title, text, sessionId);
  pushNotice(title, text, sessionId, 'question');
}
const tellGitNews = (sessionId: string, text: string) => {
  showNews(sessionId, text);
  messengers.tellFollowers(sessionId, text).catch((error: unknown) => log('messengers: cannot tell the bots', error));
};
const panel: GitPanel = new GitPanel({
  sessions: () => sessions.list(),
  written: (sessionId) => sessions.written(sessionId),
  shellRuns: (sessionId) => sessions.shellRuns(sessionId),
  allows: (folder) => sessions.allows(folder),
  instruct: (sessionId, prompt, shown) => sessions.ask(sessionId, prompt, shown),
  nameOf: (session) => (!session.titleDraft && session.title) || session.name,
  reaches: (host) => forges.isOn('github') && (host === 'github.com' || forges.status.some((status) => status.forge === 'github' && status.accounts.some((account) => account.host === host))),
  github,
  link: (sessionId, url) => pullRequests.link(sessionId, { url }, false),
  write: async (system, message) => {
    if (!claude) return null;
    const output = await askHaiku(claude, buildClaudeEnvironment(process.env, config.passthrough), haikuArgs(system, message, settings.preferences.gitModel), settings.preferences.gitModel === 'haiku' ? undefined : 90_000);
    return output === null ? null : readHaikuAnswer(output);
  },
  writing: () => ({ style: settings.preferences.gitStyle, rule: settings.preferences.gitRule, pullRule: settings.preferences.gitPullRule }),
  autopilot: {
    of: (sessionId, root) => autopilots?.of(sessionId, root),
    optionsOf: (sessionId, root) => autopilots?.optionsOf(sessionId, root),
    fly: (sessionId, root, on) => autopilots?.fly(sessionId, root, on),
    choose: (sessionId, root, option, on) => autopilots?.choose(sessionId, root, option, on),
  },
  stale: gitStale,
  log,
});
const showPilot = (sessionId: string, url: string) => { const detail = pilots?.known(sessionId, url); if (detail && pilots) broadcast({ t: 'pr', sessionId, url, detail, pilot: pilots.of(sessionId, url) }); };
const pilotsOn = new Pilots({
  file: path.join(config.dataDir, 'pilots.json'),
  github,
  git: {
    head: headOf,
    holds: async (root, sha) => (await runGit(root, ['merge-base', '--is-ancestor', sha, 'HEAD'])).code === 0,
    commits: commitsSince,
    leftovers: (sessionId, root) => panel.leftovers(sessionId, root),
    commit: (root, message, files) => inTurn(root, () => commitFiles(root, message, files)),
    push: (root, branch) => inTurn(root, () => pushBranch(root, branch)),
    drop: (root, to) => inTurn(root, () => dropCommits(root, to)),
  },
  link: (sessionId, url) => infoOf(sessionId)?.pullRequests?.find((link) => link.url === url),
  place: (sessionId, link) => panel.place(sessionId, link),
  ask: (sessionId, prompt, shown) => sessions.ask(sessionId, prompt, shown),
  busy: (sessionId) => sessions.busyNow(sessionId),
  spent: (sessionId) => sessions.spent(sessionId),
  hold: (sessionId, on) => sessions.holdPushes(sessionId, on),
  changed: showPilot,
  method: () => settings.preferences.gitMerge,
  notify: tellGitNews,
  refresh: (sessionId, url) => {
    pullRequests.refresh(sessionId, url).then(() => pilotsOn.read(sessionId, url)).then(() => showPilot(sessionId, url)).catch((error: unknown) => log(`pull request ${url}: cannot read it`, error));
    gitStale(sessionId);
  },
  log,
});
const autopilot = new Autopilot({
  file: path.join(config.dataDir, 'autopilots.json'),
  state: (sessionId) => panel.state(sessionId),
  act: (sessionId, action) => panel.act(sessionId, action),
  session: infoOf,
  busy: (sessionId) => sessions.busyNow(sessionId),
  spent: (sessionId) => sessions.spent(sessionId),
  reviewer: (session) => agentsReady().find((cli) => cli !== session.provider),
  reviews: () => settings.preferences.gitReview,
  pilots: pilotsOn,
  notify: tellGitNews,
  stale: gitStale,
  log,
});
gitPanel = panel;
pilots = pilotsOn;
autopilots = autopilot;
async function gitTurnEnded(sessionId: string, how: TurnEnd) {
  await gitPanel?.turnEnded(sessionId, how);
  await pilots?.turnEnded(sessionId, how).catch((error: unknown) => log('pull request pilot', error));
  await autopilots?.turnEnded(sessionId, how);
}
const knownSessions = new Set(sessions.list().map((session) => session.id));
await Promise.all([pilotsOn.load(knownSessions), autopilot.load(knownSessions)]);
/** What is known of a pull request is shown again without a read for this long. */
const PR_FRESH_MS = 20_000;
async function prMessage(sessionId: string, url: string, known: boolean): Promise<ServerMessage> {
  try {
    const before = pilotsOn.known(sessionId, url);
    const detail = known && before && Date.now() - before.readAt < PR_FRESH_MS ? before : await pilotsOn.read(sessionId, url);
    return { t: 'pr', sessionId, url, detail, pilot: pilotsOn.of(sessionId, url) };
  } catch (error) {
    return { t: 'pr', sessionId, url, pilot: pilotsOn.of(sessionId, url), error: error instanceof Error ? error.message : String(error) };
  }
}
const ghForMods: GhRunner = async (args) => { if (!forges.isOn('github')) throw new ServiceError('failed', st.forges.off('github')); return runCli('gh', args); };
const modServices: ServiceDeps = { envOf: (id) => mods.envOf(id), tools: toolCalls, gh: ghForMods };
const forgesMessage = (): ServerMessage => ({ t: 'forges', forges: forges.status });
/** Reads the forges' CLIs again and tells every page. */
async function detectForges() {
  await forges.detect();
  broadcast(forgesMessage());
}
detectForges().catch((error: unknown) => log('cannot read the forges', error));
setInterval(() => {
  pullRequests.poll().catch((error: unknown) => log('cannot read the pull requests', error));
  autopilot.poll().catch((error: unknown) => log('autopilot', error));
}, PULL_REQUEST_POLL_MS).unref();

/** the keys each trigger hands its runs: in the vault, else in a file (server/key-file.ts) */
const triggerShelf = await keyShelf('trigger', 'trigger-keys.json');
keyStores.triggerKeys = triggerShelf;
const triggerKeys = new TriggerKeys(triggerShelf, vault);

/** The places among the live processes for the automatons' runs and the pipelines' agents: they wait for one rather than fail (server/seats.ts). */
const seats = new Seats({ free: (wanted) => sessions.sharedRoomFor(wanted), places: () => sharedPlaces(config.maxLive), limitMs: config.seatWaitMs, timedOut: (minutes, places) => st.triggers.noSeat(minutes, places, config.maxLive - places, !!config.maxLiveLocked) });

/**
 * Starts what nobody is there to retry once a place is free; the user hears it when none came in time. `refused`: asked
 * again once the place is there, after a wait that may have lasted hours: why it must not start any more (its trigger
 * deleted, the automatons paused, its pipeline closed), or null.
 */
async function seated<T>(title: string, onWait: (places: number) => void, refused: () => string | null, start: () => Promise<T>): Promise<T> {
  let release: () => void;
  try {
    release = await seats.take(() => onWait(sharedPlaces(config.maxLive)), refused, title);
  } catch (error) {
    if (error instanceof SeatTimeout) tellUser(title, error.message);
    throw error;
  }
  try {
    const reason = refused();
    if (reason) throw new Error(reason);
    return await start();
  } finally {
    release();
  }
}

/** Its name in what waits and what the user is told, a pipeline's agent with its pipeline's. */
const seatTitle = (id: string) => {
  const session = sessionOf(id);
  return session?.team ? `${session.team.name} · ${session.name}` : session?.name ?? '';
};
/** What pipelines and the news of pull requests write to a sleeping session waits for a place too (server/wakes.ts). */
const wakes = new Wakes({
  seats,
  sleeps: (id) => sessions.sleeps(id),
  refused: (id) => (sessionOf(id) ? null : st.teams.unknown),
  over: (id) => !!teams.runOf(id)?.run.ended,
  title: seatTitle,
  onWait: (id) => teams.waitsForSeat(id, sharedPlaces(config.maxLive)),
  onLost: (id, error) => {
    tellUser(seatTitle(id), error instanceof Error ? error.message : String(error), id);
    void teams.turnEnded(id, 'exited');
  },
});
/** A session's state as pipelines and triggers see it: one whose messages wait for a place is about to work. */
const stateSeen = (id: string) => {
  const state = sessions.stateOf(id);
  return state && wakes.isWaiting(id) ? 'starting' : state ?? null;
};

/** Why a run that waited for a place must not start (server/triggers.ts runRefusal), or null. */
/** A run's model: the trigger's belongs to the trigger's own agent, so a run moved to another one (run_trigger's provider) takes only a model given with it. */
const runModel = (fired: Trigger, tune: RunTune): string | undefined => (tune.model || !tune.provider || tune.provider === (triggers.get(fired.id)?.provider ?? 'claude') ? fired.model || undefined : undefined);
const runRefused = (fired: Trigger, tune: RunTune) => runRefusal(triggers.get(fired.id), fired, tune, !!settings.preferences.automataPaused);

/** the keys the user gave each pipeline run, for its sessions and its scripts */
const teamKeys = new Map<string, SecretEntry[]>();
/**
 * What runs the scripts of the triggers and the pipelines (server/scripts.ts): without Claude's variables, and with the
 * keys a script names and no other.
 */
const scripts = createScripts({
  runShell: createShellRunner(withoutClaudeOnly(buildClaudeEnvironment(process.env, config.passthrough))),
  allowedFolder: (cwd) => resolveAllowedDirectory(cwd, config.roots),
  keysOf: (owner, names, cwd) => {
    if (owner.kind === 'trigger') {
      const trigger = triggers.get(owner.id);
      return trigger ? triggerKeys.forRun(trigger, names) : [];
    }
    // what the user gave the run comes first, then what they saved for this project or for every session
    const project = projectOf(cwd);
    const stored = names.flatMap((name) => {
      const found = vault?.lookup(name, project);
      return found ? [{ name, value: found.value }] : [];
    });
    return [...(teamKeys.get(owner.id) ?? []), ...stored];
  },
});

/** The triggers (server/triggers.ts): their runs are sessions started by startSession, in Remote Control when they say so, with their trigger's keys. */
const triggers = new Triggers({
  file: path.join(config.dataDir, 'triggers.json'),
  start: async (trigger, prompt, onWait, tune, choices) => {
    if (trigger.team) {
      const run = await teams.launch(trigger.team, prompt, undefined, choices, true, onWait);
      if (!('id' in run)) throw new Error(run.error);
      if (run.error) throw new Error(run.error);
      const lead = sessions.list().find((session) => session.id === run.leadSessionId);
      if (!lead) throw new Error(st.teams.unknown);
      return lead;
    }
    // its keys are in the app's vault, out of reach: no run without them
    if (vaultElsewhere?.triggers[trigger.id]?.some((name) => !triggerKeys.names(trigger.id).includes(name))) throw new Error(st.triggers.keysElsewhere);
    try {
      const model = runModel(trigger, tune);
      const { session, keys } = await seated(trigger.name, onWait, () => runRefused(trigger, tune), async () => {
        // read once its place is there, before anything starts: a linked key gone since stops the run
        const keys = triggerKeys.forRun(trigger);
        const { session } = await startSession(
          { cwd: trigger.cwd, text: prompt, name: trigger.name, ...(model ? (trigger.provider ? { providerModel: model } : { model }) : {}), ...(trigger.effort ? { effort: trigger.effort } : {}), permissionMode: trigger.permissionMode, ...runAccount(trigger.account) },
          { trigger: { id: trigger.id, name: trigger.name, ...(trigger.role ? { role: trigger.role } : {}) }, ...(trigger.role ? { role: trigger.role } : {}), allowedTools: trigger.allowedTools, restrict: trigger.restrict, remote: trigger.remote, caps: { cost: trigger.maxCost, minutes: trigger.maxMinutes }, ...(trigger.browser ? { accountsBrowser: trigger.browser } : {}), ...(trigger.provider ? { provider: trigger.provider } : {}) },
        );
        return { session, keys };
      });
      if (keys.length) sessions.giveSecrets(session.id, undefined, keys);
      return session;
    } catch (error) {
      // nobody is there to answer the trust question: the folder must be approved once from the page
      if (error instanceof TrustNeeded) throw new Error(st.triggers.trustNeeded(error.cwd));
      throw error;
    }
  },
  sessionState: stateSeen,
  waitsOnAnswer: (sessionId) => {
    const session = sessions.list().find((each) => each.id === sessionId);
    return session?.state === 'perm' && session.permissions.length > 0 && session.permissions.every((prompt) => !!prompt.questions?.length && !prompt.declinable);
  },
  allowedFolder: (cwd) => resolveAllowedDirectory(cwd, config.roots),
  runScript: scripts.run,
  hasTeam: (id) => teams.get(id) !== undefined,
  paused: () => settings.preferences.automataPaused,
  sessionEnds: () => new Map(sessions.list().flatMap((session) => (session.trigger ? [[session.id, { end: session.runEnd, state: stateSeen(session.id)! }] as const] : []))),
  pipelineRun: (leadSessionId) => {
    const found = teams.runOf(leadSessionId);
    if (!found || found.member !== LEAD) return null;
    return { open: !found.run.ended, working: teams.isWorking(found.run.id), spent: teams.sessionsOfRun(found.run.id).reduce((sum, id) => sum + sessions.spent(id), 0) };
  },
  stopPipelineRun: (leadSessionId) => {
    const found = teams.runOf(leadSessionId);
    if (found) void teams.end(found.run.id).then(restTeamSessions).catch((error: unknown) => log('triggers: cannot stop the pipeline run', error));
  },
  onRunEnd: (trigger, run) => {
    const session = sessions.list().find((each) => each.id === run.sessionId);
    const text = st.triggers.endNotice(trigger.name, st.triggers.ends[run.end ?? 'unfinished'], (session?.error ?? run.error ?? '').slice(0, 300));
    tellUser(trigger.name, text, run.sessionId);
  },
  onHeld: (trigger) => tellUser(trigger.name, st.triggers.heldNotice(trigger.name)),
  onScriptFailed: (trigger, run) => tellUser(trigger.name, st.triggers.scriptNotice(trigger.name, run.error ?? '')),
  onMissed: (trigger, at, caughtUp) => tellUser(trigger.name, st.triggers.missedNotice(trigger.name, clockOf(at), caughtUp)),
  onChange: () => broadcast(triggersMessage()),
  log,
});

const TEAM_TOOLS = ['pipeline_status', 'pipeline_say', 'pipeline_verdict', 'start_pipeline_agent', 'pipeline_send_back', 'pipeline_tag', 'pipeline_rename'].map((tool) => `mcp__${MCP_SERVER}__${tool}`);
/** The teams (server/teams.ts): their lead and agents are sessions started by startSession, tagged with their team's run. */
const teams = new Teams({
  file: path.join(config.dataDir, 'teams.json'),
  start: async ({ team, run, member, name, model, effort, prompt, attached, agent, copy, cwd, role, allowedTools, restrict, account: own, permissionMode, fastMode, ultracode, provider }, onWait) => {
    const chosen = own === undefined ? run.account : own === 'main' ? MAIN_ACCOUNT : own;
    try {
      const { session } = await seated(`${team.name} · ${name}`, onWait, () => (teams.run(run.id)?.ended ? st.teams.closedWhileWaiting : null), () => startSession(
        { cwd, text: prompt, ...attached, name, permissionMode: permissionMode ?? team.permissionMode, ...(fastMode ? { fastMode } : {}), ...(ultracode ? { ultracode } : {}), ...(provider ? (model ? { providerModel: model } : {}) : model || settings.preferences.model ? { model: model || settings.preferences.model } : {}), ...(effort ? { effort } : {}), ...(chosen !== undefined && accounts.has(chosen) ? { account: chosen } : {}) },
        { team: { runId: run.id, teamId: team.id, name: team.name, member, ...(agent ? { agent } : {}), ...(copy ? { copy } : {}) }, allowedTools: [...TEAM_TOOLS, ...(allowedTools ?? [])], ...(role ? { role } : {}), ...(restrict ? { restrict } : {}), ...(provider ? { provider } : {}) },
      ));
      const keys = teamKeys.get(run.id);
      if (keys?.length) { try { sessions.giveSecrets(session.id, undefined, keys); } catch (error) { log('teams: cannot give the keys', error); } }
      return session;
    } catch (error) {
      if (error instanceof TrustNeeded) throw new Error(st.triggers.trustNeeded(error.cwd));
      throw error;
    }
  },
  keepAttached: ({ images = [], files = [] }) => {
    const uploads = files.flatMap((id) => {
      const file = uploadPath(uploadsFolder(config.dataDir), id);
      return file ? [{ id, name: path.basename(file), size: statSync(file).size }] : [];
    });
    return { ...(images.length ? { images: images.map((image) => saveAttachment(attachmentsFolder(config.dataDir), image)) } : {}), ...(uploads.length ? { uploads } : {}) };
  },
  keptImage: (name) => keptImage(attachmentsFolder(config.dataDir), name),
  send: (sessionId, text, attached) => wakes.send(sessionId, () => sessions.send(sessionId, text, attached?.images, attached?.files)),
  sessionState: stateSeen,
  lastWords: (sessionId) => sessions.lastSaid(sessionId),
  pending: (sessionId) => sessions.list().find((session) => session.id === sessionId)?.pending?.map((item) => item.text) ?? [],
  pullRequests: (sessionId) => sessions.list().find((session) => session.id === sessionId)?.pullRequests ?? [],
  watchPullRequests: (sessionId, repo) => {
    for (const link of sessions.list().find((session) => session.id === sessionId)?.pullRequests ?? []) {
      if (!link.watched && repoMatches(link.repo, repo)) pullRequests.setWatched(sessionId, link.url, true);
    }
  },
  interrupt: (sessionId) => {
    // one still waiting for a place has no turn to cut: it leaves the line, its messages kept for when the pipeline goes on
    if (wakes.hold(sessionId)) void teams.turnEnded(sessionId, 'interrupted');
    else sessions.interrupt(sessionId);
  },
  unline: (sessionId) => { wakes.hold(sessionId); },
  reline: (sessionId) => wakes.resume(sessionId),
  allowedFolder: (cwd) => resolveAllowedDirectory(cwd, config.roots),
  runScript: scripts.run,
  user: () => crew.selfName ?? '',
  news: () => settings.preferences.pipelineNews,
  onChange: () => {
    broadcast(teamsMessage());
    for (const run of teams.allRuns()) tagRuleRunner?.considerRun(run.id);
  },
  agent: (id) => agents.get(id),
  release: (sessionId) => sessions.release(sessionId),
  rest: (ids) => { restTeamSessions(ids).catch((error: unknown) => log('teams: cannot rest the sessions', error)); },
  dropped: (sessionId, forgotten) => { void (forgotten ? forgetTeamSessions([sessionId]) : restTeamSessions([sessionId])); },
  paused: (sessionId) => sessions.list().find((session) => session.id === sessionId)?.pausedUntil !== undefined,
  capacity: () => config.maxLive,
  onReady: (run, memberId, name, last) => {
    tellScreen(run.teamName, st.teams.readyNotice(name), run.leadSessionId);
    pushNotice(run.teamName, st.teams.readyNotice(name), run.leadSessionId, 'question');
    // the go can also be given from Telegram, with the user's words
    void messengers.askGo(run.id, memberId, st.messengers.go.ask(run.tags?.length ? `${run.teamName} ${run.tags.join(' ')}` : run.teamName, name, last)).catch((error: unknown) => log('cannot ask the bots for a go', error));
  },
  onKo: (run, name, reason, halted) => {
    tellUser(run.teamName, st.teams.koNotice(name, reason, halted), run.leadSessionId);
    pushNotice(run.teamName, st.teams.koNotice(name, reason, halted), run.leadSessionId, 'error', st.teams.koNotice(name, '', halted));
  },
  onLate: (run, name, minutes, halted) => {
    tellUser(run.teamName, st.teams.lateNotice(name, minutes, halted), run.leadSessionId);
    pushNotice(run.teamName, st.teams.lateNotice(name, minutes, halted), run.leadSessionId, 'error');
  },
  log,
});
const teamsMessage = (): ServerMessage => ({ t: 'teams', state: teams.state() });
async function restTeamSessions(ids: readonly string[]) {
  for (const id of ids) { await sessions.rest(id).catch(() => {}); await browsers.stopSession(id); }
}
async function forgetTeamSessions(ids: readonly string[]) {
  for (const id of ids) { await sessions.forget(id).catch(() => {}); await browsers.forget(id); }
}
await teams.load();
await teams.relinkAgents(adoptedAgents);
pipelineRuns = () => teams.allRuns();
await teams.renameAgents(agents.renamed);
teams.start();
teamsLater = teams;

/** Tells the user at this computer, when the bell is on: a toast in the pages in front, else a notification of the desktop. */
function tellScreen(title: string, text: string, sessionId = '') {
  if (!settings.notifications) return;
  tellDesk(title, text, { pageInFront: pageInFront(), toast: (words) => sendTo(pagesInFront(), { t: 'toast', kind: 'info', text: words }), banner: (heading, body) => notifyText(heading, body, log, sessionId) });
}

function tellUser(title: string, text: string, sessionId = '') {
  void messengers.broadcast(text, sessionId || undefined).catch((error: unknown) => log('cannot tell the bots', error));
  tellScreen(title, text, sessionId);
}
await triggers.load();
// keys of triggers deleted before their keys went with them; not when triggers.json could not be read (its triggers are unknown)
if (readableOrMissing(path.join(config.dataDir, 'triggers.json'))) triggerKeys.prune((id) => !!triggers.get(id));
triggers.start();
messengers.start();
/** the open-space MCP access of another program of this computer (server/mcp.ts) */
const externalKey = new ExternalKey(path.join(config.dataDir, 'mcp-key'));
keyStores.externalKey = externalKey;
/** the port that only answers webhooks, once it listens (config.hooksPort) */
let hooksPort: number | null = null;
/** this computer's Tailscale name the bridge is served under, for the phone (applyPhoneAccess); null while that access is off */
let phoneName: string | null = null;
let phoneOwner: string | null = null;
/** what applyPhoneAccess last saw of Tailscale: its CLI, this computer's name on the tailnet, what `tailscale serve` answered */
const tailscale: TailscaleSeen = { checked: false, installed: false, name: null, serve: null };
/** when the phone's address was last served again after another program took it (serveAgain) */
let serveAgainTimes: number[] = [];
/** what the desktop was last told of the phone's access by a notification (accessNews): from the start, nothing */
let accessWatch: AccessWatch = { known: null, since: Date.now() };
let phoneChange = Promise.resolve();
const triggersMessage = (): ServerMessage => {
  const state: TriggersState = {
    triggers: triggers.list(), runs: triggers.recentRuns(), messengers: messengers.list(), ...triggerKeys.shown(triggers.list()), hookBase: `http://${HOST}:${config.port}/hooks`, hooksPort,
    externalMcp: externalKey.current ? `http://${HOST}:${config.port}/mcp/external/${externalKey.current}` : null,
    history: triggers.versions(), deleted: triggers.removed(),
  };
  return { t: 'triggers', state };
};

/** The devices linked to this computer (server/devices.ts), and the pairing under way, which Settings > Devices shows. */
const devices = new Devices({
  file: path.join(config.dataDir, 'devices.json'),
  // unlinked after DEVICE_IDLE_MS without a connection: closed as on a revocation, and the desktop's list follows
  onForget: (gone) => {
    disconnectDevices(gone.map((device) => device.id));
    for (const device of gone) console.log(`  ·  ${st.devices.revoked(device.name)}`);
    queueMicrotask(() => broadcast(devicesMessage(), 'master'));
  },
});
// the sweep of idle devices, for those that nobody asks about
setInterval(() => devices.list(), 3600_000).unref();
/** This computer's VAPID keys (server/push.ts), made the first time a device needs the public key (its hello, its subscription): without them (folder not writable) no phone gets notifications. */
let vapid: VapidKeys | null = null;
const vapidKeys = () => { vapid ??= readOrCreateVapidKeys(path.join(config.dataDir, 'push-vapid.json')); return vapid; };
/** The same for a connection handler: null, logged, when the keys cannot be made. */
function vapidOrNull(): VapidKeys | null {
  try { return vapidKeys(); } catch (error) { log('cannot make the notification keys', error); return null; }
}
/**
 * The native app's APNs settings (OFFICE_DIR/apns.json, server/apns.ts), read at start and again when a device
 * registers: without them, nothing goes to Apple.
 */
const apnsFile = path.join(config.dataDir, 'apns.json');
let apnsConfig = readApnsConfig(apnsFile);
const apnsTokens = new ApnsTokens();
const apnsTransport = http2Transport();
const pagesOpen = () => [...presence].map(([socket, page]) => {
  const caller = clients.get(socket);
  return { deviceId: caller?.kind === 'device' ? caller.deviceId : null, ...page };
});
/** The sessions as the native app's Live Activity and widget show them, at the detail level of the notifications. */
const glanceNow = (now: number) => glanceOf(sessions.list(), settings.preferences.pushDetail, now);
/** The notifications to the subscribed phones (server/push.ts): outgoing calls to the push services of the allowlist only. */
const pushSender = new PushSender({
  apns: {
    config: () => apnsConfig,
    targets: () => devices.apnsTargets(),
    drop: (deviceId, token) => { devices.dropApns(deviceId, token); pushChanged(deviceId); },
    transport: apnsTransport,
    tokens: apnsTokens,
    glance: glanceNow,
  },
  keys: vapidKeys,
  targets: () => devices.pushTargets(),
  pages: pagesOpen,
  session: (id) => sessions.list().find((session) => session.id === id) ?? machineRelays.session(id),
  detail: () => settings.preferences.pushDetail,
  drop: (deviceId, endpoint) => { devices.dropPush(deviceId, endpoint); pushChanged(deviceId); },
  log: (message) => console.log(`  ·  ${message}`),
});
pushAttention = (kind, session) => pushSender.attention(kind, session);
/** The native app's Live Activity and widget once it is closed (server/glance-sender.ts), to Apple only. */
const glanceSender = new GlanceSender({
  config: () => apnsConfig,
  tokens: apnsTokens,
  targets: () => devices.apnsTargets(),
  pages: pagesOpen,
  glance: glanceNow,
  dropActivity: (deviceId, token) => devices.dropActivity(deviceId, token),
  transport: apnsTransport,
  log: (message) => console.log(`  ·  ${message}`),
});
glanceChanged = () => glanceSender.changed();
pushLimitQuestion = (question, words) => pushSender.limitQuestion(question, words);
pushNotice = (title, body, sessionId, kind, brief) => { if (sessionId) pushSender.notice(title, body, sessionId, kind, brief); };
/** A device's subscription came or went: its own pages are told, and the desktop's Settings > Devices. */
function pushChanged(deviceId: string) {
  const payload = JSON.stringify({ t: 'push', on: devices.pushOn(deviceId) } satisfies ServerMessage);
  for (const [client, caller] of clients) if (caller.kind === 'device' && caller.deviceId === deviceId && client.readyState === client.OPEN) client.send(payload);
  broadcast(devicesMessage(), 'master');
}
/**
 * "Refuser" on a phone's notification (POST /device/deny, already checked: its cookie, its proof): the request must
 * still wait, be a permission (never a question), and the device must be allowed to answer; it is denied, never allowed.
 */
function denyFromDevice(deviceId: string, sessionId: string, requestId: string, address: string): boolean {
  if (!deviceMay({ t: 'answer', sessionId, requestId, decision: 'deny' }, devicePermissions())) return false;
  if (!deniable(sessions.list().find((session) => session.id === sessionId), requestId)) return false;
  try {
    sessions.answer(sessionId, requestId, 'deny');
  } catch {
    return false;
  }
  devices.touch(deviceId, address);
  return true;
}
/**
 * "Autoriser" on the native app's Live Activity (POST /device/allow, already checked: its cookie, its proof, which the
 * app can only sign while the phone is unlocked): the request must still wait, be a permission that asks for no keys,
 * and the device must be allowed to answer; it is allowed this once, never always.
 */
function allowFromDevice(deviceId: string, sessionId: string, requestId: string, address: string): boolean {
  if (!deviceMay({ t: 'answer', sessionId, requestId, decision: 'allow' }, devicePermissions())) return false;
  if (!allowable(sessions.list().find((session) => session.id === sessionId), requestId)) return false;
  try {
    sessions.answer(sessionId, requestId, 'allow');
  } catch {
    return false;
  }
  devices.touch(deviceId, address);
  return true;
}
/** Each access as it is (shared/access.ts), and the address its pairing's QR code leads to: none while it is not ready. */
const accessStates = () => ({ tailscale: tailscaleState({ enabled: settings.preferences.phoneAccess, ...tailscale }) });
const accessAddress = (via: DeviceVia): string | null => {
  const access = accessStates()[via];
  return access.state === 'ready' ? access.address : null;
};
const devicesMessage = (): ServerMessage => {
  const pairing = devices.pairing();
  const address = pairing && accessAddress(pairing.via);
  return {
    t: 'devices',
    state: {
      devices: devices.list(), max: MAX_DEVICES, access: accessStates(),
      pairing: pairing && address ? { via: pairing.via, kind: pairing.kind, url: offerUrl(address, pairing), expiresAt: pairing.expiresAt, request: pairing.request } : null,
    },
  };
};
const placesMessage = (): ServerMessage => ({
  t: 'places', live: sessions.liveCount(), max: config.maxLive, shared: sharedPlaces(config.maxLive),
  locked: !!config.maxLiveLocked, memory: os.totalmem(), waiting: seats.waitingList(),
});
let placesSent = '';
/** Tells the pages when the places changed since the last time. */
function broadcastPlaces() {
  const message = placesMessage();
  const sent = JSON.stringify(message);
  if (sent === placesSent) return;
  placesSent = sent;
  broadcast(message);
}
setInterval(broadcastPlaces, 2_000).unref();
const awake = new Awake();
const lid = new Lid(process.platform === 'darwin' ? macLid(config.dataDir) : null);
let toldHost = '';
/** Keeps the computer awake while a session works, and tells the desktop app what it needs of the sessions and the settings. */
function hostTold() {
  const working = sessions.list().filter((session) => session.state === 'work' || session.state === 'starting').length;
  const { keepAwake, lidAwake } = settings.preferences;
  const host = { t: 'host', working, awake: keepAwake && working > 0 } as const;
  lid.keep(host.awake && lidAwake).catch((error: unknown) => log('cannot keep the computer awake with its lid closed', error));
  if (!appPort) { awake.keep(host.awake); return; }
  if (JSON.stringify(host) === toldHost) return;
  toldHost = JSON.stringify(host);
  appPort.postMessage(host);
}
setInterval(hostTold, 2_000).unref();
const cleanWorktrees = () => {
  sessions.cleanOldWorktrees().catch((error: unknown) => log('cannot clean the old worktrees', error));
};
setTimeout(cleanWorktrees, 5 * 60_000).unref();
setInterval(cleanWorktrees, 6 * 3600_000).unref();
let pairingTimer: ReturnType<typeof setTimeout> | undefined;
/** Tells the desktop's pages where the pairing is, and again once it expires. */
function pairingChanged() {
  broadcast(devicesMessage());
  clearTimeout(pairingTimer);
  const pairing = devices.pairing();
  if (pairing) pairingTimer = setTimeout(pairingChanged, Math.max(0, pairing.expiresAt - Date.now()) + 500).unref();
}
/** The phone's access went down or came back (accessNews): said once each, in the server's output and as a notification. */
function accessChanged(state: AccessState) {
  const next = accessNews(accessWatch, state, Date.now());
  accessWatch = next.watch;
  if (next.news === 'back') deviceNews(st.devices.accessBack);
  else if (next.news === 'lost' && state.state === 'waiting') deviceNews(st.devices.accessLost[state.reason]);
}

/** A pairing, a device's first connection or an unlinking: in the server's output, and as a notification of the desktop. */
function deviceNews(text: string) {
  console.log(`  ·  ${text}`);
  if (settings.notifications) notifyText(st.devices.title, text, log);
}
/** Whether a linked device is another computer (server/computer-scope.ts), not a phone. */
const isComputer = (deviceId: string) => devices.list().some((device) => device.id === deviceId && device.kind === 'computer');
const deviceAnswers = new DeviceAnswers();
const screenWatchers = new Map<() => void, string>();
function watchScreen(deviceId: string, cut: () => void): () => void {
  screenWatchers.set(cut, deviceId);
  return () => { screenWatchers.delete(cut); };
}
/** Cuts the WebSockets, the files, the simulators and the Mac's picture streams of devices just unlinked: at once, without waiting for them to say goodbye. */
function disconnectDevices(ids: readonly string[]) {
  computers.cutOff(ids);
  deviceAnswers.cut(ids);
  for (const [cut, deviceId] of [...screenWatchers]) if (ids.includes(deviceId)) cut();
  for (const [client, caller] of clients) {
    if (caller.kind !== 'device' || !ids.includes(caller.deviceId)) continue;
    clients.delete(client);
    client.terminate();
  }
}

/**
 * Full access given or taken back: each device connects again, so that its page starts over from what it may have
 * now (the keys, the accounts, the devices… or none of them).
 */
function reconnectDevices() {
  for (const [client, caller] of clients) if (caller.kind === 'device' && !caller.computer) client.close();
}

/** Tells each linked device what it may do now, after the desktop changed it (deviceScope, device-scope.ts). */
function sendDeviceScopes() {
  const payload = JSON.stringify({ t: 'deviceScope', scope: deviceScope(devicePermissions()) } satisfies ServerMessage);
  for (const [client, caller] of clients) if (caller.kind === 'device' && !caller.computer && client.readyState === client.OPEN) client.send(payload);
}

async function dropClosedFromSections() {
  const current = settings.preferences.listSections;
  if (!current || !teamsLater) return;
  const runs = new Map(teamsLater.state().runs.map((run) => [run.id, [run.leadSessionId, ...run.members.map((member) => member.sessionId)].filter((id): id is string => !!id)]));
  // a machine's sessions keep their place while it is away: it alone says which are gone
  const linked = new Map(machineRelays.list().map((machine) => [machine.id, machine]));
  const onMachines = Object.keys(current.placed).filter((id) => {
    const machine = linked.get(machineOf(id) ?? '');
    return machine && (machine.state !== 'online' || machine.sessions.some((session) => session.id === id));
  });
  const kept = keepOpenSessions(current, new Set([...sessions.list().map((session) => session.id), ...onMachines]), runs);
  if (kept !== current) await applyPreferences({ listSections: kept });
}

async function renameTag(from: string, to: string) {
  await sessions.renameTag(from, to);
  await teams.renameTag(from, to);
  const { savedTags, sectionsByTag, listSections } = settings.preferences;
  await applyPreferences({ savedTags: renamedSavedTags(savedTags, from, to), ...(sectionsByTag && listSections ? { listSections: renameTagSections(listSections, from, to) } : {}) });
}

let askingLid = false;
/** Turns the lid's setting on once the user typed their password: the other settings do not wait for it. */
async function allowLid() {
  if (askingLid) return;
  askingLid = true;
  try {
    if (!await lid.allow(st.lidPassword)) return;
    await settings.update({ lidAwake: true });
    hostTold();
    broadcast(preferencesMessage());
  } catch (error) { log('cannot keep the computer awake with its lid closed', error); } finally { askingLid = false; }
}

/** Changes settings the page or the MCP server sent (already checked), and tells every page. */
async function applyPreferences(changes: Partial<typeof settings.preferences>) {
  const { roots, ...rest } = changes;
  if (config.maxLiveLocked) delete rest.maxLive;
  if (rest.lidAwake && !settings.preferences.lidAwake) { delete rest.lidAwake; void allowLid(); }
  const lidDropped = rest.lidAwake === false && settings.preferences.lidAwake;
  const before = settings.preferences.claude;
  const permissionsBefore = JSON.stringify(devicePermissions());
  const fullBefore = devicePermissions().full;
  const accountsBefore = settings.preferences.accountsBrowser;
  const defaultBefore = defaultAccount();
  const forgesBefore = JSON.stringify(settings.preferences.forges ?? {});
  const rulesBefore = JSON.stringify(settings.preferences.tagRules ?? null);
  // a forge left out of the change keeps its setting
  const forgesChange = rest.forges ? { forges: { ...settings.preferences.forges, ...rest.forges } } : {};
  if (rest.defaultAccount !== undefined && !accounts.has(rest.defaultAccount)) delete rest.defaultAccount;
  // Tailscale is slow to answer: until it did, an access just turned on shows as starting, never as before
  if (changes.phoneAccess !== undefined && changes.phoneAccess !== settings.preferences.phoneAccess) tailscale.checked = false;
  await settings.update({ ...rest, ...forgesChange, ...(roots && !config.rootsLocked ? { roots } : {}) });
  if (rest.agents) refreshAddedAgents().catch((error: unknown) => log('cannot start the added agents', error));
  if (defaultAccount() !== defaultBefore) { const quota = sessions.getQuota(); if (quota) broadcast({ t: 'quota', quota }); }
  setServerLanguage(settings.preferences.language ?? 'fr');
  applyRoots();
  applyOwnRoots();
  applyMaxLive();
  hostTold();
  if (lidDropped) lid.forget().catch((error: unknown) => log('cannot remove the rule of the lid', error));
  broadcast(preferencesMessage());
  broadcast(agentsMessage());
  broadcast(devicesMessage(), 'master');
  // a place gained is handed over now rather than at the next look
  seats.check();
  broadcastPlaces();
  if (devicePermissions().full !== fullBefore) reconnectDevices();
  else if (JSON.stringify(devicePermissions()) !== permissionsBefore) sendDeviceScopes();
  await sessions.applySettings(changedSettings(before, settings.preferences.claude));
  if (JSON.stringify(settings.preferences.tagRules ?? null) !== rulesBefore) tagRuleRunner?.all();
  if (settings.preferences.accountsBrowser !== accountsBefore) sessions.accountsBrowserChanged();
  if (JSON.stringify(settings.preferences.forges ?? {}) !== forgesBefore) detectForges().catch((error: unknown) => log('cannot read the forges', error));
  await applyPhoneAccess();
  await automata.poll();
}

/** What the open-space MCP server reaches (server/mcp.ts). */
/** A new mod's folder, and the session that writes it in there. */
async function makeMod(request: string, background = false, fromRun = false) {
  const mod = mods.create(request);
  const session = await sessions.create({ cwd: mod.folder, text: st.mods.request(request) }, { ...(background ? { afterwards: 'hide' as const } : {}), fromRun });
  return { mod, sessionId: session.id };
}

const mcpApi: OpenSpaceApi = {
  triggers: () => triggers.list(),
  mods: () => mods.list(),
  createMod: async (request, bySession, fromRun) => (bySession ? makeMod(request, false, fromRun) : { mod: mods.create(request), sessionId: null }),
  modGuide: () => mods.guide(),
  editMod: async (id, request, fromRun) => {
    const mod = mods.list().find((each) => each.id === id);
    if (!mod) return null;
    // what a run asks never goes into a session of the user's: it would act there as the user
    const open = sessions.list().find((session) => session.cwd === mod.folder && session.state !== 'closed' && (!fromRun || fromAutomation(session)));
    if (open) {
      sessions.send(open.id, st.mods.change(request));
      return { sessionId: open.id };
    }
    const session = await sessions.create({ cwd: mod.folder, text: st.mods.change(request) }, { fromRun });
    return { sessionId: session.id };
  },
  deleteMod: async (id) => {
    if (!mods.list().some((mod) => mod.id === id)) return false;
    await mods.remove(id);
    return true;
  },
  bots: () => messengers.list().map(({ id, name, username }) => ({ id, name, username })),
  lastRuns: () => triggers.recentRuns(),
  saveTrigger: async (id, raw, by) => {
    const base = id ? triggers.get(id) : undefined;
    if (id && !base) return { error: 'unknown' };
    const parsed = parseTriggerInput(raw, base);
    if ('error' in parsed) return parsed;
    // the second lock on a command, whatever the tools let through: only the scripts there were are saved
    if (!sameScript(parsed.input.script, base?.script)) return { error: 'script' };
    // an agent never sets bypassPermissions or dontAsk: parseTriggerInput only knows the modes Open Space offers
    const saved = await triggers.save(id, parsed.input, by);
    if (by && base && 'trigger' in saved && changedFields(inputOf(base), inputOf(saved.trigger)).length) tellUser(base.name, st.triggers.changedNotice(base.name, st.triggers.author(by)));
    if (by && !base && 'trigger' in saved) tellUser(saved.trigger.name, st.triggers.createdNotice(saved.trigger.name, st.triggers.author(by)));
    return saved;
  },
  runTrigger: (id, tune) => triggers.fire(id, 'agent', null, tune),
  deleteTrigger: async (id, by) => {
    const gone = triggers.get(id);
    if (!gone) return false;
    await triggers.remove(id, by);
    triggerKeys.drop(id);
    tellUser(gone.name, st.triggers.deletedNotice(gone.name, st.triggers.author(by)));
    return true;
  },
  triggerHasKeys: (id) => triggerKeys.names(id).length > 0 || (vaultElsewhere?.triggers[id]?.length ?? 0) > 0,
  accounts: () => ({ list: accountsList(), defaultId: defaultAccount() }),
  sessionAgents: () => agentClis(settings.preferences).map((cli) => ({ cli, name: agentLabel(cli), refusal: sessions.agentRefused(cli), models: workerDetails[cli]?.models ?? [], model: agentModel(cli, settings.preferences), efforts: effortsOf(workerDetails[cli]?.options ?? []) })),
  claudeModels: () => sessions.getModels().map((model) => model.value),
  setAccount: (sessionId, account) => sessions.setAccount(sessionId, account),
  startSession: async ({ cwd, prompt, name, model, effort, isolate, resumeId, permissionMode, role, remote, account, spawnedBy, afterwards, provider, fromRun }) => {
    const mode = permissionMode === undefined ? settings.preferences.permissionMode : isPermissionMode(permissionMode) ? permissionMode : null;
    if (!mode) throw new Error(st.triggers.errors.mode);
    if (role && !ROLE_NAME.test(role)) throw new Error(st.triggers.errors.role);
    try {
      const { session } = await startSession({ cwd, text: prompt, permissionMode: mode, ...(effort ? { effort } : {}), ...(isolate ? { isolate: {} } : {}), ...(resumeId ? { resumeId } : {}), ...(account !== undefined ? { account } : {}), ...(name ? { name } : {}), ...(provider ? (model ? { providerModel: model } : {}) : model || settings.preferences.model ? { model: model || settings.preferences.model } : {}) }, { ...(role ? { role } : {}), remote, spawned: true, ...(spawnedBy ? { spawnedBy } : {}), ...(afterwards ? { afterwards } : {}), ...(provider ? { provider } : {}), ...(fromRun ? { fromRun } : {}) });
      return session;
    } catch (error) {
      if (error instanceof TrustNeeded) throw new Error(st.triggers.trustNeeded(error.cwd));
      throw error;
    }
  },
  agents: () => agents.list(),
  createAgent: async (fields) => {
    const made = await agents.create(fields);
    if (made) broadcast(agentsMessage());
    return made;
  },
  roles: async (cwd) => {
    const folder = resolveAllowedDirectory(cwd, config.roots);
    return folder ? rolesFor(folder) : [];
  },
  settings: () => settings.preferences,
  places: () => ({ max: config.maxLive, forRuns: sharedPlaces(config.maxLive), live: sessions.liveCount(), setBy: config.maxLiveLocked ? 'OFFICE_MAX_LIVE' : 'settings' }),
  placeForRun: () => sessions.sharedRoomFor(1) >= 1,
  changeSettings: async (changes) => {
    const allowed = Object.fromEntries(Object.entries(changes).filter(([key]) => (MCP_SETTINGS as readonly string[]).includes(key)));
    await applyPreferences(parsePreferences(allowed));
  },
  configureMod: (id, modSettings) => mods.configure(id, modSettings),
  callMod: async (mod, operation, args, acts) => {
    const answer = await callService(mod, operation, args, modServices);
    // a refused move may have filled a field first: the windows read again either way
    if (acts) broadcast({ t: 'modStore', id: mod.id, name: MOD_ACTED, value: Date.now() });
    return answer;
  },
  savedNames: (id) => mods.storedNames(id),
  savedInMod: (id, name) => mods.stored(id, name),
  saveInMod: (id, name, value) => {
    if (!mods.store(id, name, value)) return false;
    broadcast({ t: 'modStore', id, name, value });
    return true;
  },
  saveDashboards: (dashboards) => applyPreferences({ dashboards }),
  saveListSections: (listSections) => applyPreferences({ listSections }),
  callerFolder: (caller) => ('session' in caller ? sessions.folderOf(caller.session) ?? null : null),
  sessions: () => sessions.list(),
  address: (sessionId) => sessions.address(sessionId),
  lastWords: (sessionId) => sessions.lastSaid(sessionId),
  relay: (botId, words) => messengers.relay(botId, words),
  send: (sessionId, text, caller) => {
    if ('messenger' in caller) messengers.awaitReply(caller.messenger, sessionId);
    sessions.send(sessionId, text);
  },
  answer: (sessionId, requestId, decision) => sessions.answer(sessionId, requestId, decision),
  reply: (sessionId, requestId, answers) => sessions.reply(sessionId, requestId, answers),
  interrupt: (sessionId) => sessions.interrupt(sessionId),
  rest: async (sessionId) => { await sessions.rest(sessionId); computers.rest(sessionId); await browsers.stopSession(sessionId); },
  simulators: {
    offeredTo: (sessionId) => simulators.ready && sessions.list().some((session) => session.id === sessionId && (iosProjects.has(session.cwd) || simulators.states()[sessionId])),
    use: simulators, apps: simulatorApps, settings: simulatorSettings,
  },
  remote: (sessionId, enabled) => { void sessions.remoteControl(sessionId, enabled); },
  rename: (sessionId, name) => sessions.rename(sessionId, name),
  setTags: (sessionId, tags) => sessions.setTags(sessionId, tags),
  dismissSuggestedTag: (sessionId) => sessions.dismissSuggestedTag(sessionId),
  renameTag,
  tune: (sessionId, change) => sessions.tune(sessionId, change),
  duplicate: (sessionId) => sessions.duplicate(sessionId),
  messages: (sessionId) => sessions.messagesOf(sessionId),
  fork: (sessionId, before) => sessions.fork(sessionId, before),
  previewRewind: (sessionId, before) => sessions.previewRewind(sessionId, before),
  rewind: (sessionId, before, files) => sessions.rewind(sessionId, before, files),
  undoRewind: (sessionId) => sessions.undoRewind(sessionId),
  retry: (sessionId, model) => sessions.retry(sessionId, model),
  markUnread: (sessionId) => sessions.markUnread(sessionId),
  machines: () => machineRelays.list(),
  startOnMachine: (machine, options) => machineRelays.start(machine, options),
  catalog: () => mods.catalog(),
  installMod,
  macApps: {
    offeredTo: (sessionId) => {
      const session = sessionOf(sessionId);
      return computerSupported === 'yes' && !!session && mayUseComputer(session);
    },
    turnOn: async (sessionId) => {
      const session = sessionOf(sessionId);
      if (!session || !macAgreed.delete(sessionId)) return 'unconfirmed';
      await computerCommand(computers, followComputer, computerSupported, session, 'on');
      return sessions.macAppsOnRequest(sessionId) === 'same' ? 'same' : { missing: computers.state(sessionId)?.missing ?? [] };
    },
  },
  connectTool: (sessionId, tool) => {
    if (connections.connected(tool)) return 'connected';
    const name = TOOLS.find((each) => each.id === tool)?.name.en ?? tool;
    void connections.signedIn(connections.connect(tool))
      .then((signed) => sessions.goOnRelaunched(sessionId, signed ? st.prompt.toolConnected(name) : st.prompt.toolNotConnected(name)))
      .catch((error: unknown) => log('connect_tool', error));
    return 'opened';
  },
  setPending: (sessionId, items) => {
    const removed = sessions.setPending(sessionId, items);
    teams.pendingChanged(sessionId).catch((error: unknown) => log('teams: cannot free a blocked agent', error));
    return removed;
  },
  showResult: async (sessionId, request) => {
    const session = sessions.list().find((each) => each.id === sessionId);
    const allowed = [...config.roots, ...(session ? [session.cwd] : []), attachmentsFolder(config.dataDir), uploadsFolder(config.dataDir), os.tmpdir(), '/tmp'];
    const files = request.items.map((item) => {
      const found = path.isAbsolute(item.path) ? allowed.map((root) => resolveInside(root, item.path)).find(Boolean) : null;
      if (!found || isHiddenPath(found, HIDDEN_FILES)) return null;
      const info = statSync(found);
      return info.isFile() ? { path: found, label: item.label, size: info.size, image: SHOWN_EXTENSIONS.has(path.extname(found).slice(1).toLowerCase().replace('jpeg', 'jpg')) } : null;
    });
    const missing = request.items.filter((_, index) => !files[index]).map((item) => item.path);
    return missing.length ? { missing } : sessions.showResult(sessionId, request, files.filter((file) => file !== null));
  },
  finish: (sessionId, quiet) => sessions.finishAfterTurn(sessionId, quiet),
  switchBrowser: (sessionId, browser) => sessions.switchBrowserOnRequest(sessionId, browser),
  keepSite: (site) => applyPreferences({ keptSites: keptSitesOf([...settings.preferences.keptSites, site]) }),
  sendFile: async (botId, file, caption) => {
    const allowed = [...config.roots, attachmentsFolder(config.dataDir), uploadsFolder(config.dataDir)];
    const found = path.isAbsolute(file) ? allowed.map((root) => resolveInside(root, file)).find(Boolean) : null;
    if (!found || isHiddenPath(found, HIDDEN_FILES) || !statSync(found).isFile()) throw new Error(st.messengers.fileRefused);
    await messengers.sendFile(botId, found, caption);
  },
  setBotModel: (botId, model) => messengers.setModel(botId, model),
  notify: (botId, sessionId, text) => messengers.notify(botId, sessionId, text),
  follow: (botId, sessionId, mode) => messengers.setFollow(botId, sessionId, mode),
  linkPullRequest: (sessionId, asked, watch) => pullRequests.link(sessionId, asked, watch),
  reportPoints: (sessionId, url, points) => pilotsOn.report(sessionId, url, points),
  reportReview: async (sessionId, url, points) => (url ? pilotsOn.reportReview(sessionId, url, points) : panel.report(sessionId, points)),
  watchPullRequest: (sessionId, url, watched) => pullRequests.setWatched(sessionId, url, watched),
  workers,
  teams: () => teams.list(),
  teamRuns: () => teams.state().runs,
  saveTeam: async (id, raw) => {
    // the second lock again, for the script steps
    const parsed = parseTeamInput(raw);
    if ('error' in parsed) return parsed;
    const saved = id ? teams.get(id) : undefined;
    return keepsScripts(saved, parsed.input) ? teams.save(id, raw) : { error: 'script' };
  },
  launchTeam: (id, task, account, choices, auto) => teams.launch(id, task, account, choices, auto),
  teamOf: (sessionId) => teams.runOf(sessionId),
  teamStatus: (runId) => teams.status(runId),
  startTeammate: (runId, memberId) => teams.startNow(runId, memberId),
  teamLostTags: (runId, text) => ({ tags: teams.lostTags(runId, text), names: teams.namesOf(runId) }),
  teamSay: (sessionId, text, news) => teams.say(sessionId, text, news),
  teamSendBack: (runId, memberId, note, from) => teams.sendBack(runId, memberId, note, from),
  teamVerdict: (sessionId, ok, reason) => teams.verdict(sessionId, ok, reason),
  tagTeamRun: (runId, tags) => teams.setTags(runId, tags),
  stopTeamRun: async (runId) => { await restTeamSessions(await teams.end(runId)); },
  haltTeamRun: (runId) => teams.halt(runId),
  continueTeamRun: (runId) => teams.continue(runId),
  reopenTeamRun: (runId) => teams.reopen(runId),
  renameTeamRun: (runId, name) => teams.rename(runId, name),
};


/** The Claude Code installed now: its updater replaces it in the background, the next launches start the new one */
let installedClaude = claude?.version ?? '';
/** a `claude update` is running: a second click waits for it */
let updating = false;
const claudeInfo = (): ClaudeInfo => (claude ? { found: true, version: installedClaude, path: claude.path } : { found: false });
/** Reads the installed version again (no network: the executable answers); tells the pages when it changed. */
async function checkClaudeVersion() {
  const version = claude && await readVersion(claude.path);
  if (!version || version === installedClaude) return;
  installedClaude = version;
  broadcast({ t: 'claude', claude: claudeInfo() });
}
async function refreshClaude() {
  if (claude) return;
  const found = await findClaude();
  if (!found) return;
  claude = found;
  installedClaude = found.version;
  sessions.attachClaude(claudeRunners(found));
  broadcast({ t: 'claude', claude: claudeInfo() });
}
/** who Claude Code is signed in as, as last told to the pages; read again when a page connects (a terminal login changes it too) */
let account: ClaudeAccount | null = null;
/** Reads the account again and tells the pages when it changed, or always after a login or logout (`failed`: why it did not work). */
async function checkAccount(after?: { failed?: string }) {
  const found = claude && await readAccount(claude.path, buildClaudeEnvironment(process.env, config.passthrough));
  const next = found ?? account ?? { loggedIn: false };
  const changed = JSON.stringify(next) !== JSON.stringify(account);
  account = next;
  await pinFirstEmail(MAIN_ACCOUNT);
  if (changed || after) broadcast({ t: 'claudeAccount', account: after?.failed ? { ...next, failed: after.failed } : next });
  if (changed) broadcastAccounts();
}
setInterval(() => {
  if (!sessions.signedOutAccounts().size) return;
  Promise.all([signings.has(MAIN_ACCOUNT) ? undefined : checkAccount(), checkAccounts()]).then(resumeSignedInElsewhere, (error: unknown) => log('cannot read the Claude accounts', error));
}, REFUSED_CHECK_MS).unref();
// the conversations left alone long enough are compacted, one at a time (Preferences.idleCompact)
const absences = new AbsenceWatch({ file: path.join(config.dataDir, 'absence.json'), log });
const writeResults = (since: number) => {
  if (!settings.preferences.absenceRecap) return;
  sessions.writeResults(since, settings.preferences.language ?? 'fr').catch((error: unknown) => log('cannot write what the sessions came to', error));
};
const userActive = () => {
  const absence = absences.active();
  if (!absence) return;
  broadcast({ t: 'absence', absence });
  writeResults(absence.from);
};
setInterval(() => { if (Date.now() - absences.activeAt >= AWAY_MS) writeResults(absences.activeAt); }, 60_000).unref();
setInterval(() => sessions.compactIdle(settings.preferences.idleCompact), 60_000).unref();
setInterval(() => { checkClaudeVersion().catch((error: unknown) => log('cannot read the Claude Code version', error)); }, CLAUDE_CHECK_MS).unref();

/** Claude Code's own settings, read again whenever a page connects (the user may have changed them in its /config) */
let claudeDefaults = await readClaudeDefaults(os.homedir());
async function checkClaudeDefaults() {
  const found = await readClaudeDefaults(os.homedir());
  if (JSON.stringify(found) === JSON.stringify(claudeDefaults)) return;
  claudeDefaults = found;
  broadcast(preferencesMessage());
}

function atMostEvery(task: () => Promise<void>, ms: number): () => Promise<void> {
  let running: Promise<void> | null = null;
  let doneAt = Number.NEGATIVE_INFINITY;
  return () => {
    if (running) return running;
    if (Date.now() - doneAt < ms) return Promise.resolve();
    running = task().finally(() => {
      running = null;
      doneAt = Date.now();
    });
    return running;
  };
}
const versionOnConnection = atMostEvery(checkClaudeVersion, CONNECTION_CHECK_MS);
const accountOnConnection = atMostEvery(() => checkAccount(), CONNECTION_CHECK_MS);
const accountsOnConnection = atMostEvery(checkAccounts, CONNECTION_CHECK_MS);
const defaultsOnConnection = atMostEvery(checkClaudeDefaults, CONNECTION_CHECK_MS);
const workersOnConnection = atMostEvery(checkWorkersSignIn, WORKER_CHECK_MS);
const preferencesMessage = (): ServerMessage => ({ t: 'preferences', preferences: settings.preferences, roots: config.roots, onboarded: settings.onboarded, claudeDefaults });
prepareSounds(config.dataDir, log);
/** the kit the mods load, and the guide their sessions read: beside the page once built, in public/ while developing */
const MOD_KIT = path.join(DEV ? path.join(ROOT, 'public') : DIST, 'mod-kit');
const modKeys = await keyShelf('mod', 'mods-env.json');
keyStores.modKeys = modKeys;
const mods = new Mods({ folder: modsFolder(config.dataDir), kitDir: MOD_KIT, catalogDir: path.join(path.dirname(MOD_KIT), 'mod-catalog'), seenFile: path.join(config.dataDir, 'mods-seen.json'), keys: modKeys, trashFile: path.join(config.dataDir, 'mods-trashed.json'), uses: (id) => connections.usedByMod(id), secret, port: config.modsPort, onChange: (list) => {
  // none at all: the folder may only be out of reach
  if (list.length) connections.keepMods(new Set(list.map((each) => each.id)));
  broadcast({ t: 'mods', mods: list });
}, log });
await mods.prepare();
mods.updateUntouched(settings.preferences.language ?? 'fr');
/** Installs a mod of the catalogue, with the connection of its tool when it can only mean one: the user picks among several. */
function installMod(id: string, another: boolean): ModInfo | null {
  const entry = mods.catalog().find((each) => each.id === id), tool = entry && toolOfMod(entry);
  const copies = mods.list().filter((each) => each.catalog?.id === id).map((each) => each.id);
  const free = tool ? connections.onlyFree(tool, copies) : null;
  const made = mods.install(id, settings.preferences.language ?? 'fr', another ? { called: free?.label ?? '' } : undefined);
  if (!made || !tool || !free || copies.includes(made.id)) return made;
  connections.giveMod(made.id, tool, free.id);
  mods.announce();
  return made;
}
await dropClosedFromSections();
// a key of the vault changed: the sessions it was handed to, Settings > Keys, the triggers' and the mods' names
if (vault) writeVaultOwners(VAULT_OWNERS, vault);
vault?.watch(() => {
  writeVaultOwners(VAULT_OWNERS, vault);
  secretStore.vaultChanged();
  broadcast(keysMessage());
  broadcast(triggersMessage());
  broadcast({ t: 'mods', mods: mods.list() });
});
/** Checks a session may use its browser for `os-secret` (the shared one: only if it was given it). */
function browserOf(sessionId: string, shared: boolean) {
  if (!browsers.available) throw new Error(st.sessions.noBrowser);
  if (shared && !sessions.hasSharedBrowser(sessionId)) throw new Error('this session has no shared browser');
}

const { server, hooksServer, modsServer } = createWebServer({ policy, distDir: DIST, soundsDir: soundsFolder(config.dataDir), attachmentsDir: attachmentsFolder(config.dataDir), uploadsDir: uploadsFolder(config.dataDir), mobileUpdatesDir: mobileUpdatesFolder(config.dataDir), dev: DEV, devPort: DEV_PORT, log, onConnection, transcribe, dictation,
  devices: {
    authenticate: (cookie, via) => devices.authenticate(cookie, via)?.id ?? null,
    challenge: (deviceId) => devices.challenge(deviceId),
    proofValid: (deviceId, proof) => devices.proofValid(deviceId, proof),
    computer: isComputer,
    hold: (deviceId, res) => deviceAnswers.hold(deviceId, res),
    offerOpen: (via, kind) => devices.offerOpen(via, kind),
    link: async (input, via, kind) => {
      const outcome = await devices.link(input, via, kind);
      if (outcome.kind === 'requested') deviceNews(st.devices.asks(outcome.name));
      if (outcome.kind === 'cancelled') {
        deviceNews(st.devices.twice);
        broadcast({ t: 'toast', kind: 'error', text: st.devices.twice }, 'master');
      }
      if (outcome.kind === 'requested' || outcome.kind === 'cancelled') pairingChanged();
      return outcome;
    },
    trusted: (login) => settings.preferences.tailscaleTrust && phoneOwner !== null && login.trim().toLowerCase() === phoneOwner,
    linkTrusted: (name, publicKey, via) => {
      const outcome = devices.linkTrusted(name, publicKey, via);
      if (outcome.kind === 'linked') { deviceNews(st.devices.linked(outcome.device.name)); pairingChanged(); }
      return outcome;
    },
    claim: (requestId, code, via) => {
      const outcome = devices.claim(requestId, code, via);
      if (outcome.kind === 'linked') deviceNews(st.devices.linked(outcome.device.name));
      if (outcome.kind === 'linked' || outcome.kind === 'expired') pairingChanged();
      return outcome;
    },
    deny: denyFromDevice,
    allow: allowFromDevice,
    resubscribe: (deviceId, subscription) => { devices.setPush(deviceId, subscription); pushChanged(deviceId); },
  },
  devicePermissions,
  machineFiles: machineFiles({
    find: (id) => {
      const machine = machines.get(id);
      return machine && { ...machine, online: machineRelays.list().some((each) => each.id === id && each.state === 'online') };
    },
  }),
  sessionFile: (sessionId, relative, fromDevice) => { try { return fileAt(filesRoot(sessionId), relative, closedTo(fromDevice)); } catch { return null; } },
  browser: { watch: (sessionId, lane, res) => browsers.watch(browserId(sessionId, lane), res), version: (sessionId, lane) => browsers.version(sessionId, lane), key: (sessionId) => browserKey(secret, sessionId), known: (sessionId) => sessions.list().some((session) => session.id === sessionId),
    socket: (sessionId, lane) => browsers.socket(sessionId, lane), connect: (client, upstream, sessionId, lane) => browsers.connect(client, upstream, browserId(sessionId, lane)),
    shared: { key: sharedKey, version: () => browsers.sharedVersion(), socket: () => browsers.sharedSocket(), connect: (client, upstream, owner) => browsers.relay(client, upstream, owner) } },
  simulators: { follow: watchScreen, watch: (sessionId, res) => simulators.watch(sessionId, res), stream: (sessionId, socket, quality) => simulators.stream(sessionId, socket, quality), capture: (sessionId) => simulators.capture(sessionId), film: (sessionId) => simulators.film(sessionId), drop: (upload, name, bytes) => droppedApps.add(upload, name, bytes) },
  computer: {
    key: (sessionId) => computerKey(secret, sessionId),
    on: (sessionId) => computers.state(sessionId)?.on === true,
    handle: (sessionId, body) => handleComputer({ act: (request) => computers.act(sessionId, request), planMode: () => planMode(sessionId) }, body, VERSION),
    watch: (sessionId, res, deviceId) => computers.watch(sessionId, res, deviceId),
    icon: (sessionId, bundleId) => computers.icon(sessionId, bundleId),
  },
  mods: { kitDir: MOD_KIT, port: config.modsPort, key: (id) => modKey(secret, id), file: (id, relative) => mods.file(id, relative) },
  secrets: {
    key: (sessionId) => secretsKey(secret, sessionId),
    known: (sessionId) => sessions.list().some((session) => session.id === sessionId),
    answer: (sessionId, action, form) => answerSecrets({ sessionId, action, form }, {
      store: secretStore, roots: () => config.roots,
      ask: (id, names, why, card) => sessions.askSecrets(id, names, why, card),
      // a run nobody follows on a chat bot cannot wait for an answer in the page
      unattended: (id) => !!sessions.placeOf(id)?.trigger && !messengers.followedSession(id),
      setCookie: (id, cookie, shared) => { browserOf(id, shared); return browsers.setCookie(id, cookie, shared); },
      signIn: (id, { url, username, password }) => { browserOf(id, false); return browsers.signIn(id, url, { username, password }); },
      type: (id, { value, url, shared, anyField }) => { browserOf(id, shared); return browsers.typeInto(id, value, url, shared, anyField); },
    }),
  },
  hooks: async (id, token, body) => {
    const trigger = triggers.hook(id, token);
    if (!trigger) return 'unknown';
    // the call's own model, effort and account for some agents, read only when the trigger allows it, and checked before anything starts
    const picked = hookChoices(trigger, body, accountsList(), (team, choices) => teams.checkChoices(team, choices));
    if ('refused' in picked) return picked;
    return (await triggers.fire(trigger.id, 'webhook', body, {}, picked.choices)).outcome;
  },
  tools: {
    known: reachesTool,
    key: (sessionId, connection) => relayKey(secret, sessionId, connection),
    relay: (connection, request, res) => relay(connections, connection, request, res),
    answer: (answer) => connections.answer(answer),
  },
  mcp: {
    key: (sessionId) => sessionMcpKey(secret, sessionId),
    known: (sessionId) => sessions.list().some((session) => session.id === sessionId && !session.untrusted),
    external: () => externalKey.current,
    messenger: (botId) => (messengers.has(botId) ? messengerMcpKey(secret, botId) : null),
    handle: (caller, body) => handleMcp(mcpApi, caller, body, VERSION),
  },
});

/**
 * What `hello` tells a linked device about itself: a computer its own scope (it has no notifications of its own) and this
 * server's version and run; a phone what the permissions in effect let it do, and its notifications.
 */
function deviceHello({ id, name, kind }: DeviceInfo) {
  if (kind === 'computer') return { device: { id, name, scope: computerScope() }, version: VERSION, boot: BOOT };
  const keys = vapidOrNull();
  return { device: { id, name, scope: deviceScope(devicePermissions()), ...(keys ? { push: { key: keys.publicKey, on: devices.pushOn(id) } } : {}) } };
}

/** A page's own link to each machine, closed with it, and what its hello tells of them: a linked computer reaches none. */
function machinesFor(socket: WebSocket, computer: boolean, listener: TerminalListener) {
  if (computer) return { page: null, hello: {} };
  const page = machineRelays.page(listener);
  socket.on('close', () => page.close());
  return { page, hello: { machines: machineRelays.list() } };
}

function onConnection(socket: WebSocket, principal: Principal, address: string) {
  const device = principal.kind === 'device' ? devices.list().find((each) => each.id === principal.deviceId) : undefined;
  // unlinked since its upgrade: nothing tells what it was, so it gets nothing
  if (principal.kind === 'device' && !device) { socket.terminate(); return; }
  const computer = device?.kind === 'computer';
  const caller: Caller = { ...principal, computer };
  clients.set(socket, caller);
  const send = (message: ServerMessage) => {
    const shown = shownTo(caller, outgoing(message), devicePermissions());
    if (shown && socket.readyState === socket.OPEN) socket.send(JSON.stringify(shown));
  };
  let alive = true;
  socket.on('pong', () => { alive = true; });
  const heartbeat = setInterval(() => {
    if (!alive) { socket.terminate(); return; }
    alive = false;
    socket.ping();
  }, PING_INTERVAL_MS);
  // what a tab sends to the page, with the same guard as broadcast against a page that does not read
  const terminalListener: TerminalListener = (message) => {
    if (socket.bufferedAmount > MAX_BUFFERED_BYTES) { socket.terminate(); return; }
    send(message);
  };
  let search: AbortController | null = null;
  const findConversations = (cwd: string, query?: string) => {
    search?.abort();
    const controller = new AbortController();
    search = controller;
    sessions.conversations(cwd, query, controller.signal)
      .then((conversations) => { if (!controller.signal.aborted) send({ t: 'conversations', cwd, ...(query ? { query } : {}), conversations }); })
      .catch((error: unknown) => { if (!controller.signal.aborted) send({ t: 'toast', kind: 'error', text: error instanceof Error ? error.message : String(error) }); })
      .finally(() => { if (search === controller) search = null; });
  };
  socket.on('close', () => {
    const inFront = presence.get(socket)?.active === true;
    search?.abort(); clients.delete(socket); logReaders.delete(socket); presence.delete(socket); clearInterval(heartbeat); terminals.detachAll(terminalListener);
    if (caller.kind === 'device') pushSender.pageMoved(caller.deviceId, inFront, false);
  });
  socket.on('error', (error) => record('websocket error', error, false));
  const machines = machinesFor(socket, computer, terminalListener);
  if (device && devices.touch(device.id, address)) deviceNews(st.devices.firstConnection(device.name));
  // the desktop's Settings > Devices shows when each was last seen
  if (device) broadcast(devicesMessage(), 'master');

  lookForIosFolders();
  send({
    t: 'hello', claude: claudeInfo(), roots: config.roots,
    sessions: sessions.list(), commands: sessions.getCommands(), folderCommands: sessions.getFolderCommands(), models: sessions.getModels(), quota: sessions.getQuota(), build: BUILD, absence: absences.absence, activeAt: absences.activeAt, capabilities: [...CAPABILITIES], crew: crew.list(),
    preferences: settings.preferences, onboarded: settings.onboarded, rootsLocked: config.rootsLocked, claudeDefaults, appUpdate, workerStatus: { ...workerStatus }, workerDetails, catalogFound, limitQuestions: sessions.openLimitQuestions(),
    browsers: browsers.states(), browserAvailable: browsers.available, computers: computers.states(), computerSupport: computerSupported, simulators: simulators.states(), simulatorApps: simulatorApps.states(), simulatorSupport: iosSimulators.support, androidSupport: emulators.support, iosFolders, mods: mods.list(), modCatalog: mods.catalog(), editors: installedEditors().map(({ id, name }) => ({ id, name })),
    ...machines.hello,
    ...(device ? deviceHello(device) : {}),
  });
  // a link being made, or why the last one was not
  if (caller.kind === 'master') send(machineRelays.message());
  if (caller.kind === 'master' || (!computer && devicePermissions().full)) { send(devicesMessage()); send(placesMessage()); send({ t: 'computerApps', apps: computers.apps() }); }
  versionOnConnection().catch((error: unknown) => log('cannot read the Claude Code version', error));
  if (workersFound().length) workersOnConnection().catch((error: unknown) => log('cannot read the external agents sign-in', error));
  if (account) send({ t: 'claudeAccount', account });
  if (process.platform === 'win32') send({ t: 'terminals', choices: findTerminals() });
  send(terminals.message());
  if (!signings.has(MAIN_ACCOUNT)) accountOnConnection().catch((error: unknown) => log('cannot read the Claude Code account', error));
  send({ t: 'accounts', accounts: accountsList() });
  accountsOnConnection().catch((error: unknown) => log('cannot read the Claude accounts', error));
  defaultsOnConnection().catch((error: unknown) => log('cannot read the Claude Code settings', error));
  send({ t: 'automata', state: automata.state });
  send(triggersMessage());
  send(teamsMessage());
  send(agentsMessage());
  send(keysMessage());
  send(forgesMessage());
  /** a page saying whether it is in front */
  const inPresence = (message: Extract<ClientMessage, { t: 'presence' }>) => {
    // the user touching a page counts for this computer's pages only: a phone's own counts by being in front
    const inputAt = caller.kind === 'master' && message.input ? Date.now() : presence.get(socket)?.inputAt ?? 0;
    const inFront = presence.get(socket)?.active === true;
    presence.set(socket, { active: message.active, inputAt, inBrowser: message.inBrowser === true });
    if (caller.kind === 'device') { pushSender.pageMoved(caller.deviceId, inFront, message.active); glanceChanged(); }
    if (caller.kind === 'master' ? message.input : message.active) userActive();
  };
  /** a phone's own notifications; false for any other message */
  const ownNotifications = (message: ClientMessage): boolean => {
    if (message.t !== 'pushSubscribe' && message.t !== 'pushUnsubscribe' && message.t !== 'apnsActivity' && message.t !== 'apnsRegister' && message.t !== 'apnsUnregister') return false;
    if (caller.kind !== 'device') { send({ t: 'toast', kind: 'error', text: st.push.onlyDevice }); return true; }
    if (message.t === 'apnsActivity') {
      devices.setActivity(caller.deviceId, message.token);
      glanceChanged();
      return true;
    }
    if (message.t === 'pushSubscribe' || message.t === 'pushUnsubscribe') {
      if (message.t === 'pushSubscribe') vapidOrNull();
      devices.setPush(caller.deviceId, message.t === 'pushSubscribe' ? parsePushSubscription(message.subscription) : null);
    } else {
      if (message.t === 'apnsRegister') apnsConfig = readApnsConfig(apnsFile);
      devices.setApns(caller.deviceId, message.t === 'apnsRegister' ? { token: message.token, sandbox: message.sandbox } : null);
    }
    pushChanged(caller.deviceId);
    return true;
  };
  /** what is about this socket or its device, answered here; false for what `handle` does */
  const ofThisSocket = (message: ClientMessage): boolean => {
    switch (message.t) {
      case 'unlinkMe':
        if (caller.kind === 'device' && computer) unlinkDevice(caller.deviceId);
        else send({ t: 'toast', kind: 'error', text: st.devices.forbidden });
        return true;
      case 'presence': inPresence(message); return true;
      case 'conversations': findConversations(message.cwd, message.query); return true;
      case 'getLogs': logReaders.add(socket); return false;
      case 'stopLogs': logReaders.delete(socket); return true;
      default: return ownNotifications(message);
    }
  };
  /** what is not a message we know */
  const unread = (raw: unknown) => {
    // a subscription to a push service we do not send to: the phone is told, and keeps it off
    if (caller.kind !== 'device' || !isJson(raw) || raw.t !== 'pushSubscribe') return;
    send({ t: 'toast', kind: 'error', text: st.push.badSubscription });
    send({ t: 'push', on: devices.pushOn(caller.deviceId) });
  };
  // async so that once.ts knows when it is done with one: it still runs as far as its first wait, in the order received
  const receive = async (raw: unknown, message: ClientMessage | null) => {
    if (!message) { unread(raw); return; }
    // a device's scope (computer-scope.ts, device-scope.ts): what it may not do is refused here, whatever its page shows
    if (caller.kind === 'device') {
      if (!(computer ? computerMay(message) : deviceMay(message, devicePermissions(), devices.pairing()?.kind))) { send(refusal(message, st.devices.forbidden)); return; }
      // a device in use is not idle: its 30 days start again (written once a minute at most)
      devices.touch(caller.deviceId, address);
    }
    // about a machine or a session of one: passed on to it, never handled here
    if (machines.page?.route(message, caller.kind === 'device' && !devicePermissions().full)) return;
    if (ofThisSocket(message)) return;
    if (computer) computerMessages.add(message);
    if (caller.kind === 'master' && message.t === 'answer' && message.decision === 'allow'
      && sessionOf(message.sessionId)?.permissions.some((each) => each.requestId === message.requestId && each.tool === USE_MAC_APPS_TOOL)) macAgreed.add(message.sessionId);
    await handle(message, send, terminalListener, caller.kind === 'device' && (computer || !devicePermissions().full)).catch((error: unknown) => send(refusal(message, error instanceof Error ? error.message : String(error))));
  };
  socket.on('message', (data) => {
    // cut off (unlinked, revoked): what was already on its way is not run
    if (!clients.has(socket)) return;
    if (stopping) { send({ t: 'toast', kind: 'error', text: st.server.stoppingRetry }); return; }
    let message: ClientMessage | null = null;
    let raw: unknown = null;
    try { raw = JSON.parse(String(data)); message = parseClientMessage(raw); } catch { /* not JSON */ }
    // a linked computer's mid (server/once.ts): read here, it is no part of the message
    const done = device && computer ? once.apply(device.id, raw, () => receive(raw, message), (mid) => send({ t: 'took', mid })) : receive(raw, message);
    done.catch((error: unknown) => record('websocket message', error, false));
  });
}

/** The files and folders "@" offers in the message field, its folder's list kept for the keystrokes that follow. */
const findPaths = pathFinder();
const officeDirReal = realpathSync(config.dataDir);
const closedTo = (fromDevice: boolean) => closedToExplorer(officeDirReal, KEY_FILES, fromDevice);

/**
 * Where "@" looks for paths: a session's folder (filesRoot), or a folder of the launcher inside the allowed ones; null
 * when it is neither (a session gone, a folder outside): the field then offers no path, without a word.
 */
function mentionRoot(message: { sessionId: string } | { cwd: string }): string | null {
  if ('cwd' in message) return resolveAllowedDirectory(message.cwd, config.roots);
  try { return filesRoot(message.sessionId); } catch { return null; }
}

/** The real folder a session's explorer works in: its own, as long as it stays among the allowed ones. */
function filesRoot(sessionId: string): string {
  const cwd = sessions.folderOf(sessionId);
  if (!cwd) throw new Error(st.sessions.notFound);
  const root = resolveAllowedDirectory(cwd, [...config.roots, ...(config.ownRoots ?? [])]);
  if (!root) throw new Error(st.files.outside);
  return root;
}

/** The messages a linked computer sent: restricted like a phone's, but its sessions pick their agent (it has a terminal). */
const computerMessages = new WeakSet<ClientMessage>();

/** `fromDevice`: sent by a linked computer, or by a linked phone without full access, already let through by its scope (computer-scope.ts, device-scope.ts). */
async function handle(message: ClientMessage, send: (message: ServerMessage) => void, terminalListener: TerminalListener, fromDevice = false) {
  const closed = closedTo(fromDevice);
  // a phone's sessions run on Claude; Atrium's own files stay closed to it and to a linked computer alike
  const fromPhone = fromDevice && !computerMessages.has(message);
  const toolFailed = (error: unknown) => send({ t: 'toast', kind: 'error', text: error instanceof Error ? error.message : String(error) });
  switch (message.t) {
    case 'create': {
      const asked = fromPhone ? deviceSession(message.options, (account) => !!accounts.apiOf(account), !!claude) : message.options;
      if (!asked) throw new Error(st.devices.forbidden);
      try {
        const { session, takenName } = await startSession(asAgent({ ...asked, provider: asked.provider ?? newSessionProvider(settings.preferences, agentsReady(), !!claude) }), message.options.background === 'pipeline' ? { afterwards: 'hide', ...(fromDevice ? {} : { allowedTools: PIPELINE_TOOLS }) } : {});
        if (takenName) send({ t: 'toast', kind: 'info', text: st.server.nameTaken(takenName, session.name) });
      } catch (error) {
        // the page asks the user, then asks again with their answer (SessionOptions.trust)
        if (error instanceof TrustNeeded) { send({ t: 'trustNeeded', cwd: error.cwd, code: error.code }); return; }
        throw error;
      }
      break;
    }
    case 'send': sessions.takeOver(message.sessionId); sessions.send(message.sessionId, message.text, message.images, message.files); break;
    case 'answer': sessions.answer(message.sessionId, message.requestId, message.decision); break;
    case 'reply': sessions.reply(message.sessionId, message.requestId, message.answers); break;
    case 'secrets': sessions.giveSecrets(message.sessionId, message.requestId, message.entries, { stored: message.stored ?? [], always: message.always === true }); break;
    case 'forgetSecrets': sessions.forgetSecrets(message.sessionId, message.names); break;
    case 'interrupt': sessions.interrupt(message.sessionId); break;
    case 'unqueue': sessions.unqueue(message.sessionId, message.queueId); break;
    case 'sendNow': sessions.sendNow(message.sessionId); break;
    case 'resumeNow': sessions.resumeNow(message.sessionId); break;
    case 'limitAnswer': sessions.limitAnswer(message.questionId, message.choice, message.sessions); break;
    case 'switchProvider':
      if (fromPhone && !deviceMaySwitch(message.to, sessions.list().find((session) => session.id === message.sessionId))) throw new Error(st.devices.forbidden);
      sessions.switchByHand(message.sessionId, message.to);
      break;
    case 'aside': sessions.aside(message.sessionId, message.question, message.follow); break;
    case 'asideClose': sessions.closeAside(message.sessionId); break;
    case 'preferences': {
      const placedBefore = settings.preferences.listSections?.placed ?? {};
      await applyPreferences(message.preferences);
      const placedAfter = message.preferences.listSections?.placed;
      if (placedAfter) for (const id of new Set([...Object.keys(placedBefore), ...Object.keys(placedAfter)])) if (placedBefore[id] !== placedAfter[id]) {
        if (id.startsWith('run:')) await teams.sectionByHand(id.slice(4)); else sessions.sectionByHand(id);
      }
      break;
    }
    case 'onboard': {
      const { roots, ...rest } = message.preferences;
      const chosen = settings.returning ? { defaultFolder: rest.defaultFolder, model: rest.model, permissionMode: rest.permissionMode, isolate: rest.isolate, language: rest.language, defaultProvider: rest.defaultProvider, ...Object.fromEntries(BUILT_IN_CLIS.map((cli) => [workerModelKey(cli), rest[workerModelKey(cli)]])), ...(rest.agents ? { agents: rest.agents } : {}) } : rest;
      await settings.update({ ...chosen, ...(!config.rootsLocked ? { roots } : {}) }, true);
      setServerLanguage(settings.preferences.language ?? 'fr');
      applyRoots();
      applyMaxLive();
      broadcast({ t: 'crew', crew: crew.list() });
      broadcast(agentsMessage());
      broadcast(preferencesMessage());
      break;
    }
    case 'suggestRoots': send({ t: 'rootSuggestions', suggestions: suggestRoots(os.homedir(), process.platform === 'win32' ? await windowsKnownFolders(os.homedir(), process.env.OPEN_SPACE_KNOWN_FOLDERS) : undefined) }); break;
    case 'presence': case 'pushSubscribe': case 'pushUnsubscribe': case 'apnsRegister': case 'apnsUnregister': case 'apnsActivity': break;
    case 'close': await sessions.close(message.sessionId); break;
    case 'tune': await sessions.tune(message.sessionId, { model: message.model, effort: message.effort, ultracode: message.ultracode, fastMode: message.fastMode, permissionMode: message.permissionMode, options: message.options }); break;
    case 'rename': sessions.rename(message.sessionId, message.name); break;
    case 'tags': sessions.setTags(message.sessionId, message.tags, true); break;
    case 'seen': sessions.markSeen(message.sessionId, message.seq); break;
    case 'unread': sessions.markUnread(message.sessionId); break;
    case 'dismissPending': sessions.dismissPending(message.sessionId, message.id); break;
    case 'dismissSuggestedTag': sessions.dismissSuggestedTag(message.sessionId); break;
    case 'renameTag': await renameTag(message.from, message.to); break;
    case 'forges': await detectForges(); break;
    // none is waited for: Claude Code takes a second to answer, a sign-in minutes
    case 'tools': if (message.list) tellTools(); else void Promise.all([tools.refresh(message.again), connections.refresh(message.again)]).catch(toolFailed); break;
    case 'addTool': {
      const { tool, account: first } = message;
      if (!TOOLS.find((each) => each.id === tool)?.claudeOnly) { connections.add({ tool }); break; }
      void tools.add({ tool }).then((name) => (first === undefined ? undefined : tools.login(name, first))).catch(toolFailed);
      break;
    }
    case 'addServer': connections.add({ name: message.name, url: message.url }); break;
    case 'connection':
      if (message.do === 'cancel') connections.cancel(message.id);
      else void (message.do === 'login' ? connections.login(message.id) : connections.remove(message.id)).catch(toolFailed);
      break;
    case 'nameConnection': connections.name(message.id, message.label); break;
    case 'removeServer': void Promise.all([connections.removeTool(message.name), tools.remove(message.name)]).catch(toolFailed); break;
    case 'serverLogin': void tools.login(message.name, message.account).catch(toolFailed); break;
    case 'serverLoginCancel': tools.cancel(message.name, message.account); break;
    case 'serverLogout': void tools.logout(message.name, message.account).catch(toolFailed); break;
    case 'checkSetup': {
      await Promise.all([refreshClaude().then(() => checkAccount()), refreshAgents(), detectForges()]);
      const git = await runCli('git', ['--version']);
      const programs = await Promise.all(workersFound().map(async (cli) => {
        const file = await agentFile(cli, settings.preferences.agents ?? [], workerEnv);
        return file ? [[cli, await agentProgram(file, workerEnv)] as const] : [];
      }));
      send({ t: 'setup', git: git.code === 0 ? git.stdout.trim().replace(/^git version /, '').split(/\s/)[0] ?? null : null, agents: Object.fromEntries(programs.flat()) });
      break;
    }
    case 'testNotification': notifyText(st.notifier.testTitle, st.notifier.testBody, log); break;
    case 'pullRequest': pullRequests.setWatched(message.sessionId, message.url, message.watched, message.unlink === true); break;
    case 'accountsBrowser': sessions.setAccountsBrowser(message.sessionId, message.browser); break;
    case 'wake': sessions.callBack(message.sessionId); break;
    case 'rest': await sessions.rest(message.sessionId); computers.rest(message.sessionId); browsers.stopSession(message.sessionId); break;
    case 'forget': pilotsOn.forget(message.sessionId); autopilot.forget(message.sessionId); panel.forget(message.sessionId); await sessions.forget(message.sessionId, message.branch); await browsers.forget(message.sessionId); break;
    case 'computer': {
      const session = sessionOf(message.sessionId);
      if (session) await computerCommand(computers, followComputer, computerSupported, session, message.action);
      break;
    }
    case 'computerAnswer': computers.answer(message.sessionId, message.cardId, message.answer); break;
    case 'computerForget': computers.forgetApp(message.bundleId); break;
    case 'computerStop': computers.stop(message.sessionId); break;
    case 'browser':
      if (sessions.list().some((session) => session.id === message.sessionId)) await browsers.act(browserId(message.sessionId, message.lane), message.action).catch((error: unknown) => log('browser', error));
      break;
    // a click lost while a tab closes is not worth telling
    case 'browserInput': await browsers.input(browserId(message.sessionId, message.lane), message.input).catch(() => {}); break;
    case 'simulator':
      if (!sessions.list().some((session) => session.id === sessionOfSimulator(message.sessionId) && !isOver(session))) break;
      try {
        const turned = simulators.states()[message.sessionId]?.orientation;
        // all to the same side, wherever each one was
        const action = message.all && message.action.kind === 'rotate' && turned ? { kind: 'rotate' as const, to: turned === 'portrait' ? 'landscape_left' as const : 'portrait' as const } : message.action;
        const shared = message.all && (SHARED_BUTTONS as readonly string[]).includes(message.action.kind);
        await Promise.all((shared ? simulators.liveOf(sessionOfSimulator(message.sessionId)) : [message.sessionId]).map((id) => simulators.act(id, action)));
        if (message.action.kind === 'elements') send({ t: 'simulatorElements', sessionId: message.sessionId, ...await simulators.elements(message.sessionId).catch(() => ({ udid: '', elements: null })) });
        if (message.action.kind === 'devices') send({ t: 'simulatorDevices', devices: await simulators.devices() });
      } catch (error) {
        log('simulator', error);
        send({ t: 'toast', kind: 'error', text: st.simulator.failed(error instanceof Error ? error.message : String(error)) });
      }
      break;
    case 'simulatorApp':
      if (!sessions.list().some((session) => session.id === sessionOfSimulator(message.sessionId) && !isOver(session))) break;
      try {
        await onSimulatorApp(message.sessionId, message.action);
        if (['installed', 'open', 'close', 'uninstall', 'install', 'pick'].includes(message.action.kind)) send({ t: 'installedApps', sessionId: message.sessionId, apps: await simulatorApps.installed(message.sessionId) });
      } catch (error) {
        log('simulator app', error);
        send({ t: 'toast', kind: 'error', text: st.simulator.failed(error instanceof Error ? error.message : String(error)) });
      }
      break;
    case 'simulatorSettings':
      if (!sessions.list().some((session) => session.id === sessionOfSimulator(message.sessionId) && !isOver(session))) break;
      try {
        await simulatorSettings.act(message.sessionId, message.action);
      } catch (error) {
        log('simulator settings', error);
        const why = error instanceof Error ? error.message : String(error);
        send({ t: 'toast', kind: 'error', text: /not authorized/i.test(why) ? st.simulator.pushRefused : st.simulator.failed(why) });
      }
      break;
    // a touch lost while the simulator goes off is not worth telling
    case 'simulatorInput':
      await Promise.all((message.all ? simulators.liveOf(sessionOfSimulator(message.sessionId)) : [message.sessionId]).map((id) => simulators.input(id, message.input).catch(() => {})));
      break;
    case 'folderInfo': send({ t: 'folderInfo', cwd: message.cwd, repo: await sessions.folderInfo(message.cwd) }); break;
    case 'branch':
      switch (message.action) {
        case 'merge': await sessions.mergeBranch(message.sessionId); break;
        case 'pr': sessions.pullRequest(message.sessionId); break;
        case 'discard': await sessions.discardBranch(message.sessionId); break;
        case 'refresh': await sessions.refreshBranch(message.sessionId); break;
        case 'dismiss': sessions.dismissMerge(message.sessionId); break;
      }
      break;
    case 'branches': send({ t: 'branches', cwd: message.cwd, ...await sessions.branches(message.cwd) }); break;
    case 'cleanBranches': {
      // the panel waits for this answer: it comes even when the cleaning failed as a whole (the error then shows as a toast)
      const failed = await sessions.cleanBranches(message.cwd, message.branches).catch((error: unknown) => {
        send({ t: 'toast', kind: 'error', text: error instanceof Error ? error.message : String(error) });
        return message.branches.map((row) => row.branch || row.folder || '');
      });
      send({ t: 'branches', cwd: message.cwd, ...await sessions.branches(message.cwd), ...(failed.length ? { failed } : {}) });
      break;
    }
    case 'log': send({ t: 'log', sessionId: message.sessionId, ...await sessions.readLog(message.sessionId, message.after) }); break;
    case 'getLogs': send({ t: 'logs', entries: serverLog.list() }); break;
    case 'clearLogs': serverLog.clear(); broadcast({ t: 'logs', entries: [], cleared: true }); break;
    case 'directories': send({ t: 'directories', directories: await sessions.directories() }); break;
    case 'duplicate': {
      // a device's copy goes through the roots and the trust again, as a new session would
      await sessions.duplicate(message.sessionId, undefined, fromDevice);
      break;
    }
    case 'updateAgent': {
      const { cli } = message;
      if (updatingAgents.has(cli)) break;
      const file = await agentFile(cli, settings.preferences.agents ?? [], workerEnv);
      const before = file ? await agentProgram(file, workerEnv) : null;
      if (!file || !before?.updates) break;
      updatingAgents.add(cli);
      const tell = (update: ClaudeUpdate) => broadcast({ t: 'agentUpdate', cli, update });
      tell({ state: 'checking' });
      try {
        await updateAgent(file, workerEnv);
        const from = before.version ?? '';
        const version = (await agentProgram(await agentFile(cli, settings.preferences.agents ?? [], workerEnv) ?? file, workerEnv)).version ?? from;
        tell(version === from ? { state: 'upToDate', version } : { state: 'updated', from, version });
      } catch (error) {
        tell({ state: 'failed', text: error instanceof Error ? error.message : String(error) });
      } finally {
        updatingAgents.delete(cli);
      }
      break;
    }
    case 'updateClaude': {
      if (!claude || updating) break;
      updating = true;
      broadcast({ t: 'claudeUpdate', update: { state: 'checking' } });
      const from = installedClaude;
      try {
        await runUpdate(claude.path, buildClaudeEnvironment(process.env, config.passthrough));
        await checkClaudeVersion();
        broadcast({ t: 'claudeUpdate', update: installedClaude === from ? { state: 'upToDate', version: from } : { state: 'updated', from, version: installedClaude } });
      } catch (error) {
        broadcast({ t: 'claudeUpdate', update: { state: 'failed', text: error instanceof Error ? error.message : String(error) } });
      } finally {
        updating = false;
      }
      break;
    }
    case 'claudeLogin':
    case 'claudeLogout': {
      const action = message.t === 'claudeLogin' ? 'login' : 'logout';
      if (!canSign(MAIN_ACCOUNT, action)) break;
      broadcast({ t: 'claudeAccount', account: { ...(account ?? { loggedIn: false }), busy: action } });
      const { failed, superseded } = await runSigning(MAIN_ACCOUNT, action);
      if (superseded) break;
      await checkAccount({ failed });
      if (action === 'login' && !failed) resumeSignedIn(MAIN_ACCOUNT);
      break;
    }
    case 'addAccount': {
      if (!claude) break;
      const added = await accounts.add(message.name);
      await signAccount(added.id, 'login');
      break;
    }
    case 'renameAccount': {
      if (!accounts.has(message.id)) break;
      await accounts.rename(message.id, message.name);
      broadcastAccounts();
      break;
    }
    case 'accountColor': {
      await accounts.setColor(message.id, message.color);
      broadcastAccounts();
      break;
    }
    case 'addApiAccount': {
      const added = await accounts.add(message.name, message.api);
      accountKeys.set(added.id, [{ name: ACCOUNT_KEY, value: message.key }]);
      broadcastAccounts();
      break;
    }
    case 'updateApiAccount': {
      if (!accounts.apiOf(message.id)) break;
      await accounts.setApi(message.id, message.api);
      if (message.key) accountKeys.set(message.id, [{ name: ACCOUNT_KEY, value: message.key }]);
      broadcastAccounts();
      break;
    }
    case 'accountLogin': if (message.id && accounts.has(message.id)) await signAccount(message.id, 'login'); break;
    case 'confirmAccount': {
      const email = foundEmail(message.id);
      if (!accounts.has(message.id) || !email) break;
      await accounts.pin(message.id, email);
      resumeSignedIn(message.id);
      broadcastAccounts();
      break;
    }
    case 'removeAccount': {
      if (!message.id || !accounts.has(message.id)) break;
      await signAccount(message.id, 'logout');
      accountKeys.drop(message.id);
      await accounts.remove(message.id);
      accountStates.delete(message.id);
      sessions.accountRemoved(message.id);
      await applyPreferences({ hiddenServers: forgetHidden(settings.preferences.hiddenServers, { account: message.id }), toolUses: forgetUses(settings.preferences.toolUses, { runner: message.id }) });
      if (settings.preferences.defaultAccount === message.id) await applyPreferences({ defaultAccount: MAIN_ACCOUNT });
      if (settings.preferences.providerFallbackOrder.includes(accountRelay(message.id))) await applyPreferences({ providerFallbackOrder: settings.preferences.providerFallbackOrder.filter((each) => each !== accountRelay(message.id)) });
      if (settings.preferences.relaysOff?.includes(accountRelay(message.id))) await applyPreferences({ relaysOff: settings.preferences.relaysOff.filter((each) => each !== accountRelay(message.id)) });
      broadcastAccounts();
      break;
    }
    case 'sessionAccount': sessions.setAccount(message.sessionId, message.account); break;
    case 'restartOutdated': if (installedClaude) sessions.releaseOutdated(installedClaude); break;
    case 'restartApp': if (appUpdate?.state === 'ready') appPort?.postMessage({ t: 'restart' }); break;
    case 'checkApp': if (appUpdate?.state !== 'downloading' && appUpdate?.state !== 'ready') appPort?.postMessage({ t: 'check' }); break;
    case 'git': send({ t: 'git', sessionId: message.sessionId, state: await panel.state(message.sessionId) }); break;
    case 'gitFiles': send({ t: 'gitFiles', sessionId: message.sessionId, root: message.root, range: message.range, files: await panel.files(message.sessionId, message.root, message.range) }); break;
    case 'gitAct':
      send({ t: 'gitDone', id: message.id, outcome: await panel.act(message.sessionId, message.action) });
      if (message.action.kind !== 'suggest') gitStale(message.sessionId);
      break;
    case 'pr': send(await prMessage(message.sessionId, message.url, message.known === true)); break;
    case 'prFiles': {
      const link = infoOf(message.sessionId)?.pullRequests?.find((each) => each.url === message.url);
      try {
        send({ t: 'prFiles', sessionId: message.sessionId, url: message.url, files: link ? await github.files(link) : [] });
      } catch (error) {
        send({ t: 'prFiles', sessionId: message.sessionId, url: message.url, files: [], error: error instanceof Error ? error.message : String(error) });
      }
      break;
    }
    case 'prAct':
      try {
        await pilotsOn.act(message.sessionId, message.url, message.action);
        send({ t: 'gitDone', id: message.id, outcome: { ok: true } });
        if (message.action.kind === 'mode' && message.action.mode === 'auto') autopilot.sweep(message.sessionId).catch((error: unknown) => log('autopilot', error));
      } catch (error) {
        send({ t: 'gitDone', id: message.id, outcome: { ok: false, why: error instanceof Error ? error.message : String(error) } });
        showPilot(message.sessionId, message.url);
      }
      break;
    case 'changes': send({ t: 'changes', sessionId: message.sessionId, changes: await sessions.changes(message.sessionId) }); break;
    case 'fork': await sessions.fork(message.sessionId, message.before, fromDevice); break;
    case 'previewRewind': send({ t: 'rewindPreview', sessionId: message.sessionId, before: message.before, ...await sessions.previewRewind(message.sessionId, message.before) }); break;
    case 'rewind': await sessions.rewind(message.sessionId, message.before, message.files); break;
    case 'undoRewind': await sessions.undoRewind(message.sessionId); break;
    case 'retry': await sessions.retry(message.sessionId, message.model); break;
    case 'showVersion': await sessions.showVersion(message.sessionId, message.version); break;
    case 'listFolder': send({ t: 'folder', sessionId: message.sessionId, folder: message.folder, entries: await listFolder(filesRoot(message.sessionId), message.folder, closed) }); break;
    case 'revealFile': revealFile(filesRoot(message.sessionId), message.path, closed); break;
    // the session's own folder, as the server knows it, never one from the page
    case 'openIn': {
      const folder = sessions.folderOf(message.sessionId);
      if (!folder) throw new Error(st.terminal.noFolder);
      if (message.target === 'folder') openFolder(folder);
      else await openInEditor(folder, message.target);
      break;
    }
    case 'findPaths': {
      const root = mentionRoot(message);
      send({ t: 'paths', id: message.id, query: message.query, paths: root ? await findPaths(root, message.query, closed) : [] });
      break;
    }
    case 'readFile': send({ t: 'file', sessionId: message.sessionId, file: await readSessionFile(filesRoot(message.sessionId), message.path, closed), outcome: 'read' }); break;
    case 'writeFile': {
      const { saved, file } = await writeSessionFile(filesRoot(message.sessionId), message.path, message.text, message.version, closed);
      send({ t: 'file', sessionId: message.sessionId, file, outcome: saved ? 'saved' : 'conflict' });
      break;
    }
    case 'fileAction': {
      const root = filesRoot(message.sessionId);
      const { action } = message;
      for (const folder of await changeFiles(root, action, undefined, closed)) send({ t: 'folder', sessionId: message.sessionId, folder, entries: await listFolder(root, folder, closed) });
      // the page opens a new file at once: it is read here, once made (a read of its own could arrive first)
      if (action.kind === 'newFile') send({ t: 'file', sessionId: message.sessionId, file: await readSessionFile(root, action.folder ? `${action.folder}/${action.name}` : action.name, closed), outcome: 'read' });
      break;
    }
    case 'saveAgent':
      if (await agents.save(message.agent)) broadcast(agentsMessage());
      break;
    case 'removeAgent':
      await agents.remove(message.id);
      broadcast(agentsMessage());
      break;
    case 'resetAgent':
      await agents.reset(message.id);
      broadcast(agentsMessage());
      break;
    case 'remoteControl': await sessions.remoteControl(message.sessionId, message.enabled); break;
    case 'shell': await sessions.shell(message.sessionId, message.command); break;
    case 'stopShell': sessions.stopShell(message.sessionId, message.shellId); break;
    case 'stopTask': await sessions.stopTask(message.sessionId, message.taskId); break;
    case 'stopWorker': workers.stop(message.sessionId, message.workerId); break;
    case 'inspect': send({ t: 'inspection', sessionId: message.sessionId, inspection: await sessions.inspect(message.sessionId, message.view) }); break;
    case 'mcpAction':
      try {
        const signIn = await sessions.mcpAction(message.sessionId, message.server, message.action);
        if (signIn) openWebPage(signIn);
      } finally {
        // the list again, the action done or refused (its error then shows as a toast)
        send({ t: 'inspection', sessionId: message.sessionId, inspection: await sessions.inspect(message.sessionId, 'mcp') });
      }
      break;
    case 'notes': send(await notesMessage()); break;
    case 'readNote': send({ t: 'note', note: await readNote(settings.preferences.journalFolder, message.name), outcome: 'read' }); break;
    case 'writeNote': {
      const { saved, note } = await changeNotes(() => writeNote(settings.preferences.journalFolder, message.name, message.text, message.version));
      send({ t: 'note', note, outcome: saved ? 'saved' : 'conflict' });
      send(await notesMessage());
      break;
    }
    case 'renameNote':
    case 'deleteNote': {
      const folder = settings.preferences.journalFolder;
      await changeNotes(() => (message.t === 'renameNote' ? renameNote(folder, message.name, message.newName) : deleteNote(folder, message.name)));
      // a starred note keeps its star under its new name, and loses it once deleted
      const favorites = settings.preferences.favoriteNotes;
      if (favorites.includes(message.name)) {
        await settings.update({ favoriteNotes: favorites.flatMap((name) => (name !== message.name ? [name] : message.t === 'renameNote' ? [message.newName] : [])) });
        broadcast(preferencesMessage());
      }
      send(await notesMessage());
      break;
    }
    case 'searchNotes': send({ t: 'noteMatches', query: message.query, matches: await searchNotes(settings.preferences.journalFolder, message.query) }); break;
    case 'createMod': {
      const { mod, sessionId } = await makeMod(message.text, message.background === true);
      send({ t: 'modCreated', id: mod.id, sessionId });
      break;
    }
    case 'installMod': installMod(message.entry, message.another === true); break;
    case 'updateMod': mods.update(message.id, settings.preferences.language ?? 'fr'); break;
    case 'deleteMod': await mods.remove(message.id); connections.takeFromMod(message.id); break;
    case 'modSeen': await mods.markSeen(message.id); break;
    case 'configureMod': await mods.configure(message.id, message.settings); break;
    case 'connectMod': {
      const mod = mods.list().find((each) => each.id === message.id), tool = mod && toolOfMod(mod);
      if (!('connection' in message)) { connections.takeFromMod(message.id); mods.connect(message.id, message.env); }
      else if (tool) connections.giveMod(message.id, tool, message.connection);
      mods.announce();
      break;
    }
    case 'disconnectMod': connections.takeFromMod(message.id); mods.disconnect(message.id); mods.announce(); break;
    // not waited for: a slow service never holds the page's other messages
    case 'modCall':
      void callService(mods.list().find((mod) => mod.id === message.id), message.operation, message.args, modServices)
        .then((answer) => send({ t: 'modAnswer', call: message.call, answer }));
      break;
    case 'modEnv':
      send({ t: 'modEnv', id: message.id, env: mods.envOf(message.id) });
      vault?.touchOwner({ kind: 'mod', id: message.id }, mods.list().find((mod) => mod.id === message.id)?.name ?? message.id);
      break;
    case 'modStoreGet': send({ t: 'modStore', id: message.id, name: message.name, value: await mods.stored(message.id, message.name) }); break;
    case 'modStoreSet': if (mods.store(message.id, message.name, message.value)) broadcast({ t: 'modStore', id: message.id, name: message.name, value: message.value }); break;
    case 'automatonLog': send({ t: 'automatonLog', runId: message.runId, ...await automata.thread(message.runId) }); break;
    case 'saveTrigger': {
      const saved = await triggers.save(message.id, message.trigger);
      if ('error' in saved) send({ t: 'triggerError', error: saved.error });
      break;
    }
    case 'saveTeam': {
      const saved = await teams.save(message.id, message.team);
      if ('error' in saved) send({ t: 'teamError', error: saved.error });
      break;
    }
    case 'deleteTeam': await restTeamSessions(await teams.remove(message.id)); await triggers.pauseLaunchesOf(message.id); break;
    case 'launchTeam': {
      const run = await teams.launch(message.id, message.task, message.account);
      if ('error' in run && typeof run.error === 'string' && !('teamId' in run)) send({ t: 'teamError', error: run.error });
      break;
    }
    case 'teamSay': await teams.userSays(message.runId, message.text, { images: message.images, files: message.files }); break;
    case 'approveTeamMember': await (message.go === false ? teams.decline(message.runId, message.memberId, message.words) : teams.approve(message.runId, message.memberId, message.words)); break;
    case 'sendBackTeamMember': await teams.sendBack(message.runId, message.memberId, message.note); break;
    case 'stopTeamRun': await restTeamSessions(await teams.end(message.runId)); break;
    case 'haltTeamRun': await teams.halt(message.runId); break;
    case 'continueTeamRun': await teams.continue(message.runId); break;
    case 'forgetTeamRun':
      await forgetTeamSessions(await teams.forget(message.runId));
      teamKeys.delete(message.runId);
      await dropClosedFromSections();
      break;
    case 'renameTeamRun': await teams.rename(message.runId, message.name); break;
    case 'tagTeamRun': await teams.setTags(message.runId, message.tags, true); break;
    case 'teamSecrets': {
      const ids = teams.sessionsOfRun(message.runId);
      if (!ids.length) break;
      teamKeys.set(message.runId, [...(teamKeys.get(message.runId) ?? []).filter((kept) => !message.entries.some((entry) => entry.name === kept.name)), ...message.entries]);
      for (const id of ids) sessions.giveSecrets(id, undefined, message.entries);
      break;
    }
    case 'teamAccount':
      if (accounts.has(message.account)) for (const id of await teams.setAccount(message.runId, message.account)) sessions.setAccount(id, message.account);
      break;
    case 'reopenTeamRun': {
      const reopened = await teams.reopen(message.runId);
      if ('error' in reopened) send({ t: 'toast', kind: 'error', text: reopened.error });
      break;
    }
    case 'relaunchTeamMember': await teams.relaunch(message.runId, message.memberId); break;
    case 'deleteTrigger':
      await triggers.remove(message.id);
      triggerKeys.drop(message.id);
      break;
    case 'restoreTrigger': {
      const restored = await triggers.restore(message.id, message.at);
      if ('error' in restored) send({ t: 'triggerError', error: restored.error });
      break;
    }
    case 'triggerKeys':
      if (!triggers.list().some((trigger) => trigger.id === message.id)) break;
      triggerKeys.paste(message.id, message.entries);
      broadcast(triggersMessage());
      break;
    case 'linkTriggerKeys': {
      const trigger = triggers.get(message.id);
      if (!trigger) break;
      triggerKeys.link(trigger, message.keys);
      broadcast(triggersMessage());
      break;
    }
    case 'saveMessenger': messengers.save(message.id, message.messenger); break;
    case 'deleteMessenger': messengers.remove(message.id); break;
    case 'testMessenger': await messengers.test(message.id); break;
    case 'relinkMessenger': messengers.relink(message.id); break;
    case 'saveKey': {
      if (!vault) break;
      const folder = message.scope.kind === 'project' ? resolveAllowedDirectory(message.scope.path, config.roots) : null;
      if (message.scope.kind === 'project' && !folder) break;
      vault.set(message.name, folder ? { kind: 'project', path: projectOf(folder) } : { kind: 'all' }, message.value);
      break;
    }
    case 'replaceKey': vault?.replace(message.id, message.value); break;
    case 'deleteKey': vault?.remove(message.id); break;
    case 'forgetTriggerKey':
      triggerKeys.drop(message.id, message.name);
      broadcast(triggersMessage());
      break;
    case 'runTrigger': await triggers.fire(message.id, message.test ? 'test' : 'manual', message.body ?? null); break;
    case 'cancelTriggerRun': await triggers.cancel(message.id); break;
    case 'agentRoles': {
      const folder = resolveAllowedDirectory(message.cwd, config.roots);
      send({ t: 'agentRoles', cwd: message.cwd, roles: folder ? await rolesFor(folder) : [] });
      break;
    }
    case 'externalMcp':
      if (message.enabled) externalKey.renew();
      else externalKey.disable();
      broadcast(triggersMessage());
      break;
    case 'search': send({ t: 'searchResults', id: message.id, query: message.query, hits: sessions.search(message.query) }); break;
    case 'costs': {
      // the first reading of the transcripts is long: what is known goes out at once, the finished report follows
      if (usage.needsScan(message.fresh === true)) {
        const known = usage.current();
        if (known) send({ t: 'costs', report: { ...known, scanning: true, agents: agentUsage.all() } });
      }
      send({ t: 'costs', report: { ...await usage.report(message.fresh === true), agents: agentUsage.all() } });
      break;
    }
    case 'terminalOpen': {
      // the answer goes to the page that asked, with the reason when there is none
      try {
        const folder = sessions.folderOf(message.sessionId);
        if (!folder) throw new Error(st.terminal.noFolder);
        send({ t: 'terminalOpened', requestId: message.requestId, terminalId: terminals.open(message.sessionId, folder, message.cols, message.rows).id });
      } catch (error) {
        send({ t: 'terminalOpened', requestId: message.requestId, error: error instanceof Error ? error.message : String(error) });
      }
      break;
    }
    case 'terminalAttach': terminals.attach(message.terminalId, terminalListener); break;
    case 'terminalDetach': terminals.detach(message.terminalId, terminalListener); break;
    case 'terminalInput': terminals.input(message.terminalId, message.data); break;
    case 'terminalResize': terminals.resize(message.terminalId, message.cols, message.rows); break;
    case 'terminalClose': terminals.close(message.terminalId); break;
    case 'openTerminal': {
      const folder = (message.sessionId && sessions.folderOf(message.sessionId)) || defaultFolder(config.roots, settings.preferences.defaultFolder) || os.homedir();
      await openTerminal(folder, settings.preferences.terminal);
      break;
    }
    case 'deviceOffer':
      if (!accessAddress(message.via)) throw new Error(st.devices.noAccess);
      if (!devices.createOffer(message.via, message.kind)) throw new Error(st.devices.full(MAX_DEVICES));
      pairingChanged();
      break;
    case 'deviceOfferCancel':
      devices.cancelOffer();
      pairingChanged();
      break;
    case 'accessRetry':
      // tried again now rather than at the next round: its serve too, whatever it answered last
      tailscale.serve = null;
      tailscale.taken = false;
      serveAgainTimes = [];
      await applyPhoneAccess();
      break;
    case 'deviceDecide': {
      const name = devices.decide(message.requestId, message.allow);
      if (name && !message.allow) console.log(`  ·  ${st.devices.refused(name)}`);
      pairingChanged();
      break;
    }
    case 'deviceRename': if (devices.rename(message.id, message.name)) broadcast(devicesMessage()); break;
    case 'deviceRevoke': unlinkDevice(message.id); break;
    // not awaited: the machine's user takes their time, and the page follows with `machines`
    case 'machineLink': machineRelays.link(message.address).catch((error: unknown) => log('cannot link a machine', error)); break;
    case 'machineLinkCancel': machineRelays.cancel(); break;
    case 'machineRename': machineRelays.rename(message.id, message.name); break;
    case 'machineRemove': machineRelays.remove(message.id); break;
    case 'machineRetry': machineRelays.retry(message.id); break;
    case 'deviceRevokeAll': {
      const gone = devices.revokeAll();
      disconnectDevices(gone.map((each) => each.id));
      if (gone.length) deviceNews(st.devices.revokedAll(gone.length));
      broadcast(devicesMessage());
      break;
    }
  }
}

/** One device unlinked, from Settings > Devices or by the linked computer itself: its sockets closed at once. */
function unlinkDevice(id: string) {
  const gone = devices.revoke(id);
  if (!gone) return;
  disconnectDevices([gone.id]);
  deviceNews(st.devices.revoked(gone.name));
  broadcast(devicesMessage());
}

server.once('error', (error: NodeJS.ErrnoException) => {
  if (error.code === 'EADDRINUSE') console.error(st.console.portTaken(config.port));
  else console.error(st.console.cannotStart, error.message);
  process.exit(1);
});

// a port taken there only leaves the webhooks without their tunnel's door: Open Space runs on
hooksServer.on('error', (error) => log(`webhooks port ${config.hooksPort}`, error));
// and one taken there only leaves the mods' windows empty
modsServer.on('error', (error) => log(`mods port ${config.modsPort}`, error));

/**
 * Opens or closes the phone's https address to match the setting and Tailscale (which can stop, sign out or come back);
 * a `tailscale serve` that failed is tried again each round (HTTPS certificates turned on meanwhile).
 */
function applyPhoneAccess(): Promise<void> {
  phoneChange = phoneChange.then(async () => {
    const enabled = settings.preferences.phoneAccess;
    const cli = enabled ? findTailscale() : null;
    const read = cli ? await readTailscale(cli) : { name: null, owner: null };
    const wanted = read.name;
    phoneOwner = read.owner;
    const before = JSON.stringify(tailscale);
    tailscale.installed = !!cli;
    tailscale.name = wanted;
    if (phoneName && wanted !== phoneName) {
      const previous = phoneName;
      forgetPhone(policy, phoneName);
      disconnectDevices(devices.list().map((device) => device.id));
      phoneName = null;
      tailscale.taken = false;
      serveAgainTimes = [];
      const stopper = findTailscale();
      // only what is still ours: another program may hold 443 now
      if (stopper) {
        await stopServing(stopper, previous, config.port, config.modsPort)
          .then((left) => { if (left.length) log(`tailscale serve: https ports ${left.join(', ')} are not Atrium's, left as they are`); })
          .catch((error: unknown) => log('cannot stop tailscale serve', error));
      }
    }
    if (!wanted) tailscale.serve = null;
    tailscale.checked = enabled;
    // served already: still by us? a `tailscale serve reset`, or another program on 443, takes the address away without a word
    if (cli && wanted && wanted === phoneName) {
      const served = await bridgeServed(cli, wanted, config.port);
      if (served) {
        // ours again (the other program let go, or the user took it back)
        tailscale.taken = false;
        serveAgainTimes = [];
      } else if (served === false && !tailscale.taken) {
        const again = serveAgain(serveAgainTimes, Date.now());
        serveAgainTimes = again.times;
        if (again.serve) {
          log(`tailscale serve no longer hands https://${wanted} to Atrium: served again`);
          forgetPhone(policy, wanted);
          phoneName = null;
        } else {
          log(`tailscale serve: https://${wanted} keeps being taken by another program: not served again until it lets go or Retry`);
          tailscale.taken = true;
        }
      }
    }
    if (cli && wanted && wanted !== phoneName) {
      try {
        await serveBridge(cli, config.port);
        await serveMods(cli, config.modsPort).catch((error: unknown) => log('cannot serve the mods to the phone', error));
        allowPhone(policy, wanted);
        phoneName = wanted;
        tailscale.serve = { name: wanted, ok: true };
      } catch (error) {
        log('cannot start tailscale serve', error);
        tailscale.serve = { name: wanted, error: error instanceof Error ? error.message : String(error) };
      }
    }
    if (JSON.stringify(tailscale) !== before) broadcast(devicesMessage(), 'master');
    accessChanged(accessStates().tailscale);
  });
  return phoneChange;
}
/** Looks at Tailscale again and again: every few seconds while the access is on but does not work, so it comes back by itself. */
function watchPhoneAccess() {
  const waiting = settings.preferences.phoneAccess && accessStates().tailscale.state !== 'ready';
  setTimeout(() => {
    const round = settings.preferences.phoneAccess || phoneName ? applyPhoneAccess() : Promise.resolve();
    round.catch((error: unknown) => log('phone access', error)).finally(watchPhoneAccess);
  }, waiting ? ACCESS_RETRY_MS : ACCESS_CHECK_MS).unref();
}
watchPhoneAccess();

tagRuleRunner?.all();
server.listen(config.port, HOST, () => {
  applyPhoneAccess().catch((error: unknown) => log('phone access', error));
  hooksServer.listen(config.hooksPort, HOST, () => {
    hooksPort = config.hooksPort;
    broadcast(triggersMessage());
  });
  modsServer.listen(config.modsPort, HOST);
  const address = `http://${HOST}:${DEV ? DEV_PORT : config.port}`;
  const pairLink = `${address}/pair?secret=${secret}`;
  console.log('');
  console.log('  Atrium');
  console.log(`  ->  ${address}${DEV ? st.console.devBridge : st.console.bookmark}`);
  console.log(st.console.pair(pairLink));
  console.log(st.console.folders(config.roots.join(path.delimiter)));
  console.log(st.console.data(config.dataDir));
  console.log(claude ? `  Claude Code ${installedClaude} (${claude.path})` : agentsReady().length ? st.console.claudeMissingAgents(agentsReady().map((cli) => agentLabel(cli)).join(', ')) : st.console.claudeMissing);
  console.log(st.console.stopHint);
  console.log('');
  hostTold();
  appPort?.postMessage({ t: 'ready', link: pairLink });
  // read the transcripts now, so that the first opening of the usage view is quick
  usage.report().catch((error: unknown) => log('usage', error));
  if (process.argv.includes('--open') && !DEV) {
    // open tabs reconnect on their own: a new one only when none came back
    setTimeout(() => {
      if (clients.size > 0 || stopping) return;
      openPage(pairLink);
    }, OPEN_IF_ALONE_AFTER_MS).unref();
  }
});

/**
 * Opens the page: with Arc installed, in its front window, reusing Open Space's tab (scripts/open-in-arc.applescript;
 * macOS asks once to let the server control Arc); otherwise, or if that fails, in the default browser.
 */
function openPage(link: string) {
  const inBrowser = () => {
    const opener = process.platform === 'darwin' ? 'open' : process.platform === 'win32' ? 'explorer' : 'xdg-open';
    execFile(opener, [link], () => {});
  };
  if (process.platform !== 'darwin' || !existsSync(ARC)) { inBrowser(); return; }
  execFile('/usr/bin/osascript', [path.join(ROOT, 'scripts', 'open-in-arc.applescript'), link, `http://127.0.0.1:${config.port}`], (error) => { if (error) inBrowser(); });
}

const PICK_APP = 'POSIX path of (choose file of type {"com.apple.application-bundle"})';

/** The buttons of the simulator's app; an app to install comes from the page's drop, or from a window of macOS on this computer. */
async function onSimulatorApp(sessionId: string, action: SimulatorAppAction) {
  if (action.kind === 'install') {
    const app = await droppedApps.path(action.upload);
    if (!app) throw new Error('this is no app for a phone');
    try { await simulatorApps.install(sessionId, app); } finally { await droppedApps.drop(action.upload); }
    return;
  }
  if (action.kind === 'pick') {
    const picked = await run('/usr/bin/osascript', ['-e', PICK_APP], { timeout: 10 * 60_000 });
    const app = picked.stdout.toString().trim();
    if (picked.code === 0 && app) await simulatorApps.install(sessionId, app);
    return;
  }
  await simulatorApps.act(sessionId, action);
}

async function shutdown() {
  if (stopping) return;
  stopping = true;
  const deadline = setTimeout(() => process.exit(1), 10_000);
  deadline.unref();
  absences.save();
  terminals.shutdown();
  const windowsBack = computers.shutdown();
  browsers.shutdown();
  simulatorApps.shutdown();
  droppedApps.shutdown();
  simulators.shutdown();
  dictation.stop();
  automata.stop();
  triggers.stop();
  messengers.stop();
  messengerAgent?.stop();
  mods.stop();
  tools.stop();
  connections.stop();
  // the scripts and what they started go before Atrium does
  await scripts.stopAll();
  // what still waits for a place is kept in its session's queue, and its pipeline agent shows as interrupted, to relaunch
  const waiting = wakes.sessions();
  for (const id of waiting) { sessions.holdQueue(id); wakes.flush(id); }
  await teams.cutOff(waiting);
  await sessions.shutdown();
  await windowsBack;
  process.exit(0);
}
for (const signal of ['SIGINT', 'SIGTERM', 'SIGHUP'] as const) process.on(signal, () => { void shutdown(); });
// Windows has no signals: the app asks through its port
appPort?.on('message', ({ data }) => { if (data.t === 'shutdown') void shutdown(); });
