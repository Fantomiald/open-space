import assert from 'node:assert/strict';
import { agentsAtLimit } from '../../shared/providers.ts';
import { describe, it } from 'node:test';
import type { LimitQuestion, LoggedEvent, OfficeEvent, Question, SessionInfo, SessionState, SlashCommand } from '../../shared/protocol.ts';
import { backgroundLabel, backgroundWork, contextLevel, pauseLabel, stateLabel, toneOf } from './labels.ts';
import { asideQuestion, commandSuggestions, findCommands, ownCommand, sessionCommands, withOwnCommands, hintValues, nativeView, tuning, commandAt, typedName } from './commands.ts';
import { diffRows } from './diff.ts';
import { addTo, fitColumns, FOCUS_TILING, isFull, maxColumns, nextFocus, placement, removeFrom, replaceIn, retile } from './stack.ts';
import { answerFromEnd, buildFeed, conversationMarkdown, lastNewPage, publishedPages, pageCopy, threadOf, currentTurn, turnPhase, turnWord, runningDrawings, runningShells, type FeedItem } from './feed.ts';
import { matchFolders } from './folders.ts';
import { appendLive, CLIENT_LOG_LIMIT, mergeLog } from './log.ts';
import { attentionKind, attentionQueue, canMarkUnread, claudeCanResume, concernsUser, limitQuestionLines, newlyWaiting, otherSessions, relaysAtLimit, sessionsSignal, tabTitle } from './queue.ts';
import { sessionStatus } from './status.ts';
import { afterEvent, withPartial } from './partials.ts';
import { questionAnswers } from './questions.ts';
import { quotaWindowName, resetLabel, usageLevel } from '../lib/format.ts';
import { mdToHtml } from '../lib/markdown.ts';

const logged = (seq: number, ev: OfficeEvent = { k: 'think', who: 'chef' }): LoggedEvent => ({ seq, at: seq * 1000, ev });

const session = (id: string, state: SessionState, extra: Partial<SessionInfo> = {}): SessionInfo => ({
  id, name: id, cwd: `/work/${id}`, model: '', activeModel: '', permissionMode: 'auto', state, stateSince: 1000, createdAt: 0, turns: 1, permissions: [],
  subagents: [], command: '', lastMessage: '', resumable: true, lastSeq: 5, ...extra,
});

describe('event log', () => {
  it('merges only events newer than the log, in order', () => {
    const merged = mergeLog([logged(1), logged(2)], [logged(2), logged(4), logged(3)]);
    assert.deepEqual(merged.map((e) => e.seq), [1, 2, 3, 4]);
  });

  it('appends the next live event, ignores duplicates, reports gaps', () => {
    const current = [logged(1), logged(2)];
    assert.equal(appendLive(current, logged(3)).kind, 'appended');
    assert.equal(appendLive(current, logged(2)).kind, 'duplicate');
    assert.deepEqual(appendLive(current, logged(5)), { kind: 'gap', after: 2 });
    assert.deepEqual(appendLive([], logged(1)).kind, 'appended');
  });

  it('keeps a bounded number of events', () => {
    const many = Array.from({ length: CLIENT_LOG_LIMIT + 10 }, (_, i) => logged(i + 1));
    const merged = mergeLog([], many);
    assert.equal(merged.length, CLIENT_LOG_LIMIT);
    assert.equal(merged.at(-1)?.seq, CLIENT_LOG_LIMIT + 10);
  });

  it('keeps a full log at its bound when a live event comes', () => {
    const full = Array.from({ length: CLIENT_LOG_LIMIT }, (_, i) => logged(i + 1));
    const result = appendLive(full, logged(CLIENT_LOG_LIMIT + 1));
    assert.equal(result.kind === 'appended' && result.log.length, CLIENT_LOG_LIMIT);
    assert.equal(result.kind === 'appended' && result.log.at(-1)?.seq, CLIENT_LOG_LIMIT + 1);
    assert.equal(full.length, CLIENT_LOG_LIMIT);
  });
});

