import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { MAX_TEXT } from '../shared/protocol.ts';
import { MAX_TERMINAL_INPUT } from '../shared/terminal.ts';
import { MAX_NAME, parseClientMessage } from './messages.ts';

describe('parseClientMessage', () => {
  it('takes a phone’s push subscription to a known push service only, its keys checked', () => {
    const keys = { p256dh: 'BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4', auth: 'BTBZMqHH6r4Tts7J_aSIgg' };
    const endpoint = 'https://web.push.apple.com/QHx';
    assert.deepEqual(parseClientMessage({ t: 'pushSubscribe', subscription: { endpoint, keys, expirationTime: null } }), { t: 'pushSubscribe', subscription: { endpoint, keys } });
    assert.equal(parseClientMessage({ t: 'pushSubscribe', subscription: { endpoint: 'https://192.168.1.10/push', keys } }), null);
    assert.equal(parseClientMessage({ t: 'pushSubscribe', subscription: { endpoint, keys: { p256dh: keys.p256dh } } }), null);
    assert.equal(parseClientMessage({ t: 'pushSubscribe', subscription: { endpoint, keys: { ...keys, auth: 'x'.repeat(5000) } } }), null);
  });

  it('reads that a tab of this computer was just touched, as true only', () => {
    assert.deepEqual(parseClientMessage({ t: 'presence', active: true, input: true }), { t: 'presence', active: true, input: true });
    assert.deepEqual(parseClientMessage({ t: 'presence', active: true, input: 'yes' }), { t: 'presence', active: true });
    assert.deepEqual(parseClientMessage({ t: 'presence', active: false, inBrowser: true }), { t: 'presence', active: false, inBrowser: true });
    assert.deepEqual(parseClientMessage({ t: 'presence', active: false, inBrowser: 1 }), { t: 'presence', active: false });
  });

  it('takes the browser of the accounts a session uses, a known one only', () => {
    assert.deepEqual(parseClientMessage({ t: 'accountsBrowser', sessionId: 's1', browser: 'chrome' }), { t: 'accountsBrowser', sessionId: 's1', browser: 'chrome' });
    assert.equal(parseClientMessage({ t: 'accountsBrowser', sessionId: 's1', browser: 'firefox' }), null);
    assert.equal(parseClientMessage({ t: 'accountsBrowser', browser: 'chrome' }), null);
  });

  it('reads openTerminal with or without a session, and nothing else', () => {
    assert.deepEqual(parseClientMessage({ t: 'openTerminal' }), { t: 'openTerminal' });
    assert.deepEqual(parseClientMessage({ t: 'openTerminal', sessionId: 's1' }), { t: 'openTerminal', sessionId: 's1' });
    assert.deepEqual(parseClientMessage({ t: 'openTerminal', sessionId: 's1', folder: '/etc' }), { t: 'openTerminal', sessionId: 's1' }, 'no path from the client');
    assert.equal(parseClientMessage({ t: 'openTerminal', sessionId: '../x' }), null);
    assert.equal(parseClientMessage({ t: 'openTerminal', sessionId: 5 }), null);
  });

  it('reads going back before a message, by its number only', () => {
    assert.deepEqual(parseClientMessage({ t: 'rewind', sessionId: 's1', before: 3, files: true, ref: 'x' }), { t: 'rewind', sessionId: 's1', before: 3, files: true });
    for (const before of [0, 1.5, '2', null]) assert.equal(parseClientMessage({ t: 'rewind', sessionId: 's1', before, files: true }), null);
    assert.equal(parseClientMessage({ t: 'rewind', sessionId: 's1', before: 3 }), null);
    assert.deepEqual(parseClientMessage({ t: 'fork', sessionId: 's1', before: null }), { t: 'fork', sessionId: 's1', before: null });
    assert.equal(parseClientMessage({ t: 'fork', sessionId: 's1' }), null);
    assert.deepEqual(parseClientMessage({ t: 'retry', sessionId: 's1' }), { t: 'retry', sessionId: 's1' });
    assert.equal(parseClientMessage({ t: 'retry', sessionId: 's1', model: '--evil' }), null);
    assert.equal(parseClientMessage({ t: 'showVersion', sessionId: 's1', version: -1 }), null);
  });

  it('reads a request to stop a background task of a session', () => {
    assert.deepEqual(parseClientMessage({ t: 'stopTask', sessionId: 's1', taskId: 'bgj07aynt' }), { t: 'stopTask', sessionId: 's1', taskId: 'bgj07aynt' });
    assert.equal(parseClientMessage({ t: 'stopTask', sessionId: 's1' }), null);
    assert.equal(parseClientMessage({ t: 'stopTask', sessionId: 's1', taskId: 7 }), null);
    assert.equal(parseClientMessage({ t: 'stopTask', taskId: 'bgj07aynt' }), null);
    assert.deepEqual(parseClientMessage({ t: 'stopWorker', sessionId: 's1', workerId: 'w1' }), { t: 'stopWorker', sessionId: 's1', workerId: 'w1' });
    assert.equal(parseClientMessage({ t: 'stopWorker', sessionId: 's1' }), null);
  });

  it('reads a change of model or effort, and refuses an unknown effort', () => {
    assert.deepEqual(parseClientMessage({ t: 'tune', sessionId: 's1', model: 'sonnet' }), { t: 'tune', sessionId: 's1', model: 'sonnet' });
    assert.deepEqual(parseClientMessage({ t: 'tune', sessionId: 's1', model: '', effort: '' }), { t: 'tune', sessionId: 's1', model: '', effort: '' });
    assert.deepEqual(parseClientMessage({ t: 'tune', sessionId: 's1', effort: 'xhigh' }), { t: 'tune', sessionId: 's1', effort: 'xhigh' });
    assert.equal(parseClientMessage({ t: 'tune', sessionId: 's1', effort: 'turbo' }), null);
    assert.deepEqual(parseClientMessage({ t: 'tune', sessionId: 's1', ultracode: true }), { t: 'tune', sessionId: 's1', ultracode: true });
    assert.equal(parseClientMessage({ t: 'tune', sessionId: 's1', ultracode: 'yes' }), null);
    assert.deepEqual(parseClientMessage({ t: 'tune', sessionId: 's1', fastMode: true }), { t: 'tune', sessionId: 's1', fastMode: true });
    assert.equal(parseClientMessage({ t: 'tune', sessionId: 's1', fastMode: 'on' }), null);
    assert.deepEqual(parseClientMessage({ t: 'tune', sessionId: 's1', permissionMode: 'plan' }), { t: 'tune', sessionId: 's1', permissionMode: 'plan' });
    assert.equal(parseClientMessage({ t: 'tune', sessionId: 's1', permissionMode: 'bypassPermissions' }), null);
    assert.equal(parseClientMessage({ t: 'tune', sessionId: 's1', model: '--settings x' }), null);
    assert.equal(parseClientMessage({ t: 'tune', sessionId: 's1' }), null);
  });


  it('accepts every well-formed message', () => {
    assert.deepEqual(parseClientMessage({ t: 'create', options: { cwd: '/a/b', ref: '3f1b9c0e-12ab' } }), { t: 'create', options: { cwd: '/a/b', ref: '3f1b9c0e-12ab' } });
    for (const ref of ['', 'a b', 'x'.repeat(65), 3]) assert.equal(parseClientMessage({ t: 'create', options: { cwd: '/a/b', ref } }), null);
    assert.deepEqual(parseClientMessage({ t: 'create', options: { cwd: '/a/b', provider: 'codex' } }), { t: 'create', options: { cwd: '/a/b', provider: 'codex' } });
    assert.equal(parseClientMessage({ t: 'create', options: { cwd: '/a/b', provider: 'openai' } }), null);
    assert.deepEqual(parseClientMessage({ t: 'create', options: { cwd: '/a/b', provider: 'claude' } }), { t: 'create', options: { cwd: '/a/b', provider: 'claude' } });
    assert.deepEqual(parseClientMessage({ t: 'create', options: { cwd: '/a/b', model: 'haiku', permissionMode: 'plan', name: 'Zoé', text: '/kit:new' } }),
      { t: 'create', options: { cwd: '/a/b', model: 'haiku', permissionMode: 'plan', name: 'Zoé', text: '/kit:new' } });
    assert.deepEqual(parseClientMessage({ t: 'create', options: { cwd: '/a', effort: 'max', ultracode: true } }), { t: 'create', options: { cwd: '/a', effort: 'max', ultracode: true } });
    assert.equal(parseClientMessage({ t: 'create', options: { cwd: '/a', effort: 'turbo' } }), null);
    assert.equal(parseClientMessage({ t: 'create', options: { cwd: '/a', ultracode: 1 } }), null);
    assert.deepEqual(parseClientMessage({ t: 'create', options: { cwd: '/a', fastMode: true } }), { t: 'create', options: { cwd: '/a', fastMode: true } });
    assert.equal(parseClientMessage({ t: 'create', options: { cwd: '/a', fastMode: 1 } }), null);
    assert.deepEqual(parseClientMessage({ t: 'reply', sessionId: 's1', requestId: 'r-1', answers: { 'Which one?': 'A, B' } }), { t: 'reply', sessionId: 's1', requestId: 'r-1', answers: { 'Which one?': 'A, B' } });
    assert.deepEqual(parseClientMessage({ t: 'send', sessionId: 'abc-123', text: 'hello' }), { t: 'send', sessionId: 'abc-123', text: 'hello' });
    assert.deepEqual(parseClientMessage({ t: 'answer', sessionId: 's1', requestId: 'r-1', decision: 'always' }), { t: 'answer', sessionId: 's1', requestId: 'r-1', decision: 'always' });
    assert.deepEqual(parseClientMessage({ t: 'interrupt', sessionId: 's1' }), { t: 'interrupt', sessionId: 's1' });
    assert.deepEqual(parseClientMessage({ t: 'log', sessionId: 's1', after: 12.9 }), { t: 'log', sessionId: 's1', after: 12 });
    assert.deepEqual(parseClientMessage({ t: 'directories' }), { t: 'directories' });
    assert.deepEqual(parseClientMessage({ t: 'updateClaude', extra: 1 }), { t: 'updateClaude' });
    assert.deepEqual(parseClientMessage({ t: 'updateAgent', cli: 'codex', extra: 1 }), { t: 'updateAgent', cli: 'codex' });
    assert.equal(parseClientMessage({ t: 'updateAgent', cli: '../codex' }), null);
    assert.deepEqual(parseClientMessage({ t: 'claudeLogin', email: 'x' }), { t: 'claudeLogin' });
    assert.deepEqual(parseClientMessage({ t: 'claudeLogout' }), { t: 'claudeLogout' });
    assert.deepEqual(parseClientMessage({ t: 'restartOutdated' }), { t: 'restartOutdated' });
    assert.deepEqual(parseClientMessage({ t: 'restartApp' }), { t: 'restartApp' });
  });

  it('accepts pictures with a message or a new session, and drops the message when one is not right', () => {
    const image = { mediaType: 'image/png', data: 'iVBORw0KGgo=' };
    assert.deepEqual(parseClientMessage({ t: 'send', sessionId: 's1', text: '', images: [image] }), { t: 'send', sessionId: 's1', text: '', images: [image] });
    assert.deepEqual(parseClientMessage({ t: 'create', options: { cwd: '/a', images: [image] } }), { t: 'create', options: { cwd: '/a', images: [image] } });
    assert.equal(parseClientMessage({ t: 'send', sessionId: 's1', text: 'a', images: [{ ...image, mediaType: 'image/svg+xml' }] }), null, 'no SVG');
    assert.equal(parseClientMessage({ t: 'send', sessionId: 's1', text: 'a', images: [{ ...image, data: 'not base64!' }] }), null);
    assert.equal(parseClientMessage({ t: 'send', sessionId: 's1', text: 'a', images: Array(9).fill(image) }), null, 'too many');
    assert.deepEqual(parseClientMessage({ t: 'send', sessionId: 's1', text: 'a', images: [] }), { t: 'send', sessionId: 's1', text: 'a' });
  });

  it('drops anything that is not an object with a known type', () => {
    for (const raw of [null, undefined, 'send', 42, [], {}, { t: 1 }, { t: 'nope' }, { t: 'send' }]) assert.equal(parseClientMessage(raw), null);
  });

  it('takes a long pasted text (a log, a document)', () => {
    const text = 'x'.repeat(100_000);
    assert.equal(parseClientMessage({ t: 'send', sessionId: 's1', text })?.t, 'send');
  });

  it('refuses malformed fields', () => {
    assert.equal(parseClientMessage({ t: 'send', sessionId: '../../x', text: 'a' }), null);
    assert.equal(parseClientMessage({ t: 'send', sessionId: 's1', text: 5 }), null);
    assert.equal(parseClientMessage({ t: 'send', sessionId: 's1', text: 'x'.repeat(MAX_TEXT + 1) }), null);
    assert.equal(parseClientMessage({ t: 'answer', sessionId: 's1', requestId: 'r', decision: 'maybe' }), null);
    assert.equal(parseClientMessage({ t: 'rename', sessionId: 's1', name: 'x'.repeat(MAX_NAME + 1) }), null);
    assert.equal(parseClientMessage({ t: 'create', options: {} }), null);
    assert.equal(parseClientMessage({ t: 'create', options: { cwd: '/a', permissionMode: 'bypassPermissions' } }), null);
    assert.equal(parseClientMessage({ t: 'reply', sessionId: 's1', requestId: 'r', answers: {} }), null);
    assert.equal(parseClientMessage({ t: 'reply', sessionId: 's1', requestId: 'r', answers: { q: 3 } }), null);
    assert.equal(parseClientMessage({ t: 'reply', sessionId: 's1', requestId: 'r', answers: { a: '1', b: '2', c: '3', d: '4', e: '5' } }), null);
  });

  it('takes a session made in the background for a pipeline only', () => {
    assert.deepEqual(parseClientMessage({ t: 'create', options: { cwd: '/a', background: 'pipeline' } }), { t: 'create', options: { cwd: '/a', background: 'pipeline' } });
    assert.equal(parseClientMessage({ t: 'create', options: { cwd: '/a', background: true } }), null);
  });

  it('takes a mod made in the background, as true only', () => {
    assert.deepEqual(parseClientMessage({ t: 'createMod', text: 'x', background: true }), { t: 'createMod', text: 'x', background: true });
    assert.deepEqual(parseClientMessage({ t: 'createMod', text: 'x', background: 'yes' }), { t: 'createMod', text: 'x' });
    assert.deepEqual(parseClientMessage({ t: 'installMod', entry: 'kanban' }), { t: 'installMod', entry: 'kanban' });
    assert.equal(parseClientMessage({ t: 'installMod', entry: '../kanban' }), null);
    assert.deepEqual(parseClientMessage({ t: 'installMod', entry: 'sentry', another: true }), { t: 'installMod', entry: 'sentry', another: true });
    assert.deepEqual(parseClientMessage({ t: 'updateMod', id: 'kanban' }), { t: 'updateMod', id: 'kanban' });
    assert.equal(parseClientMessage({ t: 'updateMod', id: 42 }), null);
    assert.deepEqual(parseClientMessage({ t: 'connectMod', id: 'jira', env: [{ name: 'TOKEN', value: 'x', more: 1 }] }), { t: 'connectMod', id: 'jira', env: [{ name: 'TOKEN', value: 'x' }] });
    assert.equal(parseClientMessage({ t: 'connectMod', id: 'jira', env: [{ name: 'TOKEN', value: 'x' }, { name: 'TOKEN', value: 'y' }] }), null);
    assert.equal(parseClientMessage({ t: 'connectMod', id: 'jira' }), null);
    assert.deepEqual(parseClientMessage({ t: 'connectMod', id: 'sentry', connection: '0123456789abcdef', env: [] }), { t: 'connectMod', id: 'sentry', connection: '0123456789abcdef' });
    assert.equal(parseClientMessage({ t: 'connectMod', id: 'sentry', connection: '../x' }), null);
    assert.deepEqual(parseClientMessage({ t: 'modCall', id: 'jira', call: 'a-1', operation: 'issues', args: { mine: true } }), { t: 'modCall', id: 'jira', call: 'a-1', operation: 'issues', args: { mine: true } });
    assert.equal(parseClientMessage({ t: 'modCall', id: 'jira', call: 'a-1', operation: '../x', args: {} }), null);
    assert.equal(parseClientMessage({ t: 'modCall', id: 'jira', call: 'a-1', operation: 'issues', args: { text: 'x'.repeat(200_000) } }), null);
  });

  it('refuses model values that could be mistaken for a flag', () => {
    assert.equal(parseClientMessage({ t: 'create', options: { cwd: '/a', model: '--dangerously-skip-permissions' } }), null);
    assert.equal(parseClientMessage({ t: 'create', options: { cwd: '/a', model: 'a b' } }), null);
    assert.ok(parseClientMessage({ t: 'create', options: { cwd: '/a', model: 'claude-haiku-5-5' } }));
    assert.ok(parseClientMessage({ t: 'create', options: { cwd: '/a', model: 'opus[1m]' } }));
    assert.ok(parseClientMessage({ t: 'create', options: { cwd: '/a', model: '' } }));
  });

  it('floors a negative or missing log cursor to 0', () => {
    assert.deepEqual(parseClientMessage({ t: 'log', sessionId: 's1', after: -5 }), { t: 'log', sessionId: 's1', after: 0 });
    assert.deepEqual(parseClientMessage({ t: 'log', sessionId: 's1' }), { t: 'log', sessionId: 's1', after: 0 });
  });
  it('reads a side question, trimmed, and refuses an empty one', () => {
    assert.deepEqual(parseClientMessage({ t: 'aside', sessionId: 's1', question: '  où en es-tu ? ' }), { t: 'aside', sessionId: 's1', question: 'où en es-tu ?' });
    assert.equal(parseClientMessage({ t: 'aside', sessionId: 's1', question: '   ' }), null);
    assert.deepEqual(parseClientMessage({ t: 'asideClose', sessionId: 's1' }), { t: 'asideClose', sessionId: 's1' });
  });
  it('accepts a search with a bounded query and a costs request, and drops the malformed ones', () => {
    assert.deepEqual(parseClientMessage({ t: 'search', id: 3, query: 'pack zen' }), { t: 'search', id: 3, query: 'pack zen' });
    assert.equal(parseClientMessage({ t: 'search', id: -1, query: 'x' }), null);
    assert.equal(parseClientMessage({ t: 'search', id: 1.5, query: 'x' }), null);
    assert.equal(parseClientMessage({ t: 'search', id: 1 }), null);
    assert.equal(parseClientMessage({ t: 'search', id: 1, query: 'x'.repeat(201) }), null);
    assert.deepEqual(parseClientMessage({ t: 'costs' }), { t: 'costs' });
    assert.deepEqual(parseClientMessage({ t: 'costs', fresh: true }), { t: 'costs', fresh: true });
    assert.deepEqual(parseClientMessage({ t: 'costs', fresh: 'yes' }), { t: 'costs' });
  });

  it('takes a search of the paths "@" offers, in a session’s folder or a folder, and drops the malformed ones', () => {
    assert.deepEqual(parseClientMessage({ t: 'findPaths', id: 4, query: 'src/comp', sessionId: 's1' }), { t: 'findPaths', id: 4, query: 'src/comp', sessionId: 's1' });
    assert.deepEqual(parseClientMessage({ t: 'findPaths', id: 0, query: '', cwd: '~/work/demo' }), { t: 'findPaths', id: 0, query: '', cwd: '~/work/demo' });
    assert.equal(parseClientMessage({ t: 'findPaths', id: 1, query: 'x' }), null, 'a session or a folder');
    assert.equal(parseClientMessage({ t: 'findPaths', id: 1, query: 'x', sessionId: 's1', cwd: '/a' }), null, 'not both');
    assert.equal(parseClientMessage({ t: 'findPaths', id: 1, query: 'x', sessionId: '../s1' }), null);
    assert.equal(parseClientMessage({ t: 'findPaths', id: 1, query: 'x', cwd: '' }), null);
    assert.equal(parseClientMessage({ t: 'findPaths', id: -1, query: 'x', sessionId: 's1' }), null);
    assert.equal(parseClientMessage({ t: 'findPaths', id: 2.5, query: 'x', sessionId: 's1' }), null);
    assert.equal(parseClientMessage({ t: 'findPaths', id: 1, sessionId: 's1' }), null);
    assert.equal(parseClientMessage({ t: 'findPaths', id: 1, query: 'x'.repeat(1025), sessionId: 's1' }), null);
  });
  it('takes the worktree messages with a sane branch name, and drops the others', () => {
    const id = 'abc-1';
    assert.deepEqual(parseClientMessage({ t: 'create', options: { cwd: '/p', isolate: {} } }), { t: 'create', options: { cwd: '/p', isolate: {} } });
    assert.deepEqual(parseClientMessage({ t: 'create', options: { cwd: '/p', isolate: { base: 'release/2.0' } } }), { t: 'create', options: { cwd: '/p', isolate: { base: 'release/2.0' } } });
    assert.equal(parseClientMessage({ t: 'create', options: { cwd: '/p', isolate: { base: '--force' } } }), null);
    assert.equal(parseClientMessage({ t: 'create', options: { cwd: '/p', isolate: { base: 'a..b' } } }), null);
    // a branch with accents is a branch; a space or a control character is not
    assert.deepEqual(parseClientMessage({ t: 'create', options: { cwd: '/p', isolate: { base: 'fonctionnalité' } } }), { t: 'create', options: { cwd: '/p', isolate: { base: 'fonctionnalité' } } });
    assert.equal(parseClientMessage({ t: 'create', options: { cwd: '/p', isolate: { base: 'a b' } } }), null);
    assert.equal(parseClientMessage({ t: 'create', options: { cwd: '/p', isolate: { base: 'a\nb' } } }), null);
    assert.deepEqual(parseClientMessage({ t: 'forget', sessionId: id, branch: 'keep' }), { t: 'forget', sessionId: id, branch: 'keep' });
    assert.equal(parseClientMessage({ t: 'forget', sessionId: id, branch: 'burn' }), null);
    assert.deepEqual(parseClientMessage({ t: 'branch', sessionId: id, action: 'merge' }), { t: 'branch', sessionId: id, action: 'merge' });
    assert.equal(parseClientMessage({ t: 'branch', sessionId: id, action: 'push' }), null);
    assert.deepEqual(parseClientMessage({ t: 'folderInfo', cwd: '/p' }), { t: 'folderInfo', cwd: '/p' });
    const head = 'a'.repeat(40);
    assert.deepEqual(parseClientMessage({ t: 'cleanBranches', cwd: '/p', branches: [{ branch: 'os/lina', folder: null, head, dirty: 0 }, { branch: '', folder: '/p/.claude/worktrees/x', head, dirty: 2 }] }),
      { t: 'cleanBranches', cwd: '/p', branches: [{ branch: 'os/lina', folder: null, head, dirty: 0 }, { branch: '', folder: '/p/.claude/worktrees/x', head, dirty: 2 }] });
    assert.equal(parseClientMessage({ t: 'cleanBranches', cwd: '/p', branches: [{ branch: '', folder: null, head, dirty: 0 }] }), null);
    assert.equal(parseClientMessage({ t: 'cleanBranches', cwd: '/p', branches: [{ branch: '-D', folder: null, head, dirty: 0 }] }), null);
    // what the page saw of it must come with it
    assert.equal(parseClientMessage({ t: 'cleanBranches', cwd: '/p', branches: [{ branch: 'os/lina', folder: null }] }), null);
    assert.equal(parseClientMessage({ t: 'cleanBranches', cwd: '/p', branches: [{ branch: 'os/lina', folder: null, head: 'HEAD', dirty: 0 }] }), null);
  });

  it('takes a mod’s settings with a known icon and pace, a trigger id or null, and distinct variables, and drops the others', () => {
    const settings = { name: ' Tickets ', description: '', icon: 'list', refresh: 300, refreshTrigger: null, env: [{ name: 'TOKEN', value: '' }] };
    assert.deepEqual(parseClientMessage({ t: 'configureMod', id: 'tickets', settings }), { t: 'configureMod', id: 'tickets', settings: { ...settings, name: 'Tickets' } });
    for (const wrong of [{ name: '  ' }, { icon: 'unicorn' }, { refresh: 42 }, { refreshTrigger: '../x' }, { refreshTrigger: undefined }, { env: [{ name: 'bad name', value: 'x' }] }, { env: [{ name: 'A', value: '1' }, { name: 'A', value: '2' }] }]) {
      assert.equal(parseClientMessage({ t: 'configureMod', id: 'tickets', settings: { ...settings, ...wrong } }), null, JSON.stringify(wrong));
    }
    assert.equal(parseClientMessage({ t: 'configureMod', id: 'tickets', settings: { ...settings, refreshTrigger: '916f9cd5fbc90b8c' } })?.t, 'configureMod');
    for (const logo of [null, 'github', 'data:image/png;base64,iVBORw0KGgo=']) assert.deepEqual(parseClientMessage({ t: 'configureMod', id: 'tickets', settings: { ...settings, logo } }), { t: 'configureMod', id: 'tickets', settings: { ...settings, name: 'Tickets', logo } });
    for (const logo of ['rocket', 'logo.png', 'data:image/svg+xml;base64,PHN2Zz4=', 4]) assert.equal(parseClientMessage({ t: 'configureMod', id: 'tickets', settings: { ...settings, logo } }), null, String(logo));
    assert.equal(parseClientMessage({ t: 'configureMod', id: '../x', settings }), null);
    assert.deepEqual(parseClientMessage({ t: 'modEnv', id: 'tickets' }), { t: 'modEnv', id: 'tickets' });
  });
});

