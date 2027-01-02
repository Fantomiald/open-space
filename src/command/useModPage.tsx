import { parseTicket } from '../../shared/tickets.ts';
import { createPortal } from 'react-dom';
import { useCallback, useEffect, useRef, useState } from 'react';
import { MAX_TEAM_TASK } from '../../shared/teams.ts';
import { isModCallName, isModStoreName, MAX_MOD_CALL, MAX_SESSION_DRAFT, type ModAnswer, modPageUrl, type ModInfo } from '../../shared/mods.ts';
import type { ClientMessage, SessionState } from '../../shared/protocol.ts';
import { t } from '../i18n/index.ts';
import { awaitModEnv, costsForMods, filesToAsk, isModData, MOD_TOKENS, onModStore, pipelineForMods, quotaForMods, sessionsForMods, type ModData } from '../state/mods.ts';
import { awaitModAnswer, connectionOf } from '../state/mod-services.ts';
import { ModFilesChoice } from './ModFiles.tsx';
import { canNow, useCan } from './useCan.ts';
import { useSessions, type CommandPostState } from '../state/sessions.ts';
import { Modal } from './Modal.tsx';

/** what a mod watching the costs gets again, at most this often */
const COSTS_EVERY_MS = 60_000;
/** the refresh button turns at least this long, so a quick refresh is still seen, and at most this long */
const REFRESH_SHOWN_MS = 600;
const REFRESH_CAP_MS = 10_000;
/** a refresh that runs a trigger turns while its run works, at most this long */
const RUN_CAP_MS = 30 * 60_000;
/** a run still at it: the page loads again once it leaves these */
const RUN_BUSY: readonly SessionState[] = ['starting', 'work', 'perm'];

/** What Snowkite tells the page of the mod `id` asking for `name`. */
function dataFor(name: ModData, s: CommandPostState, id: string) {
  const mod = s.mods?.find((each) => each.id === id);
  switch (name) {
    case 'sessions': return sessionsForMods(Object.values(s.sessions));
    case 'quota': return quotaForMods(s.quota);
    case 'costs': return costsForMods(s.costs, Date.now());
    case 'pipeline': return pipelineForMods(s.teams, mod?.pipeline ?? null);
    // `at`: a key given again or another account is a new connection, though nothing else tells it apart
    case 'connection': return mod ? { ...connectionOf(mod, canNow('modCall')), at: `${s.modConnections} ${mod.uses ?? ''}` } : null;
  }
}
/** What of the state each answer comes from: told again when one of these changes. */
const PICKS: Record<ModData, (s: CommandPostState) => unknown[]> = {
  sessions: (s) => [s.sessions], quota: (s) => [s.quota], costs: (s) => [s.costs], pipeline: (s) => [s.teams],
  connection: (s) => [s.mods, s.scope, s.modConnections],
};
const changed = (name: ModData, s: CommandPostState, before: CommandPostState) => { const then = PICKS[name](before); return PICKS[name](s).some((value, index) => value !== then[index]); };

/** The design tokens of Snowkite's page as they are now: the user's window style, for the mod to dress in. */
function currentTheme() {
  const style = getComputedStyle(document.documentElement);
  const s = useSessions.getState();
  return {
    vars: Object.fromEntries(MOD_TOKENS.map((name) => [name, style.getPropertyValue(name).trim()]).filter(([, value]) => value)),
    style: document.documentElement.dataset.windowStyle ?? 'classic',
    language: s.preferences.language ?? 'fr',
    reducedMotion: s.preferences.reduceMotion || matchMedia('(prefers-reduced-motion: reduce)').matches,
  };
}

/**
 * A mod's page wherever it is shown (its window, a dashboard's tile): the sandboxed frame (an origin of its own, see
 * server/src/web/http/), the look of the user's windows and the data the page asks for (the kit's OpenSpace.watch), its
 * refresh (the button, and the pace of its settings while `paced`), and the trigger it asks to start. The button runs
 * the mod's refresh trigger when its settings name one: it turns while the run works, then the page loads again.
 */