describe('attention queue', () => {
  const question: Question = { question: 'Which?', header: 'Pick', options: [{ label: 'A', description: '' }, { label: 'B', description: '' }], multiSelect: false };

  it('knows why a session needs the user', () => {
    assert.equal(attentionKind(session('a', 'perm', { permissions: [{ requestId: 'r', who: 'chef', tool: 'Bash', detail: 'ls', canAlways: false }] })), 'permission');
    assert.equal(attentionKind(session('a', 'perm', { permissions: [{ requestId: 'q', who: 'chef', tool: 'AskUserQuestion', detail: 'Which?', canAlways: false, questions: [question] }] })), 'question');
    assert.equal(attentionKind(session('a', 'wait', { permissions: [{ requestId: 'q', who: 't1', tool: 'AskUserQuestion', detail: 'Which?', canAlways: false, questions: [question] }] })), 'question', 'a background sub-agent asks after the turn ended');
    assert.equal(attentionKind(session('a', 'wait')), 'finished');
    // a message that ends with "?" is not a question any more: only AskUserQuestion is
    assert.equal(attentionKind(session('a', 'wait', { lastMessage: 'Tu veux que je continue ?' })), 'finished');
    assert.equal(attentionKind(session('a', 'error')), 'error');
    assert.equal(attentionKind(session('a', 'wait', { turns: 0 })), null);
    const failed = session('a', 'wait', { turnFailed: true });
    assert.equal(attentionKind(failed), 'error', 'a turn that ended on an error waits to be seen as an error');
    assert.equal(toneOf(failed, attentionKind(failed)), 'error');
    assert.equal(stateLabel(failed, attentionKind(failed)), stateLabel(failed, null), 'seen or not, it reads as failed');
    for (const state of ['work', 'starting', 'closed', 'done'] as const) assert.equal(attentionKind(session('a', state)), null);
    // what Snowkite's own compaction wrote after a turn the user read is nothing new; one they had not read still is
    assert.equal(attentionKind(session('a', 'wait', { lastSeq: 9, quietFrom: 5 }), { a: 5 }), null);
    assert.equal(attentionKind(session('a', 'wait', { lastSeq: 9, quietFrom: 5 }), { a: 3 }), 'finished');
  });

  it('a finished turn or an error leaves the queue once seen, until something new happens', () => {
    const finished = session('a', 'wait', { lastSeq: 7 });
    assert.equal(attentionKind(finished, { a: 7 }), null);
    assert.equal(attentionKind(finished, { a: 6 }), 'finished');
    assert.equal(attentionKind(session('e', 'error', { lastSeq: 3 }), { e: 3 }), null);
    assert.equal(attentionKind(session('p', 'perm'), { p: 99 }), 'permission');
    const groups = otherSessions([finished, session('e', 'error', { lastSeq: 3 })], { a: 7, e: 3 });
    assert.deepEqual(groups.idle.map((s) => s.id), ['a']);
    assert.deepEqual(groups.stopped.map((s) => s.id), ['e']);
    assert.equal(attentionQueue([finished], { a: 7 }).length, 0);
  });

  it('puts permissions first, then finished turns, then errors; longest wait first', () => {
    const queue = attentionQueue([
      session('error', 'error', { stateSince: 1 }), session('finished-new', 'wait', { stateSince: 900 }), session('perm-new', 'perm', { stateSince: 800 }),
      session('finished-old', 'wait', { stateSince: 100 }), session('perm-old', 'perm', { stateSince: 50 }), session('working', 'work'),
    ]);
    assert.deepEqual(queue.map((item) => item.session.id), ['perm-old', 'perm-new', 'finished-old', 'finished-new', 'error']);
  });

  it('groups the others: working, ready, stopped', () => {
    const groups = otherSessions([session('w', 'work'), session('s', 'starting'), session('ready', 'wait', { turns: 0 }), session('c', 'closed'), session('d', 'done'), session('q', 'perm')]);
    assert.deepEqual(groups.working.map((s) => s.id).sort(), ['s', 'w']);
    assert.deepEqual(groups.idle.map((s) => s.id), ['ready']);
    assert.deepEqual(groups.stopped.map((s) => s.id).sort(), ['c', 'd']);
  });

  it('counts a session between turns as working while its background sub-agents work', () => {
    const helper = { id: 't1', name: 'Bob', type: 'Explore' };
    const groups = otherSessions([session('bg', 'wait', { turns: 0, subagents: [helper] }), session('ready', 'wait', { turns: 0 })]);
    assert.deepEqual(groups.working.map((s) => s.id), ['bg']);
    assert.deepEqual(groups.idle.map((s) => s.id), ['ready']);
    assert.equal(sessionStatus(session('bg', 'wait', { turns: 0, subagents: [helper] }), {}), 'working');
  });

  it('counts a session between turns as working while a command it sent to the background runs, and says so', () => {
    const rendering = session('bg', 'wait', { turns: 2, lastSeq: 5, background: [{ id: 'b1', description: 'Render the videos' }] });
    assert.deepEqual(otherSessions([rendering], { bg: 5 }).working.map((s) => s.id), ['bg']);
    assert.equal(sessionStatus(rendering, { bg: 5 }), 'working');
    assert.equal(toneOf(rendering, null), 'work');
    assert.equal(stateLabel(rendering, null), stateLabel(session('w', 'work'), null));
    assert.equal(attentionKind(rendering, {}), 'finished', 'what it said before going on still waits to be read');
  });

  it('lists a session the usage limit paused with those at work, shown as paused, not as a turn to read, and says until when', () => {
    const now = new Date(2026, 10, 13, 15, 20);
    const paused = session('p', 'wait', { turns: 3, lastSeq: 9, pausedUntil: new Date(2026, 10, 13, 19, 0).getTime() });
    assert.equal(attentionKind(paused, {}), null);
    assert.deepEqual(otherSessions([paused]).working.map((s) => s.id), ['p']);
    assert.equal(sessionStatus(paused, {}), 'paused');
    assert.equal(toneOf(paused, null), 'idle');
    assert.equal(stateLabel(paused, null), 'En pause (limite d’usage)');
    assert.equal(pauseLabel(paused.pausedUntil!, now), 'en pause jusqu’à 19:00');
    assert.equal(pauseLabel(new Date(2026, 10, 14, 8, 5).getTime(), now), 'en pause jusqu’à demain à 08:05');
  });

  it('names what runs in the background as Claude Code does: shells, monitors, or tasks when they are mixed', () => {
    const shell = (id: string) => ({ id, description: id, kind: 'shell' as const });
    assert.equal(backgroundLabel([shell('a')]), '1 shell en fond');
    assert.equal(backgroundLabel([shell('a'), shell('b')]), '2 shells en fond');
    assert.equal(backgroundLabel([{ id: 'm', description: 'Watch', kind: 'monitor' }]), '1 moniteur en fond');
    assert.equal(backgroundLabel([shell('a'), { id: 'm', description: 'Watch', kind: 'monitor' }]), '2 tâches en fond');
    assert.equal(backgroundLabel([{ id: 'old', description: 'Saved before the kind was kept' }]), '1 tâche en fond');
    assert.deepEqual(backgroundWork(session('bg', 'wait', { background: [shell('a'), shell('b')] })), ['2 shells en fond'], 'the same words before a rest or a switch-off');
  });

  it('detects sessions that just started waiting, not those already waiting, nor errors', () => {
    const before = { a: session('a', 'work'), b: session('b', 'wait'), c: session('c', 'work') };
    const after = [session('a', 'wait'), session('b', 'wait'), session('c', 'error'), session('d', 'perm')];
    assert.deepEqual(newlyWaiting(before, after).map((item) => item.session.id), ['d', 'a']);
  });

  it('a session marked as unread waits for the user again, without ringing', () => {
    const read = session('a', 'wait', { lastSeq: 7 }), marked = { ...read, unread: true as const };
    assert.equal(canMarkUnread(read, { a: 7 }), true);
    assert.equal(attentionKind(marked, { a: 7 }), 'finished');
    assert.deepEqual(newlyWaiting({ a: read }, [marked], { a: 7 }), []);
    assert.equal(canMarkUnread(marked, { a: 7 }), false, 'already unread');
    assert.equal(canMarkUnread(session('w', 'work'), { w: 9 }), false);
    assert.equal(canMarkUnread(session('n', 'wait', { turns: 0 }), { n: 9 }), false, 'nothing to read yet');
  });

  it('puts the count in the tab title', () => {
    assert.equal(tabTitle(0), 'Snowkite');
    assert.equal(tabTitle(3), '(3) Snowkite');
  });
});

describe('the usage limit questions in “your turn”', () => {
  const question = (sessions: string[], extra: Partial<LimitQuestion> = {}): LimitQuestion => ({ id: 'q1', account: '', direction: 'away', resetsAt: 5000, sessions, ...extra });

  it('an open question is one line with the sessions it still has', () => {
    const lines = limitQuestionLines([question(['a', 'b', 'gone'])], [session('a', 'wait'), session('b', 'wait')]);
    assert.deepEqual(lines.map((line) => ({ id: line.question.id, sessions: line.sessions.map((each) => each.id) })), [{ id: 'q1', sessions: ['a', 'b'] }]);
  });

  const relays = (extra: Partial<Parameters<typeof relaysAtLimit>[0]> = {}) => relaysAtLimit({ preferences: { providerFallbackOrder: ['claude', 'gemini', 'codex', 'kimi'], defaultProvider: 'codex' }, status: { codex: 'ready', gemini: 'ready', kimi: 'signedOut' }, limited: [], claude: true, from: 'claude', ...extra });

  it('the default agent takes over first, then the settings’ order, only those signed in', () => {
    assert.deepEqual(relays(), ['codex', 'gemini']);
    assert.deepEqual(relays({ from: 'codex' }), ['claude', 'gemini']);
    assert.deepEqual(relays({ from: 'gemini', claude: false }), ['codex']);
  });

  it('never offers an agent at its limit too, nor one switched off', () => {
    assert.deepEqual(relays({ limited: ['codex'] }), ['gemini']);
    assert.deepEqual(relays({ preferences: { providerFallbackOrder: ['claude', 'codex', 'gemini'], geminiWorker: false } }), ['codex']);
    assert.deepEqual(relays({ preferences: { providerFallbackOrder: ['claude', 'codex', 'gemini'], relaysOff: ['codex'] } }), ['gemini']);
    assert.deepEqual(agentsAtLimit([{ provider: 'codex', pausedUntil: 20 }, { pausedUntil: 20 }, { limitOrigin: { agent: 'gemini', backAt: 20 } }, { limitOrigin: { agent: 'kimi', backAt: 5 } }], 10), ['codex', 'gemini']);
  });

  it('offers Claude back only when it is installed and has room', () => {
    const now = 1_700_000_000_000;
    const full = { fiveHour: 1, resetsAt: now / 1000 + 600, windows: [{ name: 'five_hour', utilization: 1, resetsAt: now / 1000 + 600 }] };
    assert.equal(claudeCanResume(true, null, undefined, now), true);
    assert.equal(claudeCanResume(false, null, undefined, now), false);
    assert.equal(claudeCanResume(true, full, undefined, now), false);
    assert.equal(claudeCanResume(true, full, undefined, now + 601_000), true);
    assert.equal(claudeCanResume(true, null, now + 1000, now), false);
  });

  it('answered or without sessions left, it is not there', () => {
    assert.deepEqual(limitQuestionLines([question(['a'], { answer: 'codex' })], [session('a', 'wait')]), []);
    assert.deepEqual(limitQuestionLines([question(['gone'])], [session('a', 'wait')]), []);
  });
});