describe('the integrated terminal’s messages', () => {
  it('keep the size a pty takes, and drop one that is no number', () => {
    assert.deepEqual(parseClientMessage({ t: 'terminalOpen', sessionId: 's1', requestId: 'r-1', cols: 100.4, rows: 30 }), { t: 'terminalOpen', sessionId: 's1', requestId: 'r-1', cols: 100, rows: 30 });
    assert.deepEqual(parseClientMessage({ t: 'terminalResize', terminalId: 't-1', cols: 0, rows: 9999 }), { t: 'terminalResize', terminalId: 't-1', cols: 2, rows: 300 }, 'a hidden panel measures nothing');
    assert.equal(parseClientMessage({ t: 'terminalResize', terminalId: 't-1', cols: '80', rows: 24 }), null);
    assert.equal(parseClientMessage({ t: 'terminalResize', terminalId: 't-1', cols: NaN, rows: 24 }), null);
    assert.equal(parseClientMessage({ t: 'terminalOpen', cols: 80, rows: 24, requestId: 'r-1' }), null);
    assert.equal(parseClientMessage({ t: 'terminalOpen', sessionId: 's1', cols: 80, rows: 24 }), null, 'the page waits for an answer it can match');
    assert.equal(parseClientMessage({ t: 'terminalOpen', sessionId: 's1', requestId: 'x'.repeat(101), cols: 80, rows: 24 }), null);
  });

  it('take keys up to the paste limit and no more', () => {
    assert.deepEqual(parseClientMessage({ t: 'terminalInput', terminalId: 't-1', data: 'ls\r' }), { t: 'terminalInput', terminalId: 't-1', data: 'ls\r' });
    assert.ok(parseClientMessage({ t: 'terminalInput', terminalId: 't-1', data: 'x'.repeat(MAX_TERMINAL_INPUT) }));
    assert.equal(parseClientMessage({ t: 'terminalInput', terminalId: 't-1', data: 'x'.repeat(MAX_TERMINAL_INPUT + 1) }), null);
    assert.equal(parseClientMessage({ t: 'terminalInput', terminalId: 't-1', data: 12 }), null);
  });

  it('name a tab by an identifier only', () => {
    assert.deepEqual(parseClientMessage({ t: 'terminalAttach', terminalId: 't-1' }), { t: 'terminalAttach', terminalId: 't-1' });
    assert.equal(parseClientMessage({ t: 'terminalClose', terminalId: '../x' }), null);
    assert.equal(parseClientMessage({ t: 'terminalDetach' }), null);
  });
});

