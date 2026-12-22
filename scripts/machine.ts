// `npm run machine -- <command>`: what Settings > Devices does to link another computer, for a computer with no screen.
// It talks to the Atrium running here as a page of this computer does (ws://127.0.0.1:PORT, its Origin, the cookie of
// OFFICE_DIR/secret), so the server decides and checks everything. The secret is read and sent, never printed.
import { once } from 'node:events';
import { readFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import readline from 'node:readline/promises';
import { WebSocket } from 'ws';
import { loadConfig } from '../server/config.ts';
import { SESSION_COOKIE } from '../server/security.ts';
import type { AccessState } from '../shared/access.ts';
import { OFFER_TTL_MS, spacedCode, type DeviceInfo, type DevicesState } from '../shared/devices.ts';
import { languageOf, localeOf } from '../shared/i18n.ts';
import type { ClientMessage, ServerMessage } from '../shared/protocol.ts';
import { WORDS } from './machine-words.ts';

const ANSWER_MS = 10_000;
/** the first `tailscale serve` can take a while (server/tailscale.ts gives it 15 s) */
const START_MS = 60_000;
/** a reason to wait can be a round old: Tailscale, asked again, has this long to say better */
const RECHECK_MS = 5_000;

const config = loadConfig(process.env, os.homedir());
const language = languageOf([(process.env.LANG ?? '').split(/[._]/)[0]!]);
const words = WORDS[language];

/** A failure said in one line, without a stack. */
class Failure extends Error {}

/** The connection to the server here, and the last state of the devices it told. */
async function connect() {
  let secret: string;
  try {
    secret = readFileSync(path.join(config.dataDir, 'secret'), 'utf8').trim();
  } catch {
    throw new Failure(words.notRunning(config.port, config.dataDir));
  }
  const origin = `http://127.0.0.1:${config.port}`;
  const socket = new WebSocket(`ws://127.0.0.1:${config.port}/ws`, { headers: { cookie: `${SESSION_COOKIE}=${secret}`, origin }, maxPayload: 256_000_000, handshakeTimeout: ANSWER_MS });
  let state: DevicesState | null = null;
  let chosenLanguage: string | undefined;
  /** what the server last said went wrong: the reason, when what was asked never happens */
  let complaint: string | undefined;
  const listeners = new Set<() => void>();
  socket.on('message', (data) => {
    const message = JSON.parse(String(data)) as ServerMessage;
    if (message.t === 'hello') chosenLanguage = message.preferences.language;
    else if (message.t === 'toast' && message.kind === 'error') complaint = message.text;
    else if (message.t === 'devices') {
      state = message.state;
      for (const listener of listeners) listener();
    }
  });
  try {
    await once(socket, 'open');
  } catch (error) {
    const said = error instanceof Error ? error.message : '';
    if (said.includes('handshake has timed out')) throw new Failure(words.noAnswer);
    throw new Failure(said.includes('Unexpected server response') ? words.refused(config.port) : words.notRunning(config.port, config.dataDir));
  }
  // an error once open closes the socket, which every wait below hears
  socket.on('error', () => socket.terminate());

  /** The first thing `pick` finds in the devices' state, now or as it changes; fails after `ms`. */
  const until = <T>(pick: (current: DevicesState) => T | undefined, ms = ANSWER_MS) => new Promise<T>((resolve, reject) => {
    // closed already: the last state known would pass for today's
    if (socket.readyState !== WebSocket.OPEN) { reject(new Failure(words.lost)); return; }
    const settle = () => {
      clearTimeout(timer);
      listeners.delete(look);
      socket.off('close', lost);
    };
    const look = () => {
      const found = state ? pick(state) : undefined;
      if (found === undefined) return;
      settle();
      resolve(found);
    };
    const lost = () => { settle(); reject(new Failure(words.lost)); };
    const timer = setTimeout(() => { settle(); reject(new Failure(complaint ?? words.noAnswer)); }, ms);
    timer.unref();
    listeners.add(look);
    socket.once('close', lost);
    look();
  });
  // an open socket would keep the command alive after this failure
  await until((current) => current).catch((error: unknown) => { socket.terminate(); throw error; });

  return {
    until,
    send: (message: ClientMessage, sent?: () => void) => socket.send(JSON.stringify(message), sent),
    /** the language chosen in Atrium here, if any */
    chosenLanguage: () => chosenLanguage,
    // not close(): a server gone silent would hold the command while its closing frame is waited for
    close: () => socket.terminate(),
  };
}
type Desk = Awaited<ReturnType<typeof connect>>;

function accessLines(access: AccessState): string {
  if (access.state === 'off') return words.off;
  if (access.state === 'ready') return words.ready(access.address);
  return [words.waiting[access.reason], ...(access.detail ? [words.detail(access.detail)] : [])].join('\n');
}

const computersOf = (state: DevicesState) => state.devices.filter((device) => device.kind === 'computer');
const computerLine = ({ name, lastSeenAt }: DeviceInfo) => words.computer(name, new Date(lastSeenAt).toLocaleString(localeOf(language)));
const listLines = (state: DevicesState) => computersOf(state).map(computerLine).join('\n') || words.none;
const current = (desk: Desk) => desk.until((state) => state);

async function on(desk: Desk) {
  // a language already chosen there stays: the terminal's is only a first guess
  desk.send({ t: 'preferences', preferences: { phoneAccess: true, ...(desk.chosenLanguage() ? {} : { language }) } });
  const settled = (state: DevicesState) => {
    const access = state.access.tailscale;
    return access.state === 'off' || (access.state === 'waiting' && access.reason === 'starting') ? undefined : access;
  };
  let access: AccessState = await desk.until(settled, START_MS).catch(async (error: unknown) => {
    const seen = (await current(desk)).access.tailscale;
    // still off: it was never turned on, and the reason is the error's
    if (seen.state === 'off') throw error;
    return seen;
  });
  if (access.state !== 'ready') {
    desk.send({ t: 'accessRetry' });
    access = await desk.until((state) => (state.access.tailscale.state === 'ready' ? state.access.tailscale : undefined), RECHECK_MS)
      .catch(async () => (await current(desk)).access.tailscale);
  }
  console.log(accessLines(access));
  return access.state === 'ready' ? 0 : 1;
}

async function off(desk: Desk) {
  desk.send({ t: 'preferences', preferences: { phoneAccess: false } });
  console.log(accessLines(await desk.until((state) => (state.access.tailscale.state === 'off' ? state.access.tailscale : undefined))));
  return 0;
}

/**
 * The terminal's keyboard. Read from the start of `link`, so that what is typed before the question is dropped: an early
 * "y" would accept a computer whose name and code were never read.
 */
function keyboard(interrupt: () => void) {
  const input = readline.createInterface({ input: process.stdin, output: process.stdout, prompt: '' });
  input.on('SIGINT', interrupt);
  const closed = new AbortController();
  input.once('close', () => closed.abort());
  return {
    /** The yes or no typed to the question; no when the input ended, or when `gone` leaves nothing to answer. */
    async confirmed(gone: AbortSignal): Promise<boolean> {
      // a half typed line goes too: to its end, then erased
      if (input.terminal && !closed.signal.aborted) for (const name of ['e', 'u']) input.write(null, { ctrl: true, name });
      try {
        const answer = await input.question(words.confirm, { signal: AbortSignal.any([gone, closed.signal]) });
        return /^(y|yes|o|oui)$/i.test(answer.trim());
      } catch {
        return false;
      }
    },
    close: () => input.close(),
  };
}
type Keyboard = ReturnType<typeof keyboard>;

/** Opens an offer for another computer, prints its address and waits for the one that uses it; null when none does. */
async function request(desk: Desk, before: DevicesState) {
  desk.send({ t: 'deviceOffer', via: 'tailscale', kind: 'computer' });
  // another offer may be shown already (Settings open on this computer): ours is the new one
  const url = await desk.until((state) => (state.pairing?.kind === 'computer' && state.pairing.url !== before.pairing?.url ? state.pairing.url : undefined));
  console.log(`${words.paste}\n\n  ${url}\n\n${words.asking}`);
  const found = await desk.until((state) => {
    const ours = state.pairing?.url === url ? state.pairing : null;
    return ours && !ours.request ? undefined : { request: ours?.request ?? null };
  }, OFFER_TTL_MS + ANSWER_MS);
  return found.request;
}
type Asking = NonNullable<Awaited<ReturnType<typeof request>>>;

/**
 * Shows who asks, takes the answer, and says what became of it as the server tells it: Settings on this computer can
 * answer the same request first. `known`: the devices linked before.
 */
async function decide(desk: Desk, asking: Asking, keys: Keyboard, known: Set<string>) {
  console.log(`\n${words.request(asking.name)}\n${words.compare(spacedCode(asking.code))}`);
  const elsewhere = new AbortController();
  const leave = () => elsewhere.abort();
  desk.until((state) => (state.pairing?.request?.id === asking.id && !state.pairing.request.approved ? undefined : true), OFFER_TTL_MS + ANSWER_MS)
    .then(leave, leave);
  const allow = await keys.confirmed(elsewhere.signal);
  // read now: our own answer ends the wait above too
  const answered = elsewhere.signal.aborted;
  if (answered) console.log('');
  else desk.send({ t: 'deviceDecide', requestId: asking.id, allow });

  // over once the request is: an accepted one stays until its computer took its access
  const { device } = await desk.until((state) => (state.pairing?.request?.id === asking.id ? undefined : { device: computersOf(state).find((each) => !known.has(each.id)) }), OFFER_TTL_MS);
  const ours = !answered && allow;
  if (device) { console.log(ours ? words.linked(device.name) : words.linkedElsewhere(device.name)); return 0; }
  console.log(answered || allow ? words.cancelled : words.notLinked);
  return 1;
}

async function link(desk: Desk) {
  const before = await current(desk);
  const access = before.access.tailscale;
  if (access.state !== 'ready') { console.log(accessLines(access)); return 1; }
  if (before.devices.length >= before.max) { console.log(words.full(before.max)); return 1; }
  // Ctrl-C puts the address away rather than leaving it open for its 2 minutes, and says nothing more
  const interrupt = () => desk.send({ t: 'deviceOfferCancel' }, () => process.exit(130));
  process.once('SIGINT', interrupt);
  const keys = keyboard(interrupt);
  try {
    const asking = await request(desk, before);
    if (!asking) { console.log(words.cancelled); return 1; }
    return await decide(desk, asking, keys, new Set(before.devices.map((device) => device.id)));
  } finally {
    keys.close();
  }
}

async function revoke(desk: Desk, name: string) {
  // two computers may give the same name: unlinking both is the safe way round
  const ids = new Set(computersOf(await current(desk)).filter((device) => device.name === name).map((device) => device.id));
  if (!ids.size) { console.log(words.unknown(name)); return 1; }
  for (const id of ids) desk.send({ t: 'deviceRevoke', id });
  await desk.until((state) => (state.devices.some((device) => ids.has(device.id)) ? undefined : true));
  console.log(words.revoked(name));
  return 0;
}

const COMMANDS: Record<string, (desk: Desk, name: string) => Promise<number>> = {
  on,
  off,
  link,
  revoke,
  async list(desk) { console.log(listLines(await current(desk))); return 0; },
  async status(desk) {
    const state = await current(desk);
    console.log(`${accessLines(state.access.tailscale)}\n${listLines(state)}`);
    return 0;
  },
};

async function run([command = '', ...rest]: string[]) {
  const name = rest.join(' ');
  if (!Object.hasOwn(COMMANDS, command) || (command === 'revoke' && !name)) { console.log(words.usage); return 1; }
  const desk = await connect();
  try {
    return await COMMANDS[command]!(desk, name);
  } finally {
    desk.close();
  }
}

try {
  process.exitCode = await run(process.argv.slice(2));
} catch (error) {
  console.error(error instanceof Error ? error.message : String(error));
  process.exitCode = 1;
}
