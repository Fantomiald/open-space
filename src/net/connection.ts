// The WebSocket to the bridge. The browser authenticates with the session cookie (set once by the /pair link),
// so the page itself carries no secret. Under the phone's https address, a linked device's cookie is not enough: the
// socket opens with a proof signed by the key its browser keeps (lib/device-key.ts), and a device the server no longer
// knows goes to /link. It reconnects on its own and tells apart a stopped server from a browser that is not
// authorised, and lets the store resynchronise after each (re)connection.
import { namedMachine, QUIET } from '../../shared/machines.ts';
import { MAX_TEXT, type ClientMessage, type ServerMessage } from '../../shared/protocol.ts';
import { t } from '../i18n/index.ts';
import { useDevServers } from '../state/dev-servers.ts';
import { useFiles } from '../state/files.ts';
import { offlineName, unheard } from '../state/machines.ts';
import { LAUNCHER_DRAFT } from '../state/drafts.ts';
import { can } from '../state/scope.ts';
import { usePointing } from '../state/pointing.ts';
import { batched } from '../state/batch.ts';
import { useSessions } from '../state/sessions.ts';
import { heardText } from '../state/text-search.ts';
import { deviceProof } from '../lib/device-key.ts';
import { keepOffline } from '../lib/offline.ts';
import { followNotificationClicks, syncPush } from '../lib/push.ts';
import { useTerminals } from '../state/terminals.ts';
import { fileArrived } from '../state/waiting-files.ts';
import { showUnsent } from '../state/unsent.ts';
import { type Held, HELD_STORAGE, heldMessages, isTextOnly, patienceFor } from './held.ts';

/** Short on purpose: `npm start` only opens a new tab when no open one came back within ~3 s. */
const MAX_RETRY_MS = 2000;

let socket: WebSocket | null = null;
let attempts = 0;
let build = '';
let followingClicks = false;
let boot: string | undefined;
let greeted = false;
let movedAt = 0;
let patience = patienceFor(0);
let unsent = 0;
let watching: number | undefined;

/** The text the user typed or pasted in a message, which the server bounds (MAX_TEXT). */
const typedText = (message: ClientMessage): string =>
  message.t === 'send' ? message.text : message.t === 'create' ? message.options.text ?? '' : message.t === 'aside' ? message.question : '';

function send(message: ClientMessage): boolean {
  // longer, the server would drop it without a word: say so here, and the text stays in the field
  if (typedText(message).length > MAX_TEXT) {
    useSessions.getState().toast('error', t.common.notices.tooLong(MAX_TEXT));
    return false;
  }
  // what a linked phone may not ask is said here, without the round trip (the server refuses it anyway, device-scope.ts)
  if (!can(useSessions.getState().scope, message.t)) {
    useSessions.getState().toast('error', t.common.notices.notFromPhone);
    return false;
  }
  const connected = socket?.readyState === WebSocket.OPEN;
  if (message.t === 'send' && !(connected && greeted)) {
    if (!isTextOnly(message)) {
      useSessions.getState().toast('error', t.common.notices.filesNeedConnection);
      return false;
    }
    heldMessages.keepForLater(message, Date.now());
    showUnsent();
    return true;
  }
  if (socket && connected) {
    // a machine that is away takes nothing: said here, by its name, and the text stays in the field
    const away = offlineName(useSessions.getState().machines, message);
    if (away !== null) {
      if (!QUIET.has(message.t)) useSessions.getState().toast('error', t.common.notices.machineOffline(away));
      return false;
    }
    const { scope, machines } = useSessions.getState();
    const machine = machines[namedMachine(message) ?? ''];
    if (machine?.scope && !can(scope, message.t, machine.scope)) {
      useSessions.getState().toast('error', t.common.notices.notOnMachine(machine.name));
      return false;
    }
    const mid = boot ? heldMessages.track(message, boot, Date.now()) : null;
    socket.send(JSON.stringify(mid ? { ...message, mid } : message));
    if (mid) watch();
    return true;
  }
  useSessions.getState().toast('error', t.common.notices.notConnected);
  return false;
}