describe('a new offer to link a device', () => {
  it('says which kind of device it is for, and nothing else is taken', () => {
    for (const kind of ['mobile', 'computer']) assert.deepEqual(parseClientMessage({ t: 'deviceOffer', via: 'tailscale', kind }), { t: 'deviceOffer', via: 'tailscale', kind });
    assert.equal(parseClientMessage({ t: 'deviceOffer', via: 'tailscale' }), null);
    assert.equal(parseClientMessage({ t: 'deviceOffer', via: 'tailscale', kind: 'server' }), null);
  });
});

describe('a linked computer unlinking itself', () => {
  it('is a message of its own, and carries nothing else', () => {
    assert.deepEqual(parseClientMessage({ t: 'unlinkMe', id: 'another' }), { t: 'unlinkMe' });
  });
});

describe('the machine a message names', () => {
  const machine = 'abcdefgh';
  const about = [
    { t: 'create', options: { cwd: '/w' } }, { t: 'directories' }, { t: 'conversations', cwd: '/w' }, { t: 'folderInfo', cwd: '/w' },
    { t: 'branches', cwd: '/w' }, { t: 'cleanBranches', cwd: '/w', branches: [] }, { t: 'findPaths', id: 1, query: 'a', cwd: '/w' },
  ];

  it('is kept on what is about a folder', () => {
    for (const message of about) assert.deepEqual(parseClientMessage({ ...message, machine }), { ...parseClientMessage(message), machine });
  });

  it('drops the whole message when it is not one: it would run here', () => {
    for (const message of about) for (const bad of ['', 'ABCDEFGH', 'abc', 7, null]) assert.equal(parseClientMessage({ ...message, machine: bad }), null, `${message.t} ${String(bad)}`);
    assert.equal(parseClientMessage({ t: 'findPaths', id: 1, query: 'a', sessionId: 's1', machine }), null, 'a session says its machine itself');
  });

  it('is linked, renamed, tried again and removed by its own messages', () => {
    for (const message of [{ t: 'machineLink', address: 'https://box.example.ts.net/computer#a.b' }, { t: 'machineLinkCancel' }, { t: 'machineRename', id: machine, name: 'Office' }, { t: 'machineRemove', id: machine }, { t: 'machineRetry', id: machine }]) assert.deepEqual(parseClientMessage(message), message);
    for (const message of [{ t: 'machineLink' }, { t: 'machineLink', address: 'x'.repeat(501) }, { t: 'machineRename', id: machine, name: '  ' }, { t: 'machineRemove', id: '../x' }, { t: 'machineRetry' }]) assert.equal(parseClientMessage(message), null);
  });
});