describe('a handoff to another provider in the thread', () => {
  it('shows the note, not the handed-over conversation as a message of the user', () => {
    const events: OfficeEvent[] = [
      { k: 'note', text: 'Codex prend la suite.' }, { k: 'start', text: '(Conversation transmise à Codex)', handoff: true },
      { k: 'say', who: 'chef', text: 'ok', provider: 'codex' }, { k: 'end', ok: true, text: 'ok', ms: 5 },
    ];
    const items = buildFeed(events.map((ev, index) => logged(index + 1, ev))).items;
    assert.equal(items.some((item) => item.kind === 'user'), false);
    assert.ok(items.some((item) => item.kind === 'assistant'));
  });
});

describe('a request refused with a reason', () => {
  it('keeps the reason beside the refusal', () => {
    const { items } = buildFeed([{ k: 'ask', requestId: 'r', who: 'chef', tool: 'Bash', detail: 'npm test' }, { k: 'ask_done', requestId: 'r', allow: false, reason: 'Use the script.' }].map((ev, index) => logged(index + 1, ev as OfficeEvent)));
    const asked = items.find((item) => item.kind === 'permission');
    assert.deepEqual(asked?.kind === 'permission' && [asked.status, asked.reason], ['denied', 'Use the script.']);
  });
});

describe('result cards in the thread', () => {
  const card = (title: string): OfficeEvent => ({ k: 'files', who: 'chef', caption: title, files: [{ title: 'a.png', stored: 'a.png', image: true, size: 1 }], result: { title, labels: ['After'], checks: [] } });
  const feedOf = (...events: OfficeEvent[]) => buildFeed(events.map((ev, index) => ({ seq: index + 1, at: index, ev })));

  it('numbers the cards of a title and folds the older ones', () => {
    const cards = feedOf(card('Export'), card('Menu'), card('export')).items.flatMap((item) => (item.kind === 'files' ? [[item.version, item.replaced === true]] : []));
    assert.deepEqual(cards, [[1, true], [1, false], [2, false]]);
  });

  it('leaves out the calls that make the card, one refused too: the agent does it again or answers without', () => {
    const call = (id: string, ok: boolean): OfficeEvent[] => [{ k: 'act', who: 'chef', id, tool: 'mcp__open-space__show_result', detail: 'show result' }, { k: 'act_done', who: 'chef', id, ok }];
    assert.deepEqual(threadOf(feedOf(...call('1', true), card('Export')).items, null).map((entry) => entry.kind), ['files']);
    assert.deepEqual(threadOf(feedOf(...call('1', false)).items, null), []);
  });
});

describe('a picture an agent generated in the thread', () => {
  const hire: OfficeEvent = { k: 'hire', id: 'w1', type: 'image', name: 'Codex', task: 'un phare', prompt: 'un phare', worker: 'codex' };
  const picture = (name: string, run?: string): OfficeEvent => ({ k: 'files', who: 'chef', caption: 'Générée par Codex', generated: { by: 'codex', prompt: 'un phare', width: 1200, height: 500, ...(run ? { run } : {}) }, files: [{ title: name, stored: name, image: true, size: 9 }] });
  const threadFrom = (events: OfficeEvent[]) => threadOf(buildFeed(events.map((ev, index) => logged(index + 1, ev))).items, null);

  it('takes the place of its run: one entry, without the call that asked for it nor its report', () => {
    const thread = threadFrom([
      { k: 'act', who: 'chef', id: 't0', tool: 'ToolSearch', detail: 'select:mcp__open-space__generate_image' }, { k: 'act_done', who: 'chef', id: 't0', ok: true },
      { k: 'act', who: 'chef', id: 't1', tool: 'mcp__open-space__generate_image', detail: 'generate image' }, hire, { k: 'act_done', who: 'chef', id: 't1', ok: true },
      picture('p.png', 'w1'), { k: 'report', who: 'w1', text: 'Rapport de Codex (image): …' }, { k: 'leave', who: 'w1', ok: true, tokens: 0, tools: 1, ms: 5 },
      { k: 'start', text: 'Rapport de Codex (image): …', quiet: true }, { k: 'say', who: 'chef', text: 'Voilà le phare.' },
    ]);
    assert.deepEqual(thread.map((entry) => entry.kind), ['pictures', 'assistant']);
    const entry = thread[0];
    assert.deepEqual(entry.kind === 'pictures' && entry.runs[0].image.pictures.map(({ file }) => file.title), ['p.png']);
  });

  it('gathers runs in a row, keeps a call that failed, and shows alone a picture made outside a run', () => {
    const thread = threadFrom([
      hire, { ...hire, id: 'w2' } as OfficeEvent, picture('own.png'),
      { k: 'act', who: 'chef', id: 't1', tool: 'mcp__open-space__generate_image', detail: 'generate image' }, { k: 'act_done', who: 'chef', id: 't1', ok: false },
    ]);
    assert.deepEqual(thread.map((entry) => entry.kind), ['pictures', 'files', 'tools']);
    assert.equal(thread[0].kind === 'pictures' && thread[0].runs.length, 2);
  });

  it('follows who draws from one agent to the next, and why each gave up', () => {
    const limit = { by: 'codex', cause: 'limit', reason: 'HTTP 429' } as const;
    const refusal = { by: 'gemini', cause: 'noImage', reason: 'Je ne dessine pas ça.' } as const;
    const events: OfficeEvent[] = [
      hire, { k: 'act', who: 'w1', id: 'a1', tool: 'Image generation', detail: '' },
      { k: 'say', who: 'w1', text: 'Gemini prend le relais.', renamed: 'Gemini', relay: { to: 'gemini', failure: limit } },
    ];
    const relayed = buildFeed(events.map((ev, index) => logged(index + 1, ev))).items;
    const run = relayed[0].kind === 'subagent' ? relayed[0] : undefined;
    assert.deepEqual([run?.name, run?.image?.by, run?.image?.drawing, run?.image?.failures], ['Gemini', 'gemini', false, [limit]]);
    assert.deepEqual(relayed.flatMap((item) => (item.kind === 'assistant' ? [item.author] : [])), ['Codex'], 'the handover is signed by the one before');
    const over = buildFeed([...events, { k: 'leave', who: 'w1', ok: false, tokens: 0, tools: 1, ms: 5, failure: refusal } as OfficeEvent].map((ev, index) => logged(index + 1, ev))).items[0];
    assert.deepEqual(over.kind === 'subagent' && over.image?.failures, [limit, refusal]);
  });
});

describe('runningDrawings', () => {
  it('gives the image runs Escape stops first, never a review nor a task', () => {
    const worker = { name: 'Codex', worker: 'codex', since: 1 } as const;
    assert.deepEqual(runningDrawings({ workers: [{ ...worker, id: 'w1', kind: 'image' }, { ...worker, id: 'w2', kind: 'task' }, { ...worker, id: 'w3', kind: 'image' }] }), ['w1', 'w3']);
    assert.deepEqual(runningDrawings({}), []);
  });
});

describe('runningShells', () => {
  it('lists the "!" commands started and not ended yet', () => {
    const events = [logged(1, { k: 'shell', id: 'a', command: 'ls' }), logged(2, { k: 'shell', id: 'b', command: 'npm run dev' }), logged(3, { k: 'shell_done', id: 'a', code: 0, output: '', ms: 5 })];
    assert.deepEqual(runningShells(events), ['b']);
  });
});

