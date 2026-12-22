import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { type ImageAgentChoice, type ImageUpload, imageOrder, type OfficeEvent, type WorkerCli, type WorkerInfo } from '../../shared/protocol.ts';
import { type DelegateRequest, type WorkerHost, Workers } from './registry.ts';
import { allows, createEventQueue } from './run.ts';
import type { WorkerDriver, WorkerEvent, WorkerRunOptions } from './types.ts';

const PNG_HEADER = Buffer.concat([Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13]), Buffer.from('IHDR'), Buffer.from([0, 0, 4, 0xe6, 0, 0, 4, 0xe6])]);
const PICTURE: ImageUpload = { mediaType: 'image/png', data: PNG_HEADER.toString('base64') };

interface Run { cli: WorkerCli; options: WorkerRunOptions; push(event: WorkerEvent): void }

const setup = (options: { clis?: WorkerCli[]; order?: WorkerCli[]; chosen?: ImageAgentChoice; relay?: boolean } = {}) => {
  const runs: Run[] = [];
  const driverOf = (cli: WorkerCli): WorkerDriver => ({
    cli,
    run(runOptions) {
      const queue = createEventQueue();
      runs.push({ cli, options: runOptions, push: (event) => queue.push(event) });
      return { events: queue, stop: () => queue.push({ t: 'end', ok: false, text: '', error: 'stopped', files: [], denied: 0 }) };
    },
  });
  const drivers = Object.fromEntries((options.clis ?? ['codex']).map((cli) => [cli, driverOf(cli)]));
  const recorded: OfficeEvent[] = [];
  const sent: string[] = [];
  const quiet: boolean[] = [];
  let workersNow: WorkerInfo[] = [];
  const host: WorkerHost = {
    info: () => ({ cwd: '/work', workers: workersNow }),
    record: (event) => recorded.push(event),
    setWorkers: (list) => { workersNow = list; },
    send: (text, isQuiet) => { sent.push(text); quiet.push(!!isQuiet); },
  };
  const saved: ImageUpload[] = [];
  let ids = 0;
  const workers = new Workers({
    host: () => host,
    drivers: () => drivers,
    model: () => '',
    fingerprint: async () => 'same',
    controlFiles: async () => new Map(),
    now: () => 1000,
    newId: () => `w${++ids}`,
    imageOrder: (available) => imageOrder({ providerFallbackOrder: options.order ?? [], imageAgent: options.chosen ?? 'auto', imageRelay: options.relay ?? true }, available),
    saveImage: (image) => {
      saved.push(image);
      return { name: `p${saved.length}.png`, path: `/data/attachments/p${saved.length}.png`, size: 24 };
    },
  });
  return { workers, runs, recorded, sent, quiet, saved, workersNow: () => workersNow };
};

const until = async (condition: () => boolean) => {
  for (let tries = 0; tries < 500; tries++) {
    if (condition()) return;
    await new Promise((resolve) => setImmediate(resolve));
  }
  assert.fail('condition never met');
};

const image = (worker: WorkerCli = 'codex'): DelegateRequest => ({ worker, kind: 'image', task: 'un carré bleu', scope: { uncommitted: true } });
const task: DelegateRequest = { worker: 'codex', kind: 'task', task: 'écris', scope: { uncommitted: true } };
const ended = (ok = true, text = ''): WorkerEvent => ({ t: 'end', ok, text, files: [], denied: 0 });

