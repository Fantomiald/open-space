// `npm run machine`, run as a user runs it, against a server in this process made of the real pieces (the upgrade
// check, the devices, the message parser, the access states). Tailscale is only what the test says of it.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { generateKeyPairSync, randomBytes } from 'node:crypto';
import { once } from 'node:events';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import http from 'node:http';
import type { AddressInfo } from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { test, type TestContext } from 'node:test';
import { WebSocketServer, type WebSocket } from 'ws';
import { Devices, offerUrl, parseDeviceKey } from '../server/devices.ts';
import { parseClientMessage } from '../server/messages.ts';
import { checkUpgrade, createSecret, loopbackPolicy } from '../server/security.ts';
import { tailscaleState, type TailscaleSeen } from '../shared/access.ts';
import { MAX_DEVICES } from '../shared/devices.ts';
import type { ClientMessage, ServerMessage } from '../shared/protocol.ts';

const ROOT = path.join(import.meta.dirname, '..');
const NAME = 'box.example.ts.net';

function dataDir(t: TestContext, secret: string) {
  const dir = mkdtempSync(path.join(os.tmpdir(), 'atrium-machine-'));
  writeFileSync(path.join(dir, 'secret'), `${secret}\n`);
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  return dir;
}

interface Options { phoneAccess?: boolean; language?: 'fr' | 'en'; tailscale?: Partial<TailscaleSeen>; stopsOn?: ClientMessage['t'] }

/** The server as the command sees it: what server/index.ts answers to these messages. */
async function atrium(t: TestContext, options: Options = {}) {
  const secret = createSecret();
  const preferences: { phoneAccess: boolean; language?: string } = { phoneAccess: options.phoneAccess ?? false, ...(options.language ? { language: options.language } : {}) };
  const seen: TailscaleSeen = { checked: true, installed: true, name: NAME, serve: { name: NAME, ok: true }, ...options.tailscale };
  const devices = new Devices({ file: null });
  const received: ClientMessage[] = [];
  const clients = new Set<WebSocket>();

  const state = (): ServerMessage => {
    const access = tailscaleState({ enabled: preferences.phoneAccess, ...seen });
    const pairing = devices.pairing();
    return {
      t: 'devices',
      state: {
        devices: devices.list(), max: MAX_DEVICES, access: { tailscale: access },
        pairing: pairing && access.state === 'ready' ? { via: pairing.via, kind: pairing.kind, url: offerUrl(access.address, pairing), expiresAt: pairing.expiresAt, request: pairing.request } : null,
      },
    };
  };
  const send = (client: WebSocket, message: unknown) => client.send(JSON.stringify(message));
  const changed = () => { for (const client of clients) send(client, state()); };

  const answer = (message: ClientMessage) => {
    received.push(message);
    if (message.t === options.stopsOn) {
      for (const client of clients) client.terminate();
      return;
    }
    if (message.t === 'preferences') Object.assign(preferences, message.preferences);
    else if (message.t === 'deviceOffer') devices.createOffer(message.via, message.kind);
    else if (message.t === 'deviceOfferCancel') devices.cancelOffer();
    else if (message.t === 'deviceDecide') devices.decide(message.requestId, message.allow);
    else if (message.t === 'deviceRevoke') devices.revoke(message.id);
    else return;
    changed();
  };

  const server = http.createServer();
  await once(server.listen(0, '127.0.0.1'), 'listening');
  const { port } = server.address() as AddressInfo;
  const policy = loopbackPolicy([port], secret);
  const sockets = new WebSocketServer({ noServer: true });
  server.on('upgrade', (req, socket, head) => {
    if (checkUpgrade(policy, req, () => null).decision !== 'ok') { socket.end('HTTP/1.1 401 Unauthorized\r\n\r\n'); return; }
    sockets.handleUpgrade(req, socket, head, (client) => {
      clients.add(client);
      client.on('close', () => clients.delete(client));
      client.on('message', (data) => answer(parseClientMessage(JSON.parse(String(data)))!));
      send(client, { t: 'hello', preferences });
      send(client, state());
    });
  });
  t.after(() => {
    for (const client of clients) client.terminate();
    server.close();
  });

  /** Another computer that was given the address: it asks, and waits for its token. */
  const asks = async (url: string, name = 'Work laptop') => {
    const [id = '', code = ''] = url.split('#')[1]!.split('.');
    const publicKey = parseDeviceKey(generateKeyPairSync('ec', { namedCurve: 'prime256v1' }).publicKey.export({ format: 'jwk' }));
    const outcome = await devices.link({ id, code, nonce: randomBytes(32).toString('base64url'), name, publicKey: publicKey! }, 'tailscale', 'computer');
    const request = devices.pairing()?.request;
    changed();
    return {
      outcome,
      digits: request?.code ?? '',
      /** the answer given in Settings on this computer; `told` false: the command has not heard of it yet */
      answeredInSettings: (allow: boolean, told = true) => {
        devices.decide(request!.id, allow);
        if (told) changed();
      },
      claim: () => {
        const claimed = outcome.kind === 'requested' ? devices.claim(outcome.requestId, code, 'tailscale') : null;
        changed();
        return claimed;
      },
    };
  };

  return { secret, env: { PORT: String(port), OFFICE_DIR: dataDir(t, secret) }, devices, preferences, received, asks, changed };
}