describe('buildFeed', () => {
  const events: OfficeEvent[] = [
    { k: 'start', text: '/kit:new' },
    { k: 'say', who: 'chef', text: 'On y va.' },
    { k: 'plan', items: [{ text: 'a', status: 'in_progress' }] },
    { k: 'hire', id: 't1', type: 'x', name: 'Bob', task: 'look', prompt: '' },
    { k: 'act', who: 't1', id: 'c1', tool: 'Read', detail: '/a' },
    { k: 'act_done', who: 't1', id: 'c1', ok: true },
    { k: 'report', who: 't1', text: 'found' },
    { k: 'leave', who: 't1', ok: true, tokens: 1, tools: 1, ms: 1 },
    { k: 'ask', who: 'chef', requestId: 'r1', tool: 'Bash', detail: 'touch x', canAlways: true },
    { k: 'ask_done', requestId: 'r1', allow: false },
    { k: 'error', message: 'boom' },
    { k: 'state', state: 'closed', reason: 'Closed by the user.' },
    { k: 'state', state: 'work' },
    { k: 'end', ok: true, text: 'done', ms: 1500 },
  ];
  const feed = buildFeed(events.map((ev, index) => logged(index + 1, ev)));

  it('builds the thread in order, updating tools, sub-agents and permissions in place', () => {
    assert.deepEqual(feed.items.map((item) => item.kind), ['user', 'assistant', 'subagent', 'tool', 'permission', 'notice', 'notice', 'turn']);
    const tool = feed.items.find((item) => item.kind === 'tool');
    assert.ok(tool && tool.kind === 'tool' && tool.ok === true && tool.author === 'look');
    const sub = feed.items.find((item) => item.kind === 'subagent');
    assert.ok(sub && sub.kind === 'subagent' && sub.status === 'done' && sub.report === 'found');
    const permission = feed.items.find((item) => item.kind === 'permission');
    assert.ok(permission && permission.kind === 'permission' && permission.status === 'denied');
  });

  it('shows the conversation without the sub-agents\' work, each sub-agent in its own thread, and gathers tool calls in a row', () => {
    const main = threadOf(feed.items, null);
    assert.deepEqual(main.map((entry) => entry.kind), ['user', 'assistant', 'subagent', 'permission', 'notice', 'notice', 'turn']);
    const bob = threadOf(feed.items, 't1');
    assert.deepEqual(bob.map((entry) => entry.kind), ['tools']);
    assert.equal(bob[0].kind === 'tools' && bob[0].tools.length, 1);
  });

  it('shows a call waiting for the user\'s go or refused only by its permission line, and the call again once allowed', () => {
    const asked = (allow: boolean | null): OfficeEvent[] => [
      { k: 'start', text: 'go' },
      { k: 'act', who: 'chef', id: 'c9', tool: 'Bash', detail: 'ls -la' },
      { k: 'ask', who: 'chef', requestId: 'r9', tool: 'Bash', detail: 'ls -la', canAlways: false, callId: 'c9' },
      ...(allow === null ? [] : [{ k: 'ask_done', requestId: 'r9', allow } as OfficeEvent, { k: 'act_done', who: 'chef', id: 'c9', ok: allow } as OfficeEvent]),
    ];
    const kinds = (events: OfficeEvent[], detailed = false) => threadOf(buildFeed(events.map((ev, index) => logged(index + 1, ev))).items, null, detailed).map((entry) => entry.kind);
    assert.deepEqual(kinds(asked(null)), ['user', 'permission']);
    assert.deepEqual(kinds(asked(false)), ['user', 'permission']);
    assert.deepEqual(kinds(asked(false), true), ['user', 'permission']);
    assert.deepEqual(kinds(asked(true)), ['user', 'tools', 'permission']);
  });

  it('keeps the latest plan apart from the thread', () => {
    assert.deepEqual(feed.plan, [{ text: 'a', status: 'in_progress' }]);
  });

  it('puts a message from another session at the top of the turn it started, though it comes with its end', () => {
    const turns: OfficeEvent[] = [
      { k: 'start', text: 'Salut' }, { k: 'say', who: 'chef', text: 'Salut !' }, { k: 'end', ok: true, text: '', ms: 1 },
      { k: 'init', model: 'm' }, { k: 'act', who: 'chef', id: 'c1', tool: 'SendMessage', detail: '→ Margot: ça va' }, { k: 'say', who: 'chef', text: 'Je lui ai répondu.' },
      { k: 'peer', from: 'Margot', text: 'Comment tu vas ?' }, { k: 'end', ok: true, text: '', ms: 1 },
    ];
    const items = buildFeed(turns.map((ev, index) => logged(index + 1, ev))).items;
    assert.deepEqual(items.map((item) => item.kind), ['user', 'assistant', 'turn', 'peer', 'tool', 'assistant', 'turn']);
    assert.deepEqual(threadOf(items, null).map((entry) => entry.kind), ['user', 'assistant', 'turn', 'peer', 'tools', 'assistant', 'turn']);
  });

  it('knows the turn under way, when it started and what the session does in it; its word stays the same once it is over', () => {
    const events: OfficeEvent[] = [
      { k: 'start', text: 'one' }, { k: 'say', who: 'chef', text: 'done' }, { k: 'end', ok: true, text: '', ms: 1 },
      { k: 'state', state: 'starting' }, { k: 'start', text: 'two' }, { k: 'act', who: 'chef', id: 'c1', tool: 'Bash', detail: 'npm test' },
    ];
    const items = buildFeed(events.map((ev, index) => logged(index + 1, ev))).items;
    assert.deepEqual(currentTurn(items), { startId: 5, at: 5000 });
    assert.deepEqual(turnPhase(items), { tool: 'Bash' });
    const more: OfficeEvent[] = [...events, { k: 'act_done', who: 'chef', id: 'c1', ok: true }, { k: 'end', ok: true, text: '', ms: 1 }];
    const done = buildFeed(more.map((ev, index) => logged(index + 1, ev))).items;
    assert.equal(currentTurn(done), null);
    assert.equal(turnPhase(done), 'thinking');
    const turns = done.filter((item) => item.kind === 'turn');
    assert.deepEqual(turns.map((item) => item.startId), [1, 5], 'the turn remembers its first event');
    const words = [{ doing: 'a', done: 'A' }, { doing: 'b', done: 'B' }];
    assert.equal(turnWord(5, words).done, turnWord(5, words).done);
    assert.equal(turnWord(5, words).doing, 'b');
  });

  it('counts a turn from when the session got to work, not from a compaction done while it was idle', () => {
    const items = buildFeed([
      logged(1, { k: 'start', text: 'one' }), logged(2, { k: 'end', ok: true, text: '', ms: 1 }),
      logged(3, { k: 'compact', auto: true, before: 90_000, after: 9_000, idle: true }), logged(9000, { k: 'start', text: 'two' }),
    ]).items;
    assert.deepEqual(currentTurn(items, 9_000_000), { startId: 3, at: 9_000_000 });
    assert.deepEqual(currentTurn(items, 1000), { startId: 3, at: 3000 }, 'a turn that follows another without a pause keeps its own start');
  });

  it('lists the pages published on claude.ai once each, the latest first, with the title of their last publish', () => {
    const events: OfficeEvent[] = [
      { k: 'artifact', who: 'chef', title: 'Plan', url: 'https://claude.ai/artifact/a', stored: null },
      { k: 'artifact', who: 't1', title: 'Report', url: 'https://claude.ai/artifact/b', stored: null },
      { k: 'artifact', who: 'chef', title: 'Plan v2', url: 'https://claude.ai/artifact/a', stored: 'f00.html' },
    ];
    const items = buildFeed(events.map((ev, index) => logged(index + 1, ev))).items;
    assert.deepEqual(publishedPages(items), [{ url: 'https://claude.ai/artifact/a', title: 'Plan v2', copy: '/attachments/f00.html' }, { url: 'https://claude.ai/artifact/b', title: 'Report', copy: null }]);
    // a page of a machine: its single stored copy, fetched through this computer
    assert.equal(publishedPages(items, 'abcd1234_s1')[0].copy, '/machines/abcd1234/attachments/f00.html');
    assert.equal(pageCopy({ bundle: 'f00.site', stored: 'f00.html' }, 'abcd1234_s1'), '/machines/abcd1234/attachments/f00.html');
    assert.equal(pageCopy({ bundle: 'f00.site', stored: 'f00.html' }, 's1'), '/pages/f00/');
  });

  it('lists the claude.ai pages the messages link to, and the last one the user sent or the session published', () => {
    const events: OfficeEvent[] = [
      { k: 'start', text: 'look at https://claude.ai/artifact/shared1 please' },
      { k: 'say', who: 'chef', text: 'Published: https://claude.ai/artifact/a' },
      { k: 'artifact', who: 'chef', title: 'Plan', url: 'https://claude.ai/artifact/a', stored: null },
      { k: 'start', text: 'and https://claude.ai/artifact/shared2' },
    ];
    const items = buildFeed(events.map((ev, index) => logged(index + 1, ev))).items;
    assert.deepEqual(publishedPages(items).map((page) => [page.url, page.title]), [
      ['https://claude.ai/artifact/shared2', ''], ['https://claude.ai/artifact/a', 'Plan'], ['https://claude.ai/artifact/shared1', ''],
    ]);
    assert.equal(lastNewPage(items)?.url, 'https://claude.ai/artifact/shared2');
    assert.equal(lastNewPage(items.slice(0, -1))?.url, 'https://claude.ai/artifact/a', 'a page the session published');
  });

  it('shows a command run with "!" with its output once it ended, outside the turns', () => {
    const items = buildFeed([
      logged(1, { k: 'shell', id: 's1', command: 'git status' }), logged(2, { k: 'start', text: 'hi' }),
      logged(3, { k: 'shell_done', id: 's1', code: 0, output: 'clean', ms: 40 }),
    ]).items;
    assert.deepEqual(items[0], { id: 1, kind: 'shell', at: 1000, shellId: 's1', command: 'git status', output: 'clean', code: 0, done: true, ms: 40, byUser: false });
    assert.deepEqual(currentTurn(items), { startId: 2, at: 2000 }, 'the turn starts with the message, not the command');
    const stopped = buildFeed([logged(1, { k: 'shell', id: 's2', command: 'npm run dev' }), logged(2, { k: 'shell_done', id: 's2', code: null, output: '', ms: 900, byUser: true })]).items;
    assert.equal(stopped[0].kind === 'shell' && stopped[0].byUser, true);
  });

  it('grades how full a context is: by its share of the window, or by its size in a very large one', () => {
    assert.equal(contextLevel(undefined), null);
    assert.equal(contextLevel({ used: 50_000, max: 200_000 }), 'calm');
    assert.equal(contextLevel({ used: 110_000, max: 200_000 }), 'rising');
    assert.equal(contextLevel({ used: 160_000, max: 200_000 }), 'high');
    assert.equal(contextLevel({ used: 150_000, max: 1_000_000 }), 'calm');
    assert.equal(contextLevel({ used: 250_000, max: 1_000_000 }), 'rising', 'a long context gets less sharp and costs more, even in a big window');
    assert.equal(contextLevel({ used: 800_000, max: 1_000_000 }), 'high', 'red only once the meter is three quarters full');
  });

  it('tells a compaction in the thread', () => {
    const items = buildFeed([logged(1, { k: 'compact', auto: false, before: 29998, after: 5250 })]).items;
    assert.equal(items.length, 1);
    assert.match(items[0]?.kind === 'notice' ? items[0].text : '', /^Conversation compactée: 30\sk → 5,3\sk jetons$/);
  });

  it('empties the thread on a new conversation (/clear), leaving its notice and what comes after', () => {
    const feed = buildFeed([
      logged(1, { k: 'start', text: 'Corrige le test' }),
      logged(2, { k: 'say', who: 'chef', text: 'Corrigé.' }),
      logged(3, { k: 'plan', items: [{ text: 'Corriger le test', status: 'completed' }] }),
      logged(4, { k: 'end', ok: true, text: 'Corrigé.', ms: 1200 }),
      logged(5, { k: 'start', text: '/clear' }),
      logged(6, { k: 'cleared' }),
      logged(7, { k: 'end', ok: true, text: '', ms: 10 }),
      logged(8, { k: 'start', text: 'On repart de zéro' }),
    ]);
    assert.deepEqual(feed.items.map((item) => item.kind), ['notice', 'turn', 'user']);
    assert.equal(feed.items[0]?.kind === 'notice' ? feed.items[0].text : '', 'Nouvelle conversation: l’agent repart de zéro (/clear).');
    assert.deepEqual(feed.plan, [], 'the plan went with the old conversation');
  });

  it('keeps the sub-agents’ hand-backs of older logs out of the conversation', () => {
    const items = buildFeed([logged(1, { k: 'peer', from: 'general-purpose', text: '[Subagent hand-back] The text below is the final report…' })]).items;
    assert.deepEqual(items, []);
  });

  it('names a sub-agent’s message after the sub-agent, and folds its report under its card', () => {
    const items = buildFeed([
      logged(1, { k: 'hire', id: 'task1', type: 'general-purpose', name: 'Mila', task: 'Tableau', prompt: 'go' }),
      logged(2, { k: 'peer', from: 'general-purpose', text: 'Done: server side.', subagent: 'task1' }),
      logged(3, { k: 'report', who: 'task1', text: 'All done.' }),
    ]).items;
    const message = items.find((item) => item.kind === 'peer');
    assert.deepEqual(message?.kind === 'peer' && message.subagent, { agentId: 'task1', name: 'Mila' });
    const card = items.find((item) => item.kind === 'subagent');
    assert.equal(card?.kind === 'subagent' && card.report, 'All done.');
  });

  it('survives an empty log and events about unknown sub-agents', () => {
    assert.deepEqual(buildFeed([]), { items: [], plan: [] });
    assert.doesNotThrow(() => buildFeed([logged(1, { k: 'report', who: 'ghost', text: 'x' }), logged(2, { k: 'act_done', who: 'chef', id: 'nope', ok: true })]));
  });
});

