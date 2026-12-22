import assert from 'node:assert/strict';
import { generateKeyPairSync } from 'node:crypto';
import { describe, it, type TestContext } from 'node:test';
import type { PermissionPrompt, SessionInfo } from '../shared/protocol.ts';
import { activityBody, ApnsTokens, parseActivityToken, type ApnsConfig } from './apns.ts';
import { deviceMay } from './device-scope.ts';
import { Devices } from './devices.ts';
import { activityKey, glanceOf, widgetKey } from './glance.ts';
import { ACTIVITY_EVERY_MS, ACTIVITY_QUIET_MS, GLANCE_GATHER_MS, GlanceSender, WIDGET_EVERY_MS, type GlanceTarget } from './glance-sender.ts';
import { parseClientMessage } from './messages.ts';

const NOW = 1_800_000_000_000;
const MIN = 60_000;
const session = (id: string, extra: Partial<SessionInfo> = {}) =>
  ({ id, name: id, state: 'wait', stateSince: NOW - MIN, lastSeq: 5, seenSeq: 5, permissions: [], subagents: [], lastMessage: 'Fait.', ...extra }) as unknown as SessionInfo;
const prompt = (extra: Partial<PermissionPrompt> = {}): PermissionPrompt => ({ requestId: 'r', who: 'chef', tool: 'Bash', detail: 'npm test\nrm x', canAlways: true, ...extra });
const asking = session('ask', { title: 'Panier', state: 'perm', permissions: [prompt()] });
const working = session('work', { state: 'work', busySince: NOW - 72 * MIN, lastMessage: 'Je **teste**' });

describe('the sessions at a glance', () => {
  it('puts what asks for an answer first, then what broke, then what works the longest', () => {
    const broken = session('broken', { state: 'error', error: 'code 1', seenSeq: 1 });
    const glance = glanceOf([working, broken, asking, session('read'), session('gone', { state: 'closed', permissions: [prompt()] })], 'full', NOW);
    assert.deepEqual([glance.waiting, glance.asking, glance.working], [2, 1, 1]);
    assert.deepEqual(glance.lines.map(({ name, line, tone }) => [name, line, tone]), [['Panier', 'npm test', 'permission'], ['broken', 'code 1', 'error'], ['work', 'Je teste', 'work']]);
    assert.equal(glance.lines[2]!.time, '1 h 12');
    assert.deepEqual(glance.focus, { name: 'Panier', what: 'Bash', detail: 'npm test', tone: 'permission' });
  });

  it('counts neither a session paused by its limit nor an error already read', () => {
    const glance = glanceOf([session('paused', { pausedUntil: NOW + MIN, subagents: [{}] as never }), session('old', { state: 'error' })], 'full', NOW);
    assert.deepEqual([glance.waiting, glance.working, glance.focus], [0, 0, undefined]);
  });

  it('says no more than the notifications do at each detail level', () => {
    const secret = session('s', { title: 'Projet X', state: 'perm', permissions: [prompt({ detail: 'cat plan.txt' })] });
    assert.ok(!JSON.stringify(glanceOf([secret, working], 'name', NOW)).match(/plan\.txt|teste/));
    const discreet = JSON.stringify(glanceOf([secret, working], 'discreet', NOW));
    assert.ok(!discreet.match(/Projet X|plan\.txt|teste|Bash/), discreet);
    const other = glanceOf([session('m', { state: 'perm', permissions: [prompt({ tool: 'mcp__crm__find', detail: '{"client":"Ada"}' })] })], 'full', NOW);
    assert.ok(!JSON.stringify(other).includes('Ada'), 'the input of an unknown tool may hold anything');
  });

  it('changes for the widget only when who waits or works does', () => {
    const later = glanceOf([{ ...working, lastMessage: 'Autre chose' }], 'full', NOW + MIN);
    const before = glanceOf([working], 'full', NOW);
    assert.equal(widgetKey(before), widgetKey(later));
    assert.notEqual(activityKey(before), activityKey(later));
  });
});

describe('the token of a Live Activity', () => {
  const token = 'ab'.repeat(40);
  it('is hex and nothing else, null once there is none', () => {
    assert.deepEqual(parseClientMessage({ t: 'apnsActivity', token: token.toUpperCase(), extra: 1 }), { t: 'apnsActivity', token });
    assert.deepEqual(parseClientMessage({ t: 'apnsActivity', token: null }), { t: 'apnsActivity', token: null });
    for (const bad of ['../x', 12, undefined, 'ab'.repeat(200)]) assert.equal(parseClientMessage({ t: 'apnsActivity', token: bad }), null);
    assert.equal(parseActivityToken('zz'.repeat(40)), null);
  });

  it('may be sent by a linked phone', () => {
    assert.equal(deviceMay({ t: 'apnsActivity', token }, {} as Parameters<typeof deviceMay>[1]), true);
  });

  it('is refused for a device unknown here', () => {
    assert.equal(new Devices({ file: null }).setActivity('nobody', token), false);
  });
});

const { privateKey } = generateKeyPairSync('ec', { namedCurve: 'P-256' });
const config: ApnsConfig = { keyId: 'ABCDEFGHIJ', teamId: 'KLMNOPQRST', topic: 'app.openspace.mobile', key: privateKey };