const WATCH_MS = 1000;

function watch() {
  watching ??= window.setInterval(() => {
    const since = heldMessages.waitingSince();
    if (since === null || socket?.readyState !== WebSocket.OPEN) {
      clearInterval(watching);
      watching = undefined;
      return;
    }
    const now = Date.now();
    if (socket.bufferedAmount < unsent) movedAt = now;
    unsent = socket.bufferedAmount;
    if (now - Math.max(since, movedAt) > patience) cut?.();
    showUnsent();
  }, WATCH_MS);
}

let cut: (() => void) | undefined;

function giveBack({ boot, message, attachments = [] }: Held) {
  const state = useSessions.getState();
  if (message.t !== 'send') { state.toast('error', t.common.notices.notConfirmed); return; }
  const { sessionId, text } = message;
  if (!state.sessions[sessionId]) {
    state.fillDraft(LAUNCHER_DRAFT, text);
    state.toast('error', t.common.notices.sessionGone);
    return;
  }
  useSessions.setState(({ returned }) => ({ returned: { ...returned, [sessionId]: [returned[sessionId], text].filter(Boolean).join('\n') } }));
  for (const item of attachments) {
    const preview = item.kind === 'image' ? `data:${item.upload.mediaType};base64,${item.upload.data}` : item.preview && URL.createObjectURL(item.file);
    fileArrived(sessionId, { ...item, preview } as typeof item);
  }
  state.toast('error', boot === null ? t.common.notices.notAllowedBack : t.common.notices.messageBack);
}

function sendWaiting() {
  if (!boot || !greeted || socket?.readyState !== WebSocket.OPEN) return;
  const { sessions, machines, scope } = useSessions.getState();
  for (const waiting of heldMessages.waiting()) {
    const { mid, message } = waiting;
    if (offlineName(machines, message) !== null) continue;
    const machine = machines[namedMachine(message) ?? ''];
    if (!sessions[message.sessionId] || !can(scope, message.t, machine?.scope)) {
      if (heldMessages.withdraw(mid)) giveBack(waiting);
      continue;
    }
    heldMessages.leaves(mid, boot, Date.now());
    socket.send(JSON.stringify({ ...message, mid }));
    watch();
  }
  showUnsent();
}

function settleHeld(now: string | undefined) {
  boot = now;
  if (!boot) return;
  greeted = true;
  const { again, lost } = heldMessages.reconnected(boot, Date.now());
  for (const { mid, message } of again) socket?.send(JSON.stringify({ ...message, mid }));
  if (again.length) watch();
  lost.forEach(giveBack);
  sendWaiting();
}

/** Why the WebSocket closed: the bridge is down, this browser has no valid cookie, or neither (a passing failure). */
async function diagnose(): Promise<'stopped' | 'unpaired' | 'connecting'> {
  try {
    const response = await fetch('/pair', { cache: 'no-store' });
    // in dev, Vite answers 5xx when it cannot reach the bridge
    if (response.status >= 500) return 'stopped';
    return response.status === 401 ? 'unpaired' : 'connecting';
  } catch {
    return 'stopped';
  }
}

/** Whether this page was opened under the phone's address: only `tailscale serve` hands it over in https (server/src/devices/linked/tailscale.rs). */
export const onPhoneAddress = () => location.protocol === 'https:';

/** Under the phone's address (https): the page that says how to link this device again (and forgets the installed app's worker, src/link/main.ts). */
const relink = (reason?: 'key') => location.replace(reason ? `/link?reason=${reason}` : '/link');