describe('a file\'s diff', () => {
  it('numbers the lines kept, added and removed, hunk by hunk', () => {
    assert.deepEqual(diffRows('@@ -3,2 +3,3 @@ function main\n keep\n-old\n+new\n+more\n\\ No newline at end of file\n@@ -10 +11 @@\n-x\n'), [
      { kind: 'hunk', before: 3, after: 3, text: 'function main' },
      { kind: 'context', before: 3, after: 3, text: 'keep' },
      { kind: 'remove', before: 4, after: null, text: 'old' },
      { kind: 'add', before: null, after: 4, text: 'new' },
      { kind: 'add', before: null, after: 5, text: 'more' },
      { kind: 'hunk', before: 10, after: 11, text: '' },
      { kind: 'remove', before: 10, after: null, text: 'x' },
    ]);
  });
});

describe('folders offered for a new session', () => {
  const directories = ['/Users/max/Projects', '/Users/max/Projects/api', '/Users/max/Projects/my-api', '/Users/max/apiary', '/Users/max/Notes'];

  it('offers every folder when nothing is typed, and those holding the text otherwise, the ones named by it first', () => {
    assert.deepEqual(matchFolders(directories, '  '), directories);
    assert.deepEqual(matchFolders(directories, 'API'), ['/Users/max/Projects/api', '/Users/max/apiary', '/Users/max/Projects/my-api']);
    assert.deepEqual(matchFolders(directories, 'nothing'), []);
  });

  it('reads a path typed with "~" or in full the same way', () => {
    assert.deepEqual(matchFolders(directories, '~/Projects/a'), ['/Users/max/Projects/api']);
    assert.deepEqual(matchFolders(directories, '/Users/max/Projects/a'), ['/Users/max/Projects/api']);
  });
});