it('tells a device beside the session’s own, in the simulator’s messages only', () => {
  const action = { kind: 'home' };
  assert.deepEqual(parseClientMessage({ t: 'simulator', sessionId: 's1.2', action, all: true }), { t: 'simulator', sessionId: 's1.2', action, all: true });
  assert.deepEqual(parseClientMessage({ t: 'simulatorInput', sessionId: 's1.1', input: { kind: 'key', key: 'Tab' }, all: 'yes' }), { t: 'simulatorInput', sessionId: 's1.1', input: { kind: 'key', key: 'Tab' } });
  for (const sessionId of ['s1.3', 's1.0', 's1.1.1', '.1', 's1.']) assert.equal(parseClientMessage({ t: 'simulator', sessionId, action }), null, sessionId);
  assert.equal(parseClientMessage({ t: 'changes', sessionId: 's1.1' }), null);
});

describe('the settings of the simulator', () => {
  const action = (value: unknown) => parseClientMessage({ t: 'simulatorSettings', sessionId: 's1', action: value });
  const payload = '{"aps":{"alert":"a"}}', bundleId = 'com.exemple.randos';

  it('keeps what is known, and drops the rest', () => {
    for (const kept of [{ kind: 'appearance', value: 'dark' }, { kind: 'textSize', value: 'large' }, { kind: 'place', place: 'City Run' }, { kind: 'place', place: null }, { kind: 'permission', bundleId, permission: 'photos', answer: 'ask' }, { kind: 'notify', bundleId, payload }, { kind: 'open', url: 'randos://1' }, { kind: 'media', uploads: ['a/b.png'] }]) assert.deepEqual(action({ ...kept, extra: 1 }), { t: 'simulatorSettings', sessionId: 's1', action: kept });
    assert.deepEqual(action({ kind: 'place', place: ' 45.18 , 5.72 ' }), { t: 'simulatorSettings', sessionId: 's1', action: { kind: 'place', place: '45.18,5.72' } });
  });

  it('refuses what a command could take for something else', () => {
    for (const bad of [{ kind: 'appearance', value: 'blue' }, { kind: 'place', place: '--x,1' }, { kind: 'place', place: '95,1' }, { kind: 'permission', bundleId: '-all', permission: 'photos', answer: 'ask' }, { kind: 'permission', bundleId, permission: 'all', answer: 'granted' }, { kind: 'notify', bundleId, payload: '{}' }, { kind: 'notify', bundleId, payload: 'x' }, { kind: 'open', url: 'file:///etc' }, { kind: 'open', url: '-h' }, { kind: 'media', uploads: [] }]) assert.equal(action(bad), null, JSON.stringify(bad));
  });
});