export function connect() {
  useSessions.setState({ send });
  showUnsent();
  window.addEventListener('storage', ({ key }) => { if (key === HELD_STORAGE) showUnsent(); });
  const retry = async () => {
    attempts++;
    const connection = await diagnose();
    if (connection === 'unpaired' && onPhoneAddress()) { relink(); return; }
    useSessions.setState({ connection });
    showUnsent();
    setTimeout(() => { void open(); }, Math.min(MAX_RETRY_MS, 300 * attempts));
  };
  const open = async () => {
    const device = onPhoneAddress();
    let query = '';
    if (device) {
      const answer = await deviceProof().catch(() => null);
      if (!answer) { await retry(); return; }
      if ('missing' in answer) { relink(answer.missing === 'key' ? 'key' : undefined); return; }
      query = `?proof=${encodeURIComponent(answer.proof)}`;
    }
    const ws = new WebSocket(`${device ? 'wss' : 'ws'}://${location.host}/ws${query}`);
    socket = ws;
    greeted = false;
    [movedAt, unsent, patience] = [Date.now(), 0, patienceFor(0)];
    cut = () => {
      ws.onmessage = ws.onclose = null;
      ws.close();
      cut = undefined;
      useSessions.setState({ connection: 'connecting' });
      void retry();
    };
    ws.onopen = () => {
      attempts = 0;
      useSessions.setState((s) => ({ connection: 'live', machines: unheard(s.machines) }));
    };
    ws.onmessage = (event) => {
      movedAt = Date.now();
      let message: ServerMessage;
      try { message = JSON.parse(String(event.data)) as ServerMessage; } catch { return; }
      patience = patienceFor(message.t === 'coming' ? message.bytes : 0);
      if (message.t === 'coming') return;
      inbox.push(message);
      if (flushing === undefined) flushing = window.setTimeout(flush, BATCH_MS);
    };
    ws.onclose = () => { void retry(); };
  };
  void open();
}

/**
 * The server's messages, applied together at most BATCH_MS after the first: with several sessions at work they come by
 * dozens a second, and the screen is told once per batch (state/batch.ts) instead of once per message.
 */
const BATCH_MS = 50;
let inbox: ServerMessage[] = [];
let flushing: number | undefined;

function flush() {
  flushing = undefined;
  const messages = inbox;
  inbox = [];
  batched(() => {
    for (const message of messages) {
      // one that fails does not take the rest of the batch with it: it is reported as before, the others applied
      try { receive(message); } catch (error) { queueMicrotask(() => { throw error; }); }
    }
  });
}

function receive(message: ServerMessage) {
  if (message.t === 'took') { heldMessages.took(message.mid); showUnsent(); return; }
  if (message.t === 'hello' && message.build !== 'dev') {
    // the UI was rebuilt since this tab was opened: reload to get the matching code
    if (build && build !== message.build) { location.reload(); return; }
    build = message.build;
  }
  // a linked device's page: it may be installed on the phone's home screen and open while the computer is out of reach
  if (message.t === 'hello' && message.device) keepOffline();
  if (message.t === 'textFound') heardText(message);
  if (message.t === 'folder' || message.t === 'file') useFiles.getState().receive(message);
  else if (message.t === 'terminalTabs' || message.t === 'terminalOutput' || message.t === 'terminalOpened') useTerminals.getState().receive(message);
  else if (message.t === 'pointedElement') usePointing.getState().receive(message);
  else if (message.t === 'devServers' || message.t === 'projectCommands') useDevServers.getState().receive(message);
  else useSessions.getState().receive(message);
  if (message.t === 'hello') settleHeld(message.boot);
  if (message.t === 'machine' || message.t === 'machines') sendWaiting();
  // its notifications (lib/push.ts): the subscription its browser holds and the server's kept in step, a tap on one followed
  if (message.t === 'hello' && message.device?.push) {
    if (!followingClicks) { followingClicks = true; followNotificationClicks(); }
    void syncPush(message.device.push.on, message.device.push.key, send).catch(() => {});
  }
}