describe('slash commands', () => {
  const commands: SlashCommand[] = [
    { name: 'web-test' }, { name: 'compact', description: 'Free up context' }, { name: 'kit:new', description: 'Start a new project' },
    { name: '__remote-workflow' }, { name: 'mcp__scrapegraph__quick_start_examples' }, { name: 'clear' }, { name: 'kit:status' }, { name: 'color' },
  ];

  it('puts the plugins\' commands first and hides internal and unusable ones', () => {
    assert.deepEqual(findCommands(commands, '').map((c) => c.name), ['kit:new', 'kit:status', 'web-test', 'compact', 'clear']);
  });

  it('matches every word in the name or the description', () => {
    assert.deepEqual(findCommands(commands, 'new project').map((c) => c.name), ['kit:new']);
    assert.deepEqual(findCommands(commands, 'context').map((c) => c.name), ['compact']);
  });

  it('suggests commands only while a command name is being typed', () => {
    assert.deepEqual(commandSuggestions(commands, '/').map((c) => c.name), ['kit:new', 'kit:status', 'web-test', 'compact', 'clear']);
    assert.deepEqual(commandSuggestions(commands, '/kit').map((c) => c.name), ['kit:new', 'kit:status']);
    assert.deepEqual(commandSuggestions(commands, '/cle').map((c) => c.name), ['clear'], '/clear works: Snowkite follows the new conversation');
    assert.deepEqual(commandSuggestions(commands, '/kit:new mon idée'), []);
    assert.deepEqual(commandSuggestions(commands, 'kit'), []);
    assert.deepEqual(commandSuggestions(commands, ' /kit'), []);
  });

  it('puts the command named as typed first, before a plugin that only mentions it', () => {
    const named = [{ name: 'seo:dataforseo', description: 'Live data via an MCP server' }, { name: 'mcp', description: 'Manage MCP servers' }, { name: 'kit:mcp-setup' }];
    assert.deepEqual(findCommands(named, 'mcp').map((c) => c.name), ['mcp', 'kit:mcp-setup', 'seo:dataforseo']);
  });

  it('hides what does nothing here: /fast, /color, removed and renamed ones', () => {
    assert.deepEqual(findCommands([{ name: 'fast' }, { name: 'color' }, { name: 'agents' }, { name: 'extra-usage' }, { name: 'usage' }], '').map((c) => c.name), ['usage']);
  });

  it('offers the values of a command once its name is typed, with what each does', () => {
    assert.deepEqual(commandSuggestions(commands, '/effort ').map((c) => c.name), ['effort low', 'effort medium', 'effort high', 'effort xhigh', 'effort max', 'effort auto']);
    assert.deepEqual(commandSuggestions(commands, '/model op').map((c) => c.name), ['model opus', 'model opusplan', 'model opus[1m]']);
    assert.equal(commandSuggestions(commands, '/advisor ').find((c) => c.name === 'advisor off')?.description, 'Sans conseiller');
    assert.deepEqual(commandSuggestions(commands, '/effort high '), [], 'a value already chosen');
    assert.deepEqual(commandSuggestions(commands, '/compact '), [], 'a command without values');
  });

  it('offers the values a skill lists in its argument hint, under its name or its alias', () => {
    const skills: SlashCommand[] = [{ name: 'impeccable:impeccable', aliases: ['impeccable'], argumentHint: '[shape · audit|critique · polish|live] [target]' }];
    assert.deepEqual(commandSuggestions(skills, '/impeccable ').map((c) => c.name), ['impeccable shape', 'impeccable audit', 'impeccable critique', 'impeccable polish', 'impeccable live']);
    assert.deepEqual(commandSuggestions(skills, '/impeccable:impeccable po').map((c) => c.name), ['impeccable:impeccable polish']);
    assert.equal(typedName(skills[0]), 'impeccable');
    assert.deepEqual(hintValues('<model>'), [], 'a hint naming one thing');
    assert.deepEqual(hintValues('[target]'), []);
  });

  it('finds the command typed under the caret, at the start or in the middle of a message', () => {
    assert.deepEqual(commandAt('/kit', 4), { start: 0, typed: '/kit' });
    assert.deepEqual(commandAt('fais-le avec /impec puis dis-moi', 19), { start: 13, typed: '/impec' });
    assert.deepEqual(commandAt('lance /impeccable po', 20), { start: 6, typed: '/impeccable po' });
    assert.equal(commandAt('lance /impeccable polish sur la page', 36), null, 'words after the value');
    assert.equal(commandAt('un chemin src/app', 17), null, 'a slash inside a word');
    assert.equal(commandAt('/kit:new mon idée', 17), null);
  });

  it('reads /model and /effort as a change of the session', () => {
    assert.deepEqual(tuning('/model sonnet'), { model: 'sonnet' });
    assert.deepEqual(tuning('/model default'), { model: '' });
    assert.deepEqual(tuning(' /effort high '), { effort: 'high' });
    assert.deepEqual(tuning('/effort auto'), { effort: '' });
    assert.equal(tuning('/effort extreme'), null);
    assert.equal(tuning('/model'), null);
    assert.equal(tuning('/compact'), null);
  });

  it('does its own commands itself, with what they take, under their name or alias', () => {
    assert.deepEqual(ownCommand(' /login '), { name: 'login', argument: '' });
    assert.deepEqual(ownCommand('/tag front end'), { name: 'tag', argument: 'front end' });
    assert.deepEqual(ownCommand('/tag'), { name: 'tag', argument: '' }, 'removes the tag');
    assert.deepEqual(ownCommand('/session-tag'), { name: 'session-tag', argument: '' });
    assert.equal(ownCommand('/session-tag paroles'), null, 'it picks the tag itself');
    assert.deepEqual(ownCommand('/rc'), { name: 'remote-control', argument: '' });
    assert.deepEqual(ownCommand('/plan corrige le login'), { name: 'plan', argument: 'corrige le login' });
    assert.equal(ownCommand('/login now'), null, 'a command taking nothing, with something after: Claude Code’s');
    assert.equal(ownCommand('/btw'), null, 'a question is needed');
    assert.equal(ownCommand('/loginx'), null);
    assert.equal(ownCommand('/compact'), null);
  });

  it('offers its own commands before Claude Code’s, which they replace, and only those needing no session without one', () => {
    const named = withOwnCommands([{ name: 'rename' }, { name: 'stats' }, { name: 'compact' }], false, '⌘K').map((c) => c.name);
    assert.ok(named.includes('stats') && named.includes('compact') && !named.includes('rename') && !named.includes('tag'));
    assert.equal(named.filter((name) => name === 'stats').length, 1);
    assert.ok(withOwnCommands([], true, '⌘K').some((c) => c.name === 'tag'));
  });

  it('opens a view of its own for /mcp, /context and /usage typed alone', () => {
    assert.equal(nativeView('/mcp'), 'mcp');
    assert.equal(nativeView(' /context  '), 'context');
    assert.equal(nativeView('/usage'), 'usage');
    assert.equal(nativeView('/mcp add github'), null);
    assert.equal(nativeView('/compact'), null);
  });

  it('keeps what only Claude Code has out of a session on an agent', () => {
    assert.equal(nativeView('/mcp', 'codex'), null);
    assert.equal(ownCommand('/btw why', 'codex'), null);
    assert.equal(ownCommand('/rc', 'gemini'), null);
    assert.deepEqual(ownCommand('/tag front', 'codex'), { name: 'tag', argument: 'front' });
    assert.deepEqual(tuning('/model gpt-6', 'codex'), { model: 'gpt-6' });
    assert.equal(tuning('/effort high', 'codex'), null);
    const names = withOwnCommands([{ name: 'compact' }], true, '⌘K', 'codex').map((c) => c.name);
    assert.ok(names.includes('tag') && names.includes('fork') && !names.includes('btw') && !names.includes('compact'));
    assert.ok(!names.includes('cost') && ['copy', 'export', 'diff', 'plan', 'rename'].every((name) => names.includes(name)));
    assert.equal(ownCommand('/cost', 'codex'), null);
    assert.deepEqual(ownCommand('/cost'), { name: 'cost', argument: '' });
  });

  it('offers an agent\'s own commands as soon as "/" is typed, those named like one of Snowkite\'s hidden by it', () => {
    const own = withOwnCommands([], true, '⌘K', 'custom');
    const agent = [{ name: 'review', description: 'Review the changes' }, { name: 'plan', description: 'Plan before working' }];
    const shown = commandSuggestions(sessionCommands(own, agent), '/').slice(0, 8).map((c) => c.name);
    assert.ok(shown.includes('review'), 'not pushed out by Snowkite\'s own');
    assert.equal(shown.filter((name) => name === 'plan').length, 1);
    assert.equal(sessionCommands(own, agent).find((c) => c.name === 'plan')?.description, own.find((c) => c.name === 'plan')?.description, 'Snowkite\'s /plan wins');
    assert.equal(sessionCommands(own, undefined), own);
  });
});