export function useModPage(mod: ModInfo, paced: boolean, inBanner = false) {
  const words = t.mods;
  // on a linked phone, what a mod's page asks of the server that a phone may not have (its variables, its store) stays unanswered, without a word
  const send = useSessions((s) => s.send);
  const quietSend = useCallback((message: ClientMessage) => canNow(message.t) && send(message), [send]);
  const frame = useRef<HTMLIFrameElement>(null);
  const [loads, setLoads] = useState(0);
  // the height its page, or the question shown in its place, says its content needs
  const [fit, setFit] = useState<number | null>(null);
  // its files: what the user is asked in place of the page, which loads again once what it may open changes
  // never asked in the banner nor its previews, too small to read the paths one agrees to: the mod's settings offer it there
  const answers = useCan('allowModFiles') && !inBanner;
  const asksFiles = answers && !mod.draft && filesToAsk(mod).length > 0;
  const access = JSON.stringify(mod.fileStates);
  // the trigger or the pipeline its page asked to start, until the user says yes or no
  const [asked, setAsked] = useState<{ kind: 'trigger' | 'pipeline'; id: string; name: string; task: string } | null>(null);
  // set while the page refreshes itself (the kit's OpenSpace.onRefresh): a refresh tells it rather than loading it again
  const pageRefresh = useRef<{ run: () => void; replies: boolean } | null>(null);
  const refresh = () => (pageRefresh.current ? pageRefresh.current.run() : setLoads((count) => count + 1));
  // the refresh asked by the button, until the page loaded again or said it refreshed itself
  const [refreshing, setRefreshing] = useState(false);
  const refreshed = useRef<() => void>(() => {});
  const refreshTrigger = useSessions((s) => s.triggers.triggers.find((each) => each.id === mod.refreshTrigger) ?? null);
  // stops following the run the button started, when it is shown no more
  const stopRun = useRef<(() => void) | null>(null);
  useEffect(() => () => stopRun.current?.(), []);
  const runThenReload = (id: string) => {
    const since = Date.now();
    setRefreshing(true);
    let runId: string | null = null;
    const end = () => {
      stop();
      clearTimeout(cap);
      stopRun.current = null;
      setRefreshing(false);
      refresh();
    };
    // the firing asked for, then the session it started, until that session no longer works
    const follow = (s: CommandPostState) => {
      const run = runId ? s.triggers.runs.find((each) => each.id === runId) : s.triggers.runs.find((each) => each.triggerId === id && each.source === 'manual' && each.at >= since - 1000);
      if (!run) return;
      runId = run.id;
      if (run.outcome === 'queued' || run.outcome === 'script') return;
      if (run.outcome !== 'started' || !run.sessionId) return end();
      const state = s.sessions[run.sessionId]?.state;
      if (state && !RUN_BUSY.includes(state)) end();
    };
    const stop = useSessions.subscribe(follow);
    const cap = setTimeout(end, RUN_CAP_MS);
    stopRun.current = () => { stop(); clearTimeout(cap); };
    useSessions.getState().runTrigger(id);
  };
  const refreshNow = () => {
    if (refreshing) return;
    if (refreshTrigger) return runThenReload(refreshTrigger.id);
    const since = Date.now();
    setRefreshing(true);
    let done = false;
    const finish = () => {
      if (done) return;
      done = true;
      clearTimeout(cap);
      refreshed.current = () => {};
      setTimeout(() => setRefreshing(false), Math.max(0, REFRESH_SHOWN_MS - (Date.now() - since)));
    };
    const cap = setTimeout(finish, REFRESH_CAP_MS);
    refreshed.current = finish;
    const replies = pageRefresh.current?.replies ?? true;
    refresh();
    // a page refreshing itself without saying when it is done, or not shown while its files are asked for: the button turns a moment
    if (!replies || asksFiles) finish();
  };

  // the pace set in its settings, while it is shown
  // biome-ignore lint/correctness/useExhaustiveDependencies: refresh reads refs and setters only
  useEffect(() => {
    if (!mod.refresh || mod.draft || !paced) return;
    const timer = setInterval(() => { if (!document.hidden) refresh(); }, mod.refresh * 1000);
    return () => clearInterval(timer);
  }, [mod.refresh, mod.draft, paced]);

  // its data changed while it was not shown: now it is seen
  useEffect(() => { if (mod.unread || (!mod.opened && !mod.draft)) quietSend({ t: 'modSeen', id: mod.id }); }, [mod.unread, mod.opened, mod.draft, mod.id, quietSend]);

  // what the page asks for, told again whenever it changes, until the page stops asking or it is no longer shown
  useEffect(() => {
    const watched = new Map<ModData, () => void>();
    // to the mod's own origin only: its variables never reach a page it navigated to
    const post = (message: object) => frame.current?.contentWindow?.postMessage(message, new URL(modPageUrl(mod.url, location)).origin);
    const tellTheme = () => post({ openSpace: 'theme', ...currentTheme() });
    const tell = (name: ModData) => post({ openSpace: 'data', name, value: dataFor(name, useSessions.getState(), mod.id) });
    const envWaits = new Set<() => void>();
    const callWaits = new Set<() => void>();
    pageRefresh.current = null;
    let costsAsked = 0;
    const askCosts = () => { if (Date.now() - costsAsked > COSTS_EVERY_MS) { costsAsked = Date.now(); useSessions.getState().loadCosts(); } };
    const onMessage = (event: MessageEvent) => {
      if (!frame.current || event.source !== frame.current.contentWindow) return;
      const message = event.data as { openSpace?: unknown; name?: unknown } | null;
      switch (message?.openSpace) {
        case 'ready': tellTheme(); break;
        case 'escape': break;
        case 'run-trigger': {
          // only the trigger its mod.json names, and only once the user confirmed
          const trigger = useSessions.getState().triggers.triggers.find((each) => each.id === mod.trigger && each.enabled);
          if (trigger) setAsked({ kind: 'trigger', id: trigger.id, name: trigger.name, task: '' });
          break;
        }
        case 'launch-pipeline': {
          // only the pipeline its mod.json names, on a task the user reads before saying yes
          const { task } = message as { task?: unknown };
          const team = useSessions.getState().teams.teams.find((each) => each.id === mod.pipeline);
          if (team && canNow('launchTeam') && typeof task === 'string' && task.trim()) setAsked({ kind: 'pipeline', id: team.id, name: team.name, task: task.trim().slice(0, MAX_TEAM_TASK) });
          break;
        }
        case 'draft-session': {
          // only written in the launcher's field: the user reads it, picks the folder and sends it, or not
          const { text, ticket: said, folder } = message as { text?: unknown; ticket?: unknown; folder?: unknown };
          const ticket = parseTicket(said);
          if (canNow('create') && typeof text === 'string' && text.trim()) useSessions.getState().openNewSession({ command: text.trim().slice(0, MAX_SESSION_DRAFT), ...(ticket ? { ticket } : {}), ...(typeof folder === 'string' && folder ? { folder } : {}) });
          break;
        }
        case 'open-session': {
          const { id } = message as { id?: unknown };
          const { sessions, view, setView, show } = useSessions.getState();
          if (typeof id !== 'string' || !Object.hasOwn(sessions, id)) break;
          if (view !== 'focus') setView('focus');
          show(id);
          break;
        }
        case 'connect': if (mod.connection && canNow('connectMod')) useSessions.getState().openModConnect(mod.id); break;
        case 'call': {
          const { call, operation, args } = message as { call?: unknown; operation?: unknown; args?: unknown };
          if (!isModCallName(call)) break;
          const reply = (answer: ModAnswer) => post({ openSpace: 'answer', call, answer });
          const refuse = (reason: 'disconnected' | 'failed') => reply({ ok: false, reason, message: words.callRefused });
          if (!isModCallName(operation) || JSON.stringify(args ?? {}).length > MAX_MOD_CALL) { refuse('failed'); break; }
          const id = crypto.randomUUID();
          const stop = awaitModAnswer(id, (answer) => { callWaits.delete(stop); reply(answer); });
          callWaits.add(stop);
          if (!quietSend({ t: 'modCall', id: mod.id, call: id, operation, args: { ...(args as Record<string, unknown> | undefined) } })) { stop(); callWaits.delete(stop); refuse('disconnected'); }
          break;
        }
        case 'env': {
          const stop = awaitModEnv(mod.id, (env) => { envWaits.delete(stop); post({ openSpace: 'env', env }); });
          envWaits.add(stop);
          quietSend({ t: 'modEnv', id: mod.id });
          break;
        }
        case 'store-get': if (isModStoreName(message.name)) quietSend({ t: 'modStoreGet', id: mod.id, name: message.name }); break;
        case 'store-set': {
          const value = (message as { value?: unknown }).value;
          if (isModStoreName(message.name) && value !== undefined) quietSend({ t: 'modStoreSet', id: mod.id, name: message.name, value });
          break;
        }
        case 'refreshable': {
          const { on, replies } = message as { on?: unknown; replies?: unknown };
          pageRefresh.current = on === true ? { run: () => post({ openSpace: 'refresh' }), replies: replies === true } : null;
          break;
        }
        case 'refreshed': refreshed.current(); break;
        case 'size': { const height = (message as { height?: unknown }).height; if (typeof height === 'number' && Number.isFinite(height)) setFit(Math.round(height)); break; }
        case 'watch': {
          const name = message.name;
          if (!isModData(name) || watched.has(name)) return;
          if (name === 'costs') askCosts();
          watched.set(name, useSessions.subscribe((s, before) => { if (changed(name, s, before)) tell(name); }));
          tell(name);
          break;
        }
        case 'unwatch': {
          const name = message.name;
          if (isModData(name)) { watched.get(name)?.(); watched.delete(name); }
          break;
        }
      }
    };
    window.addEventListener('message', onMessage);
    const stopStore = onModStore(mod.id, (name, value) => post({ openSpace: 'store', name, value }));
    const restyle = useSessions.subscribe((s, before) => {
      const now = s.preferences, then = before.preferences;
      if (now.windowStyle !== then.windowStyle || now.customStyleId !== then.customStyleId || now.customStyles !== then.customStyles || now.styleOverrides !== then.styleOverrides || now.language !== then.language || now.reduceMotion !== then.reduceMotion) requestAnimationFrame(tellTheme);
    });
    const costsTimer = setInterval(() => { if (watched.has('costs')) askCosts(); }, COSTS_EVERY_MS);
    return () => {
      window.removeEventListener('message', onMessage);
      restyle();
      stopStore();
      clearInterval(costsTimer);
      for (const stop of watched.values()) stop();
      for (const stop of envWaits) stop();
      for (const stop of callWaits) stop();
      pageRefresh.current = null;
    };
  }, [loads, access, asksFiles, mod.version, mod.id, mod.url, mod.trigger, mod.pipeline, mod.connection, send, quietSend, words]);

  const page = asksFiles ? <ModFilesChoice mod={mod} onFit={setFit} /> : (
    <iframe
      key={`${mod.version}:${loads}:${access}`} ref={frame} className="cp-mod__page" title={mod.name} src={`${modPageUrl(mod.url, location)}?v=${mod.version}`}
      sandbox="allow-scripts allow-same-origin allow-popups allow-popups-to-escape-sandbox allow-forms allow-presentation"
      allow="fullscreen; autoplay; encrypted-media; picture-in-picture; clipboard-write"
      referrerPolicy="no-referrer" onLoad={() => refreshed.current()}
    />
  );
  const start = () => {
    if (!asked) return;
    if (asked.kind === 'trigger') useSessions.getState().runTrigger(asked.id);
    else useSessions.getState().launchTeam(asked.id, asked.task);
    setAsked(null);
  };
  const question = asked && createPortal(
    <Modal title={words.runQuestion(asked.name)} onClose={() => setAsked(null)}>
      <p className="cp-muted">{asked.kind === 'trigger' ? words.runText(mod.name) : words.launchText(mod.name)}</p>
      {asked.task && <p className="cp-mod__task">{asked.task}</p>}
      <div className="cp-form__actions">
        <button type="button" className="cp-button" onClick={() => setAsked(null)}>{words.cancel}</button>
        <button type="button" className="cp-button" data-variant="primary" data-autofocus onClick={start}>{words.run}</button>
      </div>
    </Modal>,
    document.body,
  );
  const refreshTitle = refreshTrigger ? words.rerunTitle(refreshTrigger.name) : words.reloadTitle(mod.refresh);
  return { page, question, fit, refreshNow, refreshing, refreshTitle };
}