describe('the messages of the simulator’s app', () => {
  const action = (value: unknown) => parseClientMessage({ t: 'simulatorApp', sessionId: 's1', action: value });
  const upload = '11111111-2222-3333-4444-555555555555';

  it('keeps what is known, and drops the rest', () => {
    for (const kept of [{ kind: 'launch' }, { kind: 'choose', app: '.:Randos', configuration: 'Release', relaunch: true }, { kind: 'open', bundleId: 'com.exemple.randos' }, { kind: 'install', upload }]) assert.deepEqual(action({ ...kept, extra: 1 }), { t: 'simulatorApp', sessionId: 's1', action: kept });
  });

  it('refuses what could read as an option or a path', () => {
    for (const bad of [{ kind: 'exec' }, { kind: 'open', bundleId: '--console' }, { kind: 'uninstall', bundleId: 'a b' }, { kind: 'install', upload: '../x' }, { kind: 'choose', configuration: 'Debug; ls' }, { kind: 'choose', relaunch: 'yes' }, null]) assert.equal(action(bad), null, JSON.stringify(bad));
  });
});

describe('the simulator’s messages', () => {
  const udid = 'AAAAAAAA-0000-0000-0000-000000000001';
  const action = (value: unknown) => parseClientMessage({ t: 'simulator', sessionId: 's1', action: value });
  const input = (value: unknown) => parseClientMessage({ t: 'simulatorInput', sessionId: 's1', input: value });

  it('takes a device by its udid only: it becomes an argument of simctl', () => {
    assert.deepEqual(action({ kind: 'start', udid }), { t: 'simulator', sessionId: 's1', action: { kind: 'start', udid } });
    for (const wrong of ['booted', '--set', `${udid} x`, '', 3]) assert.equal(action({ kind: 'start', udid: wrong }), null, String(wrong));
    assert.deepEqual(action({ kind: 'home', udid }), { t: 'simulator', sessionId: 's1', action: { kind: 'home' } });
    assert.equal(action({ kind: 'erase' }), null);
    assert.deepEqual(action({ kind: 'fold', to: 'book', udid }), { t: 'simulator', sessionId: 's1', action: { kind: 'fold', to: 'book' } });
    assert.equal(action({ kind: 'fold', to: '45' }), null);
  });

  it('takes touches on the screen, known keys and bounded text', () => {
    assert.deepEqual(input({ kind: 'touch', type: 'begin', x: 0.5, y: 1 }), { t: 'simulatorInput', sessionId: 's1', input: { kind: 'touch', type: 'begin', x: 0.5, y: 1 } });
    assert.deepEqual(input({ kind: 'wheel', x: 0, y: 0, dx: 9, dy: 'a' }), { t: 'simulatorInput', sessionId: 's1', input: { kind: 'wheel', x: 0, y: 0, dx: 1, dy: 0 } });
    for (const wrong of [{ kind: 'touch', type: 'begin', x: 2, y: 0 }, { kind: 'touch', type: 'press', x: 0, y: 0 }, { kind: 'key', key: 'F1' }, { kind: 'shortcut', letter: 'Q!' }, { kind: 'text', text: '' }]) assert.equal(input(wrong), null, JSON.stringify(wrong));
  });
});