describe('an image handed to a worker', () => {
  it('keeps each picture the run made, shows it in the conversation with its size, and gives its path in the report', async () => {
    const { workers, runs, recorded, sent, quiet, saved } = setup();
    assert.ok(!('error' in workers.delegate('s1', image())));
    await until(() => runs.length === 1);
    assert.equal(runs[0].options.kind, 'image');
    runs[0].push({ t: 'act', id: 'g1', tool: 'Image generation', detail: 'Image generation' });
    runs[0].push({ t: 'act_done', id: 'g1', ok: true, output: { lines: ['Revised prompt: a blue square'], total: 1 } });
    runs[0].push({ t: 'picture', picture: PICTURE });
    runs[0].push(ended(true, 'Un carré bleu.'));
    await until(() => sent.length === 1);
    assert.deepEqual(saved, [PICTURE]);
    assert.deepEqual(recorded.find((event) => event.k === 'files'), {
      k: 'files', who: 'chef', caption: 'Générée par Codex',
      generated: { run: 'w1', by: 'codex', prompt: 'un carré bleu', width: 1254, height: 1254 },
      files: [{ title: 'p1.png', stored: 'p1.png', image: true, size: 24 }],
    });
    assert.match(sent[0], /\/data\/attachments\/p1\.png/);
    assert.match(sent[0], /Un carré bleu\./);
    assert.deepEqual(quiet, [true], 'Claude reads the report; the thread shows the picture instead');
    assert.deepEqual(recorded.at(-1), { k: 'leave', who: 'w1', ok: true, tokens: 0, tools: 1, ms: 0 });
  });

  it('fails when the run ended without a picture and no other agent draws', async () => {
    const { workers, runs, recorded, sent } = setup({ clis: ['codex', 'kimi'] });
    workers.delegate('s1', image());
    await until(() => runs.length === 1);
    runs[0].push(ended(true, 'Je ne peux pas.'));
    await until(() => sent.length === 1);
    assert.equal(runs.length, 1, 'Kimi draws nothing: no relay to it');
    assert.match(sent[0], /aucune image/);
    assert.deepEqual(recorded.at(-1), { k: 'leave', who: 'w1', ok: false, tokens: 0, tools: 0, failure: { by: 'codex', cause: 'noImage', reason: 'Je ne peux pas.' }, ms: 0 });
  });

  it('keeps the words of the agent that refused when another takes over, for the session and for the thread', async () => {
    const { workers, runs, recorded, sent } = setup({ clis: ['codex', 'gemini'] });
    workers.delegate('s1', image());
    await until(() => runs.length === 1);
    runs[0].push(ended(true, 'Ce personnage est protégé, je ne le dessine pas.'));
    await until(() => runs.length === 2);
    runs[1].push({ t: 'end', ok: false, text: '', error: 'HTTP 429', files: [], denied: 0 });
    await until(() => sent.length === 1);
    assert.match(sent[0], /Codex[\s\S]*Ce personnage est protégé, je ne le dessine pas\./);
    assert.match(sent[0], /HTTP 429/);
    const relay = recorded.find((event) => event.k === 'say');
    assert.deepEqual(relay?.k === 'say' && relay.relay, { to: 'gemini', failure: { by: 'codex', cause: 'noImage', reason: 'Ce personnage est protégé, je ne le dessine pas.' } });
    const left = recorded.at(-1);
    assert.deepEqual(left?.k === 'leave' && left.failure, { by: 'gemini', cause: 'limit', reason: 'HTTP 429' });
  });

  it('says nothing failed when the user stopped it', async () => {
    const { workers, runs, recorded, sent } = setup();
    workers.delegate('s1', image());
    await until(() => runs.length === 1);
    workers.stop('s1', 'w1');
    await until(() => recorded.at(-1)?.k === 'leave');
    assert.deepEqual(recorded.at(-1), { k: 'leave', who: 'w1', ok: false, tokens: 0, tools: 0, ms: 0 });
    assert.deepEqual(sent, []);
  });

  it('hands over to the next agent that draws, in the accounts’ order, and says so', async () => {
    const { workers, runs, recorded, sent, workersNow } = setup({ clis: ['codex', 'gemini', 'opencode'], order: ['opencode', 'codex'] });
    workers.delegate('s1', { ...image('codex'), model: 'gpt-5.5' });
    await until(() => runs.length === 1);
    runs[0].push(ended(false, ''));
    await until(() => runs.length === 2);
    assert.equal(runs[1].cli, 'opencode', 'the order says OpenCode before the others');
    assert.equal(runs[1].options.model, undefined, 'a model is the first agent’s own');
    assert.equal(workersNow()[0].worker, 'opencode');
    runs[1].push(ended(true, 'rien'));
    await until(() => runs.length === 3);
    assert.equal(runs[2].cli, 'gemini');
    runs[2].push({ t: 'picture', picture: PICTURE });
    runs[2].push(ended(true, 'Fait.'));
    await until(() => sent.length === 1);
    const relays = recorded.filter((event) => event.k === 'say').map((event) => (event.k === 'say' ? event.text : ''));
    assert.equal(relays.length, 2);
    assert.match(relays[0], /Codex.*OpenCode/);
    assert.match(relays[1], /OpenCode.*Gemini/);
    assert.deepEqual(recorded.flatMap((event) => (event.k === 'say' ? [event.renamed] : [])), ['OpenCode', 'Gemini'], 'its card takes the name of who draws now');
    assert.match(sent[0], /Codex[\s\S]*OpenCode[\s\S]*Fait\./);
    const files = recorded.find((event) => event.k === 'files');
    assert.equal(files?.k === 'files' && files.generated?.by, 'gemini');
    assert.deepEqual(recorded.at(-1), { k: 'leave', who: 'w1', ok: true, tokens: 0, tools: 0, ms: 0 });
  });

  it('a chosen agent draws first, and alone when the settings say no relay', async () => {
    const { workers, runs, sent } = setup({ clis: ['codex', 'gemini'], chosen: 'gemini', relay: false });
    assert.deepEqual(workers.imageWorkers(), ['gemini']);
    workers.delegate('s1', image('gemini'));
    await until(() => runs.length === 1);
    assert.equal(runs[0].cli, 'gemini');
    runs[0].push(ended(true, 'rien'));
    await until(() => sent.length === 1);
    assert.equal(runs.length, 1, 'no relay to Codex');
    assert.match(sent[0], /aucune image/);
  });

  it('a chosen agent hands over to the others when the relay is on', () => {
    assert.deepEqual(setup({ clis: ['codex', 'gemini', 'opencode'], chosen: 'opencode', relay: true, order: ['gemini'] }).workers.imageWorkers(), ['opencode', 'gemini', 'codex']);
  });

  it('a task never hands over: only an image does', async () => {
    const { workers, runs, sent, quiet } = setup({ clis: ['codex', 'gemini'] });
    workers.delegate('s1', task);
    await until(() => runs.length === 1);
    runs[0].push(ended(false, ''));
    await until(() => sent.length === 1);
    assert.equal(runs.length, 1);
    assert.deepEqual(quiet, [false], 'a task\'s report shows in the thread, as before');
  });

  it('lists the agents that draw in the accounts’ order, then the others', () => {
    assert.deepEqual(setup({ clis: ['codex', 'gemini', 'kimi', 'opencode'], order: ['gemini'] }).workers.imageWorkers(), ['gemini', 'codex', 'opencode']);
    assert.deepEqual(setup({ clis: ['kimi', 'custom'] }).workers.imageWorkers(), []);
  });

  it('runs alongside a writing task: it writes nothing', async () => {
    const { workers, runs } = setup();
    assert.ok(!('error' in workers.delegate('s1', task)));
    assert.ok(!('error' in workers.delegate('s1', image())));
    await until(() => runs.length === 2);
  });

  it('may write nothing in the folder, as a review', () => {
    const edit = { toolCallId: 'e', kind: 'edit' as const, locations: [{ path: '/work/a.txt' }] };
    assert.equal(allows('image', '/work')(edit), false);
    assert.equal(allows('task', '/work')(edit), true);
    assert.equal(allows('image', '/work')({ toolCallId: 'r', kind: 'read' }), true);
  });
});
