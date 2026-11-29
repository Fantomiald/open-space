import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import type { DaemonSession, HubFrame, MachineFacts } from '../shared/agent-protocol.ts';
import { buildClaudeArgs, type ExitInfo, type LaunchOptions } from './claude-process.ts';
import type { Json } from './json.ts';
import type { SessionFrame } from './machine-link.ts';
import { attachRemote, type RemoteLink, spawnRemote } from './remote-process.ts';

const SID = '0b6f2c1e-5d4a-4f3b-9c2d-1a2b3c4d5e6f';

/** The link as a remote process sees it: what it sent, and the daemon's frames and welcomes played by the test. */
function scriptedLink() {
  let listener: ((frame: SessionFrame) => void) | undefined;
  const welcomes = new Set<(sessions: DaemonSession[], facts: MachineFacts) => void>();
  const state = { online: true, sent: [] as HubFrame[] };
  const link: RemoteLink = {
    listen: (_sid, each) => { listener = each; return () => { listener = undefined; }; },
    onWelcome: (each) => { welcomes.add(each); return () => welcomes.delete(each); },
    send: (frame) => { if (!state.online) return false; state.sent.push(frame); return true; },
    known: () => undefined,
  };
  return {
    link, state,
    msg: (seq: number, message: Json, again = false) => listener?.({ t: 'msg', sid: SID, seq, line: JSON.stringify(message), ...(again ? { again: true } : {}) }),
    exit: (frame: Partial<Extract<SessionFrame, { t: 'exit' }>> = {}) => listener?.({ t: 'exit', sid: SID, seq: 0, code: 0, signal: null, stderr: '', ...frame }),
    welcome: (sessions: DaemonSession[]) => { for (const each of welcomes) each(sessions, {} as MachineFacts); },
  };
}

function recorder() {
  const messages: Json[] = [];
  const exits: ExitInfo[] = [];
  return { messages, exits, handlers: { onMessage: (message: Json) => messages.push(message), onExit: (info: ExitInfo) => exits.push(info) } };
}

const launch: LaunchOptions = { cwd: '/home/pi/code', sessionId: SID, resume: false, model: '', permissionMode: 'auto', name: 'Ada', promptSuggestions: true, env: { OS_SECRET_URL: 'http://127.0.0.1:41234/x' } };
const pause = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

describe('a session on a remote machine', () => {
  it('starts with the same arguments and variables as a local process', () => {
    const daemon = scriptedLink();
    spawnRemote(daemon.link, launch, recorder().handlers, 600_000);
    assert.deepEqual(daemon.state.sent, [{
      t: 'spawn', sid: SID, args: buildClaudeArgs(launch), cwd: '/home/pi/code', idleMs: 600_000,
      env: { OS_SECRET_URL: 'http://127.0.0.1:41234/x', CLAUDE_CODE_ATTACHMENTS_BY_PATH: '1', CLAUDE_CODE_ENABLE_PROMPT_SUGGESTION: '1' },
    }]);
  });

  it('ends at once, as a process that cannot start, when the machine is not connected', async () => {
    const daemon = scriptedLink();
    daemon.state.online = false;
    const seen = recorder();
    const remote = spawnRemote(daemon.link, launch, seen.handlers, 0);
    await pause(0);
    assert.equal(seen.exits.length, 1);
    assert.equal(remote.alive, false);
  });

  it('hands on each journaled line once, live partials and control requests asked again always', () => {
    const daemon = scriptedLink();
    const seen = recorder();
    const remote = attachRemote(daemon.link, SID, 1, seen.handlers);
    daemon.msg(1, { n: 1 });
    daemon.msg(2, { n: 2 });
    daemon.msg(0, { type: 'stream_event' });
    daemon.msg(2, { n: 2 });
    daemon.msg(3, { n: 3 });
    daemon.msg(2, { type: 'control_request', request_id: 'ask' }, true);
    assert.deepEqual(seen.messages, [{ n: 2 }, { type: 'stream_event' }, { n: 3 }, { type: 'control_request', request_id: 'ask' }]);
    assert.equal(remote.lastSeq, 3);
  });

  it('acknowledges only the lines sessions.json keeps, even when it is stopped', () => {
    const daemon = scriptedLink();
    const remote = attachRemote(daemon.link, SID, 0, recorder().handlers);
    for (let seq = 1; seq <= 5; seq++) daemon.msg(seq, { seq });
    remote.saved(3);
    daemon.msg(6, { seq: 6 });
    void remote.stop(1000);
    assert.deepEqual(daemon.state.sent.filter((frame) => frame.t !== 'resume'), [{ t: 'ack', sid: SID, seq: 3 }, { t: 'stop', sid: SID, graceMs: 1000 }]);
  });

  it('settles its own control request with Claude Code’s answer, which the session never sees', async () => {
    const daemon = scriptedLink();
    const seen = recorder();
    const remote = attachRemote(daemon.link, SID, 0, seen.handlers);
    const answer = remote.control({ subtype: 'mcp_status' });
    const write = daemon.state.sent.find((frame) => frame.t === 'write');
    assert.ok(write?.t === 'write');
    const request = JSON.parse(write.line);
    assert.equal(request.type, 'control_request');
    assert.deepEqual(request.request, { subtype: 'mcp_status' });
    daemon.msg(1, { type: 'control_response', response: { subtype: 'success', request_id: request.request_id, response: { servers: [] } } });
    assert.deepEqual(await answer, { servers: [] });
    assert.deepEqual(seen.messages, []);
  });

  it('ends on its exit frame only, says the daemon released it, and a stop asked while away resolves then', async () => {
    const daemon = scriptedLink();
    const seen = recorder();
    const remote = attachRemote(daemon.link, SID, 0, seen.handlers);
    daemon.state.online = false;
    const stopped = remote.stop(1000);
    assert.equal(remote.alive, true);
    daemon.state.online = true;
    daemon.state.sent.length = 0;
    // the stop is asked once the machine is back, after the resume
    daemon.welcome([{ sid: SID, alive: true, lastSeq: 8, written: 0 }]);
    assert.deepEqual(daemon.state.sent, [{ t: 'resume', sid: SID, after: 0 }, { t: 'stop', sid: SID, graceMs: 1000 }]);
    daemon.exit({ seq: 9, code: null, signal: 'SIGTERM', released: true });
    await stopped;
    assert.equal(remote.alive, false);
    assert.deepEqual(seen.exits, [{ code: null, signal: 'SIGTERM', stderr: '', released: true }]);
    assert.equal(remote.lastSeq, 9);
  });

  it('resumes from its last line after each welcome, and is gone when the daemon no longer knows it', () => {
    const daemon = scriptedLink();
    const seen = recorder();
    daemon.state.online = false;
    attachRemote(daemon.link, SID, 4, seen.handlers);
    daemon.state.online = true;
    daemon.welcome([{ sid: SID, alive: true, lastSeq: 7, written: 0 }]);
    assert.deepEqual(daemon.state.sent, [{ t: 'resume', sid: SID, after: 4 }]);
    daemon.welcome([]);
    assert.deepEqual(seen.exits, [{ code: null, signal: null, stderr: '', lost: true }]);
  });
});