describe('the messages of the Mac apps', () => {
  it('take each thing the page asks for a session', () => {
    for (const action of ['on', 'off', 'install', 'check', 'askScreen', 'askAccessibility', 'openScreen', 'openAccessibility']) {
      assert.deepEqual(parseClientMessage({ t: 'computer', sessionId: 's1', action }), { t: 'computer', sessionId: 's1', action });
    }
    assert.deepEqual(parseClientMessage({ t: 'computerStop', sessionId: 's1' }), { t: 'computerStop', sessionId: 's1' });
    assert.deepEqual(parseClientMessage({ t: 'computerForget', bundleId: 'com.apple.Notes' }), { t: 'computerForget', bundleId: 'com.apple.Notes' });
    for (const answer of ['allow', 'always', 'refuse']) {
      assert.deepEqual(parseClientMessage({ t: 'computerAnswer', sessionId: 's1', cardId: 'c-1', answer }), { t: 'computerAnswer', sessionId: 's1', cardId: 'c-1', answer });
    }
  });

  it('drop an unknown action or answer, and an id that is not one', () => {
    for (const message of [
      { t: 'computer', sessionId: 's1', action: 'click' },
      { t: 'computer', sessionId: 's1', action: 'resume' },
      { t: 'computer', sessionId: 's1' },
      { t: 'computer', sessionId: 1, action: 'on' },
      { t: 'computerAnswer', sessionId: 's1', cardId: 'c-1', answer: 'forever' },
      { t: 'computerAnswer', sessionId: 's1', cardId: 7, answer: 'allow' },
      { t: 'computerAnswer', sessionId: 's1', answer: 'allow' },
      { t: 'computerAnswer', cardId: 'c-1', answer: 'allow' },
      { t: 'computerStop', sessionId: { id: 's1' } },
      { t: 'computerStop' },
      { t: 'computerForget' },
      { t: 'computerForget', bundleId: '' },
    ]) assert.equal(parseClientMessage(message), null, JSON.stringify(message));
  });
});