/** The command as typed, `env` being all it sees beside the PATH. */
function machine(t: TestContext, env: Record<string, string>, ...args: string[]) {
  const child = spawn(process.execPath, ['scripts/machine.ts', ...args], { cwd: ROOT, env: { PATH: process.env.PATH, LANG: 'en_US.UTF-8', ...env } });
  t.after(() => child.kill('SIGKILL'));
  let said = '';
  let heard = () => {};
  for (const stream of [child.stdout, child.stderr]) stream.on('data', (chunk: Buffer) => { said += chunk.toString(); heard(); });
  const done = once(child, 'close').then(([code]) => ({ code: code as number | null, said }));
  return {
    done,
    type: (line: string) => child.stdin.write(`${line}\n`),
    endInput: () => child.stdin.end(),
    interrupt: () => child.kill('SIGINT'),
    /** what it printed, once it matches */
    async says(pattern: RegExp) {
      const end = AbortSignal.timeout(10_000);
      while (!pattern.test(said)) {
        if (end.aborted || child.exitCode !== null) assert.fail(`never said ${pattern}, but: ${said}`);
        await Promise.race([new Promise<void>((resolve) => { heard = resolve; }), done, new Promise((resolve) => setTimeout(resolve, 200))]);
      }
      return pattern.exec(said)!;
    },
  };
}

const until = async (what: () => boolean) => {
  const end = Date.now() + 5_000;
  while (!what()) {
    assert.ok(Date.now() < end, 'timed out');
    await new Promise((resolve) => setTimeout(resolve, 20));
  }
};