describe('questionAnswers', () => {
  const single: Question = { question: 'Colour?', header: 'Colour', options: [{ label: 'Red', description: '' }, { label: 'Blue', description: '' }], multiSelect: false };
  const multi: Question = { question: 'Sizes?', header: 'Sizes', options: [{ label: 'S', description: '' }, { label: 'M', description: '' }], multiSelect: true };

  it('maps each question text to the chosen label, labels joined for multiSelect', () => {
    assert.deepEqual(questionAnswers([single, multi], { 'Colour?': ['Blue'], 'Sizes?': ['S', 'M'] }, {}), { 'Colour?': 'Blue', 'Sizes?': 'S, M' });
  });

  it('uses the user\'s own text: instead of the choice for one answer, in addition for several', () => {
    assert.deepEqual(questionAnswers([single, multi], { 'Colour?': ['Red'], 'Sizes?': ['S'] }, { 'Colour?': ' Green ', 'Sizes?': 'XL' }), { 'Colour?': 'Green', 'Sizes?': 'S, XL' });
  });

  it('leaves unanswered questions out', () => {
    assert.deepEqual(questionAnswers([single, multi], {}, { 'Sizes?': '  ' }), {});
  });
});

describe('usage of the subscription', () => {
  it('names the windows and says when they free up, relative to today', () => {
    assert.equal(quotaWindowName('seven_day'), '7 jours');
    assert.equal(quotaWindowName('seven_day_extra_usage'), 'seven day extra usage');
    const now = new Date(2026, 9, 16, 18, 0);
    assert.equal(resetLabel(new Date(2026, 9, 16, 19, 40).getTime() / 1000, now), 'aujourd’hui à 19:40');
    assert.equal(resetLabel(new Date(2026, 9, 17, 8, 0).getTime(), now), 'demain à 08:00');
    assert.equal(resetLabel(new Date(2026, 9, 19, 14, 0).getTime(), now), 'lundi à 14:00');
    assert.equal(resetLabel(new Date(2026, 10, 2, 9, 5).getTime(), now), 'le 2/11 à 09:05');
  });

  it('says how worrying a usage is', () => {
    assert.deepEqual([0.2, 0.75, 0.95].map(usageLevel), ['calm', 'rising', 'high']);
  });
});

describe('search in a thread', async () => {
  const { findAll, fold, foldQuery } = await import('../../shared/search.ts');
  it('ignores capitals and accents, and maps each match back to the original text', () => {
    const { folded, origin } = fold('Élève CAFÉ');
    assert.equal(folded, 'eleve cafe');
    assert.equal(origin.length, folded.length);
    assert.deepEqual(findAll(folded, foldQuery(' café ')), [6]);
    assert.equal(origin[6], 6);
    assert.deepEqual(findAll('aaaa', 'aa'), [0, 2], 'no overlap');
    assert.deepEqual(findAll('abc', ''), []);
  });
});

describe('messages being written', () => {
  const drafts = withPartial(withPartial({}, 's', 'chef', 'Je regarde'), 's', 'toolu_1', 'Je liste');

  it('keeps the text so far, by session and by writer', () => {
    assert.deepEqual(withPartial(drafts, 's', 'chef', 'Je regarde le code'), { s: { chef: 'Je regarde le code', toolu_1: 'Je liste' } });
  });

  it('drops a draft once its message arrives whole, and all of them when the turn ends', () => {
    assert.deepEqual(afterEvent(drafts, 's', { k: 'say', who: 'chef', text: 'Je regarde le code.' }), { s: { toolu_1: 'Je liste' } });
    assert.deepEqual(afterEvent(drafts, 's', { k: 'end', ok: true, text: '', ms: 1 }), {});
    assert.equal(afterEvent(drafts, 's', { k: 'act', who: 'chef', id: 'c', tool: 'Read', detail: '/a' }), drafts, 'unchanged otherwise');
    assert.equal(afterEvent(drafts, 'other', { k: 'end', ok: true, text: '', ms: 1 }), drafts);
    assert.equal(afterEvent(drafts, 's', { k: 'state', state: 'work' }), drafts, 'a waiting session that starts working again');
    assert.deepEqual(afterEvent(drafts, 's', { k: 'state', state: 'closed' }), {});
  });
});

describe('markdown', () => {
  it('gives every code block a copy button, its code escaped', () => {
    const html = mdToHtml('```js\nif (a < b) run();\n```');
    assert.match(html, /^<div class="cp-code"><pre><code class="language-js">if \(a &lt; b\) run\(\);\n<\/code><\/pre><button type="button" class="cp-code__copy" data-copy/);
    assert.ok(!mdToHtml('un `mot`').includes('data-copy'), 'not inline code');
  });

  it('marks the shell blocks that get a Run button, so their code makes room for it', () => {
    assert.match(mdToHtml('```sh\nls\n```', [], { icon: '' }), /^<div class="cp-code" data-runs><pre>/);
    assert.match(mdToHtml('```js\nrun();\n```', [], { icon: '' }), /^<div class="cp-code"><pre>/);
    assert.match(mdToHtml('```sh\nls\n```'), /^<div class="cp-code"><pre>/);
  });

  it('shows the sessions named with "@" and the bare addresses as links', () => {
    const html = mdToHtml('*ok* @Ana Lou voit https://a.example/x?y=1. mail ana@lou.example', ['Ana', 'Ana Lou']);
    assert.match(html, /<em>ok<\/em> <span class="cp-mention"><span class="cp-at">@<\/span>Ana Lou<\/span> voit <a href="https:\/\/a.example\/x\?y=1" target="_blank"/);
    assert.ok(!html.includes('@</span>lou'), 'not an email');
  });

  it('shows the tools with their logo, and the files of a message the user wrote', () => {
    const tools = new Map([['linear', 'linear'], ['mine', 'server']]);
    const html = mdToHtml('vois @linear, @mine et @docs/un_nom_long.md, lou@docs/a.md', [], undefined, { tools, paths: true });
    assert.match(html, /data-is="tool" style="--mention: #7c86f0"><span class="cp-at"><span class="cp-tool-mark" data-mono="true" style='--mark: url\("\/tools\/linear\.svg"\); --mark-ink: #7c86f0'><\/span>@<\/span>linear<\/span>,/);
    assert.ok(html.includes('/tools/server.svg'));
    assert.match(html, /data-is="file" style="[^"]*">.*@<\/span>docs\/un_nom_long\.md<\/span>, lou/);
    assert.equal(html.match(/data-is="file"/g)?.length, 1, 'not inside a word');
    assert.ok(!mdToHtml('@a.ts @linear').includes('data-is'), 'only when asked');
  });
});

describe('side questions', () => {
  it('reads "/btw <question>" and offers /btw among the commands', () => {
    assert.equal(asideQuestion('/btw  où en es-tu ? '), 'où en es-tu ?');
    assert.equal(asideQuestion('/btw'), '');
    assert.equal(asideQuestion('/btwx'), null);
    assert.equal(asideQuestion('dis /btw'), null);
    assert.deepEqual(commandSuggestions(withOwnCommands([], true, '⌘K'), '/bt').map((command) => command.name), ['btw']);
    assert.deepEqual(commandSuggestions(withOwnCommands([{ name: 'btw' }], true, '⌘K'), '/btw').length, 1, 'not twice when Claude Code lists it too');
  });
});