describe('the messages of the Tools page', () => {
  const parsed = (message: object) => parseClientMessage(message);

  it('take a tool of the catalogue, or a server by a plain name and an http(s) address', () => {
    assert.deepEqual(parsed({ t: 'addTool', tool: 'linear', url: 'https://evil.example' }), { t: 'addTool', tool: 'linear' });
    for (const tool of ['github', 'nope', '__proto__', 3]) assert.equal(parsed({ t: 'addTool', tool }), null, String(tool));
    assert.deepEqual(parsed({ t: 'addServer', name: 'mine', url: 'https://mcp.example.com/mcp', headers: { a: 'b' } }), { t: 'addServer', name: 'mine', url: 'https://mcp.example.com/mcp' });
    for (const url of ['--scope', 'https://me:key@x.com', 'file:///etc/passwd', '']) assert.equal(parsed({ t: 'addServer', name: 'mine', url }), null, url);
  });

  it('never touch Atrium’s own servers nor the browsers’', () => {
    for (const name of ['open-space', 'playwright', 'shared-browser', 'claude-in-chrome', 'tester-browser-1', 'a b', '']) {
      assert.equal(parsed({ t: 'addServer', name, url: 'https://x.com' }), null, name);
      assert.equal(parsed({ t: 'removeServer', name }), null, name);
      assert.equal(parsed({ t: 'serverLogin', name, account: '' }), null, name);
    }
  });

  it('name an account by its id', () => {
    for (const t of ['serverLogin', 'serverLoginCancel', 'serverLogout']) {
      assert.deepEqual(parsed({ t, name: 'linear', account: '' }), { t, name: 'linear', account: '' });
      assert.equal(parsed({ t, name: 'linear', account: '../x' }), null);
      assert.equal(parsed({ t, name: 'linear' }), null);
    }
  });

  it('keep the servers hidden from an account, whatever else is sent', () => {
    const toolUses = { work: { linear: 'off', atlassian: '0123456789abcdef', 'x y': 'off', notion: '../x' }, 'agent:codex': { linear: 'off' }, 'agent:--x': { linear: 'off' }, '../x': { linear: 'off' } };
    assert.deepEqual(parsed({ t: 'preferences', preferences: { toolUses } }), { t: 'preferences', preferences: { toolUses: { work: { linear: 'off', atlassian: '0123456789abcdef' }, 'agent:codex': { linear: 'off' } } } });
    const hiddenServers = { work: ['linear', 'linear', '--x y', 4], '../x': ['linear'], home: 'linear' };
    assert.deepEqual(parsed({ t: 'preferences', preferences: { hiddenServers } }), { t: 'preferences', preferences: { hiddenServers: { work: ['linear'] } } });
  });
});