function phone({ active = false, activity = 'ab'.repeat(40) as string | undefined, status = 200, apns = config as ApnsConfig | null } = {}) {
  const state = { sessions: [working] as SessionInfo[], active, now: NOW, sent: [] as { kind: string; priority: string; topic: string; body: ReturnType<typeof JSON.parse> }[], dropped: 0 };
  const target: GlanceTarget = { deviceId: 'd1', registration: { token: 'cd'.repeat(32), sandbox: false }, ...(activity ? { activity } : {}) };
  const sender = new GlanceSender({
    config: () => apns, tokens: new ApnsTokens(), targets: () => [target], now: () => state.now, log: () => {},
    pages: () => [{ deviceId: 'd1', active: state.active, inputAt: 0 }],
    glance: (now) => glanceOf(state.sessions, 'full', now),
    dropActivity: () => { state.dropped += 1; delete target.activity; },
    transport: async (_host, { headers, body }) => { state.sent.push({ kind: headers['apns-push-type']!, priority: headers['apns-priority']!, topic: headers['apns-topic']!, body: JSON.parse(body) }); return { status }; },
  });
  return { state, sender };
}

describe('what a closed app is sent', () => {
  const settle = () => new Promise<void>((resolve) => { setImmediate(resolve); });
  type Mock = TestContext['mock'];
  const pass = async (mock: Mock, state: { now: number }, ms: number) => { state.now += ms; mock.timers.tick(ms); await settle(); };

  it('updates the Live Activity by its token and wakes the app for the widget, once for the same state', async ({ mock }) => {
    mock.timers.enable({ apis: ['setTimeout'] });
    const { state, sender } = phone();
    sender.changed();
    sender.changed();
    await pass(mock, state, GLANCE_GATHER_MS);
    assert.deepEqual(state.sent.map(({ kind, topic }) => [kind, topic]), [['liveactivity', 'app.openspace.mobile.push-type.liveactivity'], ['background', 'app.openspace.mobile']]);
    assert.equal(state.sent[0]!.body.aps['content-state'].name, 'SessionsActivity');
    assert.equal(JSON.parse(state.sent[0]!.body.aps['content-state'].props).focus.name, 'work');
    assert.equal(state.sent[1]!.body.aps['content-available'], 1);
    sender.changed();
    await pass(mock, state, GLANCE_GATHER_MS);
    assert.equal(state.sent.length, 2);
  });

  it('sends a request at once, and spaces out the rest', async ({ mock }) => {
    mock.timers.enable({ apis: ['setTimeout'] });
    const { state, sender } = phone();
    sender.changed();
    await pass(mock, state, GLANCE_GATHER_MS);
    state.sessions = [{ ...working, lastMessage: 'Suite' }];
    sender.changed();
    await pass(mock, state, GLANCE_GATHER_MS);
    assert.equal(state.sent.length, 2, 'only its words changed: later');
    state.sessions = [working, asking];
    sender.changed();
    await pass(mock, state, GLANCE_GATHER_MS);
    assert.deepEqual([state.sent.length, state.sent[2]!.kind, state.sent[2]!.priority], [3, 'liveactivity', '10']);
    state.sessions = [{ ...working, lastMessage: 'Fin' }, asking, session('other', { state: 'work' })];
    sender.changed();
    await pass(mock, state, GLANCE_GATHER_MS);
    assert.equal(state.sent.length, 3);
    await pass(mock, state, ACTIVITY_EVERY_MS);
    assert.deepEqual([state.sent.length, state.sent[3]!.priority], [4, '5']);
    await pass(mock, state, WIDGET_EVERY_MS);
    assert.equal(state.sent.filter(({ kind }) => kind === 'background').length, 2);
  });

  it('sends nothing while the app is in front, nor without the key', async ({ mock }) => {
    mock.timers.enable({ apis: ['setTimeout'] });
    for (const { state, sender } of [phone({ active: true }), phone({ apns: null })]) {
      sender.changed();
      await pass(mock, state, GLANCE_GATHER_MS);
      assert.equal(state.sent.length, 0);
    }
  });

  it('ends a Live Activity with nothing to show for a while, and no sooner', async ({ mock }) => {
    mock.timers.enable({ apis: ['setTimeout'] });
    const { state, sender } = phone();
    sender.changed();
    await pass(mock, state, GLANCE_GATHER_MS);
    state.sessions = [];
    sender.changed();
    await pass(mock, state, ACTIVITY_EVERY_MS);
    const events = () => state.sent.filter(({ kind }) => kind === 'liveactivity').map(({ body }) => body.aps.event);
    assert.deepEqual(events(), ['update', 'update']);
    await pass(mock, state, ACTIVITY_QUIET_MS);
    assert.deepEqual([events(), state.dropped], [['update', 'update', 'end'], 1]);
  });

  it('forgets a Live Activity Apple no longer knows, and tries again after a failure', async ({ mock }) => {
    mock.timers.enable({ apis: ['setTimeout'] });
    const gone = phone({ status: 410 });
    gone.sender.changed();
    await pass(mock, gone.state, GLANCE_GATHER_MS);
    assert.equal(gone.state.dropped, 1);
    const failing = phone({ status: 500 });
    failing.sender.changed();
    await pass(mock, failing.state, GLANCE_GATHER_MS);
    failing.sender.changed();
    await pass(mock, failing.state, ACTIVITY_EVERY_MS);
    assert.equal(failing.state.sent.filter(({ kind }) => kind === 'liveactivity').length, 2);
  });

  it('keeps the content under Apple\'s 4 KB', () => {
    const long = Array.from({ length: 12 }, (_, at) => session(`s${at}`, { title: 'é'.repeat(300), state: 'perm', permissions: [prompt({ detail: 'x'.repeat(4000) })] }));
    const glance = glanceOf(long, 'full', NOW);
    assert.ok(Buffer.byteLength(JSON.stringify(activityBody({ glance, ends: false }, NOW))) < 4096);
    assert.ok(Buffer.byteLength(JSON.stringify({ aps: { 'content-available': 1 }, body: { glance } })) < 4096);
  });
});