describe('sessions open side by side', () => {
  it('fills the right column, then opens a second, then refuses past six', () => {
    let columns = addTo([['a']], 'b', 2)!;
    columns = addTo(columns, 'c', 2)!;
    assert.deepEqual(columns, [['a', 'b', 'c']]);
    columns = addTo(columns, 'd', 2)!;
    assert.deepEqual(columns, [['a', 'b', 'c'], ['d']]);
    columns = addTo(addTo(columns, 'e', 2)!, 'f', 2)!;
    assert.ok(isFull(columns, 2));
    assert.equal(addTo(columns, 'g', 2), null);
    assert.equal(addTo([['a', 'b', 'c']], 'd', 1), null, 'a window too narrow for a second column');
  });

  it('keeps every window in its column when one closes: only the ones under it move up', () => {
    assert.deepEqual(removeFrom([['a', 'b', 'c'], ['d', 'e']], 'a'), [['b', 'c'], ['d', 'e']]);
    assert.deepEqual(removeFrom([['a'], ['d', 'e']], 'a'), [['d', 'e']], 'an empty column goes');
    assert.deepEqual(addTo([['b', 'c'], ['d', 'e']], 'x', 2), [['b', 'c', 'x'], ['d', 'e']], 'the hole is filled first');
  });

  it('shows a clicked session in the place of the one in use', () => {
    assert.deepEqual(replaceIn([['a', 'b'], ['c']], 'b', 'x'), [['a', 'x'], ['c']]);
  });

  it('gives the keyboard to the window under the one closed, else above, else the other column', () => {
    assert.equal(nextFocus([['a', 'b', 'c']], 'b'), 'c');
    assert.equal(nextFocus([['a', 'b', 'c']], 'c'), 'b');
    assert.equal(nextFocus([['a'], ['d']], 'a'), 'd');
    assert.equal(nextFocus([['a']], 'a'), null);
  });

  it('places the windows: each column shares its height, a window alone takes all of it', () => {
    assert.equal(placement([['a', 'b']]).rows, 2);
    const { rows, slots } = placement([['a', 'b', 'c'], ['d']]);
    assert.equal(rows, 3);
    assert.deepEqual(slots.at(-1), { id: 'd', column: 1, row: 0, span: 3 });
  });

  it('in focus mode, opens the newest on the left, three columns, then splits the first, the second, the third, and refuses past six', () => {
    let columns: string[][] = [];
    for (const id of ['a', 'b', 'c']) columns = addTo(columns, id, 3, FOCUS_TILING)!;
    assert.deepEqual(columns, [['c'], ['b'], ['a']]);
    columns = addTo(columns, 'd', 3, FOCUS_TILING)!;
    assert.deepEqual(columns, [['d', 'c'], ['b'], ['a']]);
    columns = addTo(columns, 'e', 3, FOCUS_TILING)!;
    assert.deepEqual(columns, [['e', 'd'], ['c', 'b'], ['a']]);
    columns = addTo(columns, 'f', 3, FOCUS_TILING)!;
    assert.deepEqual(columns, [['f', 'e'], ['d', 'c'], ['b', 'a']]);
    assert.deepEqual(addTo([['c'], ['b', 'x'], ['a']], 'd', 3, FOCUS_TILING), [['d', 'c'], ['b', 'x'], ['a']], 'a shape set by hand is kept');
    assert.ok(isFull(columns, 3, FOCUS_TILING));
    assert.equal(addTo(columns, 'g', 3, FOCUS_TILING), null);
  });

  it('in focus mode, keeps the columns when one closes or is replaced, and fills a column that went', () => {
    assert.deepEqual(removeFrom([['e', 'd'], ['c', 'b'], ['a']], 'e', FOCUS_TILING), [['d'], ['c', 'b'], ['a']]);
    assert.deepEqual(removeFrom([['d', 'c'], ['b'], ['a']], 'b', FOCUS_TILING), [['d'], ['c'], ['a']]);
    assert.deepEqual(removeFrom([['b'], ['a']], 'b', FOCUS_TILING), [['a']]);
    assert.deepEqual(replaceIn([['f', 'e'], ['d', 'c'], ['b', 'a']], 'c', 'x'), [['f', 'e'], ['d', 'x'], ['b', 'a']]);
    assert.deepEqual(fitColumns([['e', 'd'], ['c', 'b'], ['a']], 2, FOCUS_TILING), [['e', 'd'], ['c', 'b']], 'the oldest close');
    assert.deepEqual(fitColumns([['c', 'b'], ['a']], 3, FOCUS_TILING), [['c'], ['b'], ['a']], 'a wider window spreads them out');
  });

  it('in focus mode, starts from the left and lets a window alone in its column take its height', () => {
    const { rows, slots } = placement([['d', 'c'], ['b'], ['a']], FOCUS_TILING);
    assert.equal(rows, 2);
    assert.deepEqual(slots.find(({ id }) => id === 'd'), { id: 'd', column: 2, row: 0, span: 1 }, 'the first column is the last from the right');
    assert.deepEqual(slots.find(({ id }) => id === 'b'), { id: 'b', column: 1, row: 0, span: 2 });
  });

  it('lays the open windows out again when focus mode comes or goes, closing the ones with no room', () => {
    assert.deepEqual(retile([['a', 'b', 'c'], ['d']], 3, FOCUS_TILING), [['d', 'c'], ['b'], ['a']], 'the last opened first');
    assert.deepEqual(retile([['d', 'c'], ['b'], ['a']], 2), [['a', 'b', 'c'], ['d']], 'and back in the order they were opened');
    assert.deepEqual(retile([['f', 'e'], ['d', 'c'], ['b', 'a']], 1), [['a', 'b', 'c']]);
    assert.equal(maxColumns(1440, FOCUS_TILING), 3, 'three columns beside the list on a laptop');
  });

  it('fits two columns from about 1100px, never more, and closes the one that no longer fits', () => {
    assert.equal(maxColumns(390), 1);
    assert.equal(maxColumns(1100), 1);
    assert.equal(maxColumns(1280), 2);
    assert.equal(maxColumns(3840), 2);
    assert.deepEqual(fitColumns([['a'], ['b']], 1), [['a']]);
  });
});

describe('copying and exporting a conversation', () => {
  const items = [
    { id: 1, kind: 'user', at: 0, text: 'salut', images: [], files: [] },
    { id: 2, kind: 'assistant', at: 0, text: 'premier', author: null, agent: null },
    { id: 3, kind: 'assistant', at: 0, text: 'du sous-agent', author: 'Bob', agent: 'a1' },
    { id: 4, kind: 'assistant', at: 0, text: 'second', author: null, agent: null },
  ] as const satisfies readonly FeedItem[];

  it('copies the session’s own answers from the end, not a sub-agent’s', () => {
    assert.equal(answerFromEnd(items, 1), 'second');
    assert.equal(answerFromEnd(items, 2), 'premier');
    assert.equal(answerFromEnd(items, 3), null);
  });

  it('exports the messages and the answers, each with its time', () => {
    assert.equal(conversationMarkdown(items, { name: 'Iris', folder: '~/app', you: 'Toi', clock: () => '14:02' }),
      '# Iris\n\n~/app\n\n**Toi** · 14:02\n\nsalut\n\n**Iris** · 14:02\n\npremier\n\n**Iris** · 14:02\n\nsecond\n');
  });
});

it('an agent of a pipeline ending its turn does not call the user, its lead and any request do', () => {
  const of = (member?: string) => ({ ...(member ? { team: { runId: 'r', teamId: 't', name: 'Team', member } } : {}) }) as never;
  assert.equal(concernsUser({ session: of('m1'), kind: 'finished' }), false);
  assert.equal(concernsUser({ session: of('m1'), kind: 'question' }), true);
  assert.equal(concernsUser({ session: of('lead'), kind: 'finished' }), true);
  assert.equal(concernsUser({ session: of(), kind: 'finished' }), true);
});

describe('sessionsSignal', () => {
  const item = (kind: 'question' | 'permission' | 'finished' | 'error') => ({ session: session(kind, 'wait'), kind });
  it('puts a question or a permission first, then an error, then a finished turn, then work', () => {
    assert.equal(sessionsSignal([item('finished'), item('error'), item('permission')], true), 'ask');
    assert.equal(sessionsSignal([item('finished'), item('question')], false), 'ask');
    assert.equal(sessionsSignal([item('finished'), item('error')], true), 'error');
    assert.equal(sessionsSignal([item('finished')], true), 'finished');
    assert.equal(sessionsSignal([], true), 'working');
    assert.equal(sessionsSignal([], false), null);
  });
});