async function linking(t: TestContext) {
  const here = await atrium(t, { phoneAccess: true });
  const command = machine(t, here.env, 'link');
  const [url] = await command.says(/https:\S+\/computer#\S+/);
  return { here, command, url };
}

test('link prints the address, then the name and the digits, and yes links', async (t) => {
  const { here, command, url } = await linking(t);
  assert.ok(url.startsWith(`https://${NAME}/computer#`));
  const laptop = await here.asks(url);
  await command.says(/Work laptop/);
  await command.says(new RegExp(`${laptop.digits.slice(0, 3)} ${laptop.digits.slice(3)}`));
  await command.says(/y\/N/);
  command.type('y');
  await until(() => !!here.devices.pairing()?.request?.approved);
  assert.equal(laptop.claim()?.kind, 'linked');
  const { code, said } = await command.done;
  assert.equal(code, 0, said);
  assert.deepEqual(here.devices.list().map(({ name, kind }) => ({ name, kind })), [{ name: 'Work laptop', kind: 'computer' }]);
  assert.ok(!said.includes(here.secret));
});

for (const [what, answer] of [['no', (command: ReturnType<typeof machine>) => command.type('n')], ['an empty line', (command: ReturnType<typeof machine>) => command.type('')], ['the end of the input', (command: ReturnType<typeof machine>) => command.endInput()]] as const) {
  test(`link does not link on ${what}`, async (t) => {
    const { here, command, url } = await linking(t);
    const laptop = await here.asks(url);
    await command.says(/y\/N/);
    answer(command);
    const { code, said } = await command.done;
    assert.equal(code, 1, said);
    await until(() => here.received.some((message) => message.t === 'deviceDecide' && !message.allow));
    assert.equal(laptop.claim()?.kind, 'refused');
    assert.deepEqual(here.devices.list(), []);
  });
}

test('link stops asking when a second computer uses the same address', async (t) => {
  const { here, command, url } = await linking(t);
  await here.asks(url);
  await command.says(/y\/N/);
  await here.asks(url, 'Someone else');
  const { code, said } = await command.done;
  assert.equal(code, 1, said);
  assert.match(said, /cancelled or timed out/);
  assert.deepEqual(here.devices.list(), []);
});

/** `link`, at its question about a computer that asked. */
async function asked(t: TestContext) {
  const { here, command, url } = await linking(t);
  const laptop = await here.asks(url);
  await command.says(/y\/N/);
  return { here, command, laptop };
}

test('link stops asking once the computer is accepted in Settings, and says it is linked', async (t) => {
  const { here, command, laptop } = await asked(t);
  laptop.answeredInSettings(true);
  assert.equal(laptop.claim()?.kind, 'linked');
  const { code, said } = await command.done;
  assert.equal(code, 0, said);
  assert.match(said, /Linked: Work laptop/);
  assert.match(said, /Settings/);
  assert.doesNotMatch(said, /Not linked|cancelled or timed out/);
  assert.ok(!here.received.some((message) => message.t === 'deviceDecide'), 'it answered anyway');
});

test('link waits for a computer accepted in Settings to take its access before it says anything', async (t) => {
  const { command, laptop } = await asked(t);
  laptop.answeredInSettings(true);
  // the question is gone: what is typed now answers nothing
  await new Promise((resolve) => setTimeout(resolve, 300));
  command.type('n');
  await new Promise((resolve) => setTimeout(resolve, 300));
  assert.equal(laptop.claim()?.kind, 'linked');
  const { code, said } = await command.done;
  assert.equal(code, 0, said);
  assert.match(said, /Linked: Work laptop/);
  assert.doesNotMatch(said, /Not linked/);
});

test('link never says "not linked" of a computer Settings accepted before the no arrived', async (t) => {
  const { here, command, laptop } = await asked(t);
  laptop.answeredInSettings(true, false);
  command.type('n');
  await until(() => here.received.some((message) => message.t === 'deviceDecide'));
  assert.equal(laptop.claim()?.kind, 'linked');
  const { code, said } = await command.done;
  assert.equal(code, 0, said);
  assert.match(said, /Linked: Work laptop/);
  assert.doesNotMatch(said, /Not linked/);
});

test('link says a request refused in Settings was not linked', async (t) => {
  const { here, command, laptop } = await asked(t);
  laptop.answeredInSettings(false);
  const { code, said } = await command.done;
  assert.equal(code, 1, said);
  assert.match(said, /Not linked: the request was refused/);
  assert.deepEqual(here.devices.list(), []);
});

test('what was typed before the question answers nothing', async (t) => {
  const { here, command, url } = await linking(t);
  command.type('y');
  await new Promise((resolve) => setTimeout(resolve, 300));
  const laptop = await here.asks(url, 'Never seen');
  await command.says(/y\/N/);
  await new Promise((resolve) => setTimeout(resolve, 300));
  assert.ok(!here.received.some((message) => message.t === 'deviceDecide'), 'approved before it was asked');
  command.type('n');
  const { code, said } = await command.done;
  assert.equal(code, 1, said);
  assert.equal(laptop.claim()?.kind, 'refused');
  assert.deepEqual(here.devices.list(), []);
});

test('a server that takes the connection and never answers is given up on, in one line', async (t) => {
  const secret = createSecret();
  // one never answers the upgrade (a frozen process), the other opens the socket and says nothing
  const frozen = http.createServer();
  frozen.on('upgrade', (_req, socket) => t.after(() => socket.destroy()));
  const mute = http.createServer();
  const sockets = new WebSocketServer({ server: mute });
  for (const server of [frozen, mute]) await once(server.listen(0, '127.0.0.1'), 'listening');
  t.after(() => {
    for (const client of sockets.clients) client.terminate();
    for (const server of [frozen, mute]) server.close();
  });
  await Promise.all([frozen, mute].map(async (server) => {
    const command = machine(t, { PORT: String((server.address() as AddressInfo).port), OFFICE_DIR: dataDir(t, secret) }, 'status');
    const { code, said } = await Promise.race([command.done, new Promise<never>((_, reject) => setTimeout(() => reject(new Error('still waiting after 20 s')), 20_000).unref())]);
    assert.equal(code, 1, said);
    assert.equal(said.trim(), 'Atrium did not answer in time.');
  }));
});

// Windows has no signal to send another process: kill('SIGINT') ends it at once, before it can answer
test('Ctrl-C during link puts the address away', { skip: process.platform === 'win32' }, async (t) => {
  const { here, command } = await linking(t);
  command.interrupt();
  const { code, said } = await command.done;
  assert.equal(code, 130, said);
  assert.doesNotMatch(said, /cancelled or timed out/);
  await until(() => !here.devices.pairing());
});

test('link says to turn the access on first, and opens nothing', async (t) => {
  const here = await atrium(t);
  const { code, said } = await machine(t, here.env, 'link').done;
  assert.equal(code, 1, said);
  assert.match(said, /npm run machine -- on/);
  assert.equal(here.devices.pairing(), null);
});

async function withLaptop(t: TestContext, name = 'Work laptop') {
  const here = await atrium(t, { phoneAccess: true });
  const offer = here.devices.createOffer('tailscale', 'computer')!;
  const laptop = await here.asks(`x#${offer.id}.${offer.code}`, name);
  here.devices.decide(here.devices.pairing()!.request!.id, true);
  assert.equal(laptop.claim()?.kind, 'linked');
  return here;
}

test('list shows a linked computer and revoke removes it, by a name of several words', async (t) => {
  const here = await withLaptop(t);
  const listed = await machine(t, here.env, 'list').done;
  assert.equal(listed.code, 0, listed.said);
  assert.match(listed.said, /Work laptop/);

  const revoked = await machine(t, here.env, 'revoke', 'Work', 'laptop').done;
  assert.equal(revoked.code, 0, revoked.said);
  assert.deepEqual(here.devices.list(), []);
  assert.match((await machine(t, here.env, 'list').done).said, /No computer is linked/);
});

test('revoke of an unknown name changes nothing and says so', async (t) => {
  const here = await withLaptop(t);
  const { code, said } = await machine(t, here.env, 'revoke', 'Other').done;
  assert.equal(code, 1, said);
  assert.match(said, /Other/);
  assert.equal(here.devices.list().length, 1);
});

test('on waits until ready, prints the address and takes the language of LANG', async (t) => {
  const here = await atrium(t);
  const { code, said } = await machine(t, { ...here.env, LANG: 'fr_FR.UTF-8' }, 'on').done;
  assert.equal(code, 0, said);
  assert.ok(said.includes(`https://${NAME}`), said);
  assert.match(said, /Accès à distance prêt/);
  assert.deepEqual(here.preferences, { phoneAccess: true, language: 'fr' });
});

test('on leaves a language already chosen', async (t) => {
  const here = await atrium(t, { language: 'fr' });
  const { code, said } = await machine(t, here.env, 'on').done;
  assert.equal(code, 0, said);
  assert.equal(here.preferences.language, 'fr');
});

test('on prints the missing step, with what Tailscale answered', async (t) => {
  const here = await atrium(t, { tailscale: { serve: { name: NAME, error: 'Access denied: serve config denied' } } });
  const { code, said } = await machine(t, here.env, 'on').done;
  assert.equal(code, 1, said);
  assert.match(said, /--operator/);
  assert.match(said, /Access denied: serve config denied/);
  assert.ok(here.received.some((message) => message.t === 'accessRetry'), 'Tailscale was not asked again');
});

test('Atrium stopping half way is said, never an old state', async (t) => {
  const here = await atrium(t, { stopsOn: 'preferences' });
  const { code, said } = await machine(t, here.env, 'on').done;
  assert.equal(code, 1, said);
  assert.equal(said.trim(), 'Atrium stopped answering.');
});

test('off turns the access off', async (t) => {
  const here = await atrium(t, { phoneAccess: true });
  const { code, said } = await machine(t, here.env, 'off').done;
  assert.equal(code, 0, said);
  assert.equal(here.preferences.phoneAccess, false);
});

test('status says the access and the computers linked', async (t) => {
  const here = await withLaptop(t);
  const { code, said } = await machine(t, here.env, 'status').done;
  assert.equal(code, 0, said);
  assert.ok(said.includes(`https://${NAME}`), said);
  assert.match(said, /Work laptop/);
});

test('no server running: one line, exit code 1, no stack trace, no secret', async (t) => {
  const closed = http.createServer();
  await once(closed.listen(0, '127.0.0.1'), 'listening');
  const { port } = closed.address() as AddressInfo;
  closed.close();
  const secret = createSecret();
  for (const env of [{ PORT: String(port), OFFICE_DIR: dataDir(t, secret) }, { PORT: String(port), OFFICE_DIR: path.join(os.tmpdir(), 'atrium-never-started') }]) {
    const { code, said } = await machine(t, env, 'status').done;
    assert.equal(code, 1, said);
    assert.equal(said.trim().split('\n').length, 1, said);
    assert.match(said, /not running/);
    assert.ok(!said.includes(secret));
  }
});

test('the secret of another data folder is refused in one line, never printed', async (t) => {
  const here = await atrium(t);
  const wrong = createSecret();
  const { code, said } = await machine(t, { ...here.env, OFFICE_DIR: dataDir(t, wrong) }, 'status').done;
  assert.equal(code, 1, said);
  assert.equal(said.trim().split('\n').length, 1, said);
  assert.match(said, /OFFICE_DIR/);
  assert.ok(!said.includes(wrong));
});

test('without a command, or with an unknown one, it says how to use it', async (t) => {
  for (const args of [[], ['nope'], ['revoke']]) {
    const { code, said } = await machine(t, { PORT: '1' }, ...args).done;
    assert.equal(code, 1, said);
    assert.match(said, /on\|off\|link\|list\|revoke <name>\|status/);
  }
});
