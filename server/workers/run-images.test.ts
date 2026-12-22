import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { after, describe, it } from 'node:test';
import { replay } from './acp-replay.ts';
import { AGENTS, specOf } from './agents.ts';
import { type AgentLaunch, createAcpDriver } from './run.ts';
import { IMAGE_AGENTS, type WorkerCli } from '../../shared/protocol.ts';
import type { WorkerEvent } from './types.ts';

const CLIENT = { name: 'open-space', version: '0.0.0' };
const JPEG = Buffer.from([0xff, 0xd8, 0xff, 0xe0, 0, 4, 0, 0, 0xff, 0xc0, 0, 11, 8, 0, 1, 0, 1, 3, 0, 0, 0]);
const home = mkdtempSync(path.join(os.tmpdir(), 'run-images-'));
/** A path as it reads inside a recorded JSON line (Windows backslashes escaped). */
const inJson = (file: string) => JSON.stringify(file).slice(1, -1);
after(() => rmSync(home, { recursive: true, force: true }));

const runImage = async (cli: WorkerCli, fixture: string, launchEnv: NodeJS.ProcessEnv = {}, rewrite?: (line: string) => string) => {
  const played = replay(fixture, rewrite);
  const launch: AgentLaunch = { file: 'unused', args: [], env: launchEnv };
  const driver = createAcpDriver({ spec: specOf(cli), launch, client: CLIENT, transport: () => played.transport });
  const events: WorkerEvent[] = [];
  for await (const event of driver.run({ cwd: '/work/image-dir', kind: 'image', task: 'a small blue square on a white background', scope: { uncommitted: true } }).events) events.push(event);
  return { events, sent: played.sent, end: events.at(-1) as Extract<WorkerEvent, { t: 'end' }> };
};

describe('an image run (recorded on 2026-12-21)', () => {
  it('Codex: read-only mode, then the picture codex-acp gave in base64, before the end', async () => {
    const { events, sent, end } = await runImage('codex', 'acp-codex-image.jsonl');
    const mode = sent.find((message) => message.method === 'session/set_config_option')?.params as { value?: string } | undefined;
    assert.equal(mode?.value, 'read-only');
    const pictures = events.filter((event) => event.t === 'picture');
    assert.equal(pictures.length, 1);
    assert.equal(pictures[0].t === 'picture' && pictures[0].picture.mediaType, 'image/png');
    assert.equal(events.indexOf(pictures[0]), events.length - 2, 'the picture comes right before the end');
    assert.equal(end.ok, true);
    assert.deepEqual(end.files, []);
  });

  it('keeps the picture, and succeeds, when the turn ends badly after it', async () => {
    const endings = ['cancelled', 'max_tokens', 'refusal'].map((reason) => (line: string) => line.replace('"stopReason":"end_turn"', `"stopReason":"${reason}"`));
    const quota = (line: string) => {
      const { dir, msg } = JSON.parse(line);
      return msg.result?.stopReason ? JSON.stringify({ dir, msg: { jsonrpc: '2.0', id: msg.id, error: { code: -32003, message: 'quota exceeded' } } }) : line;
    };
    for (const rewrite of [...endings, quota]) {
      const { events, end } = await runImage('codex', 'acp-codex-image.jsonl', {}, rewrite);
      assert.equal(events.filter((event) => event.t === 'picture').length, 1);
      assert.equal(end.ok, true);
      assert.equal(end.error, undefined);
    }
  });

  it('keeps the picture when the run takes too long, not when the user stops it', async () => {
    const open = (line: string) => (line.includes('"stopReason"') ? '{"dir":"in","msg":{"jsonrpc":"2.0","method":"quota/status_update","params":{"pools":[]}}}' : line);
    const start = (timeoutMs: number) => {
      const played = replay('acp-codex-image.jsonl', open);
      return createAcpDriver({ spec: AGENTS.codex, launch: { file: 'unused', args: [], env: {} }, client: CLIENT, transport: () => played.transport, timeoutMs }).run({ cwd: '/work/image-dir', kind: 'image', task: 'a square', scope: { uncommitted: true } });
    };
    const kept: WorkerEvent[] = [];
    const started = Date.now();
    for await (const event of start(400).events) kept.push(event);
    assert.ok(Date.now() - started >= 390, 'it ended on its time limit');
    assert.equal(kept.filter((event) => event.t === 'picture').length, 1);
    const stopped: WorkerEvent[] = [];
    const run = start(60_000);
    for await (const event of run.events) {
      stopped.push(event);
      if (event.t === 'act_done') run.stop();
    }
    assert.equal(stopped.filter((event) => event.t === 'picture').length, 0);
    assert.equal(stopped.at(-1)?.t === 'end' && (stopped.at(-1) as Extract<WorkerEvent, { t: 'end' }>).ok, false);
  });

  it('Gemini (Antigravity): the picture its image-generator saved and linked in its answer, read from its brain folder', async () => {
    const file = path.join(home, '.gemini', 'antigravity-cli', 'brain', '38859c0c-4ad2-40d6-88ce-41e7e326ddbe', 'small_blue_square_1797866057264.jpg');
    mkdirSync(path.dirname(file), { recursive: true });
    writeFileSync(file, JPEG);
    const { events, end } = await runImage('gemini', 'acp-agy-image.jsonl', { HOME: home }, (line) => line.replaceAll('/Users/u/.gemini', inJson(path.join(home, '.gemini'))));
    const pictures = events.flatMap((event) => (event.t === 'picture' ? [event.picture] : []));
    assert.deepEqual(pictures, [{ mediaType: 'image/jpeg', data: JPEG.toString('base64') }]);
    assert.equal(end.ok, true);
  });

  it('Gemini: a picture its answer links outside its brain folder is not read', async () => {
    const { events } = await runImage('gemini', 'acp-agy-image.jsonl', { HOME: path.join(home, 'nobody') }, (line) => line.replaceAll('/Users/u/.gemini', inJson(path.join(home, '.gemini'))));
    assert.equal(events.filter((event) => event.t === 'picture').length, 0);
  });

  it('OpenCode: the image run turns its image tool on and lets it run, with its plan rules kept', () => {
    const config = JSON.parse(AGENTS.opencode.images?.env?.({}).OPENCODE_CONFIG_CONTENT ?? '{}');
    assert.deepEqual(config.experimental, { image_generate: true });
    assert.equal(config.permission.generate_image, 'allow');
    assert.equal(config.permission.edit, 'deny');
    assert.equal(config.permission['*'], 'ask');
    assert.deepEqual(AGENTS.opencode.images?.folders({ TMPDIR: '/var/tmp' }), [path.join('/var/tmp', 'opencode', 'images')]);
  });

  it('only Codex, Gemini and OpenCode draw', () => {
    assert.deepEqual((Object.keys(AGENTS) as WorkerCli[]).filter((cli) => specOf(cli).images), [...IMAGE_AGENTS], 'the agents that draw are the same for the page and the server');
    assert.deepEqual(AGENTS.codex.images?.folders({ CODEX_HOME: '/c' }), [path.join('/c', 'generated_images')]);
  });
});
