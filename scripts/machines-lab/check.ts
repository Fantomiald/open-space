// The whole scenario, played on the laptop's WebSocket: a session of the machine writes while the network is cut and the
// laptop's server restarts, and nothing is lost nor doubled.
import assert from 'node:assert/strict';
import { randomBytes } from 'node:crypto';
import { existsSync } from 'node:fs';
import { setTimeout as sleep } from 'node:timers/promises';
import { isDeepStrictEqual } from 'node:util';
import type { LoggedEvent } from '../../shared/protocol.ts';
import { back, BOX, cut, docker, downMine, downOnSignal, FOLDER, inBox, laptopPid, laptopRuns, page, reason, startLaptop, stopLaptop, up } from './bench.ts';
import { type Page, Thread } from './page.ts';

/** long enough for 500 events and more, at the pace of the stand-in claude */
const WRITE_S = 220;
const EVENTS = 500;
const CUT_MS = 30_000;

const step = (what: string) => console.log(`  ${what}`);

const journal = async (rawId: string): Promise<LoggedEvent[]> =>
  (await inBox('cat', `/data/logs/${rawId}.jsonl`)).split('\n').filter(Boolean).map((line) => JSON.parse(line) as LoggedEvent);

/** Whether the machine has this text anywhere in what it stores. */
const machineHas = (text: string) => inBox('grep', '-rq', text, '/data').then(() => true, () => false);

const sent = (events: LoggedEvent[], text: string) => events.filter(({ ev }) => ev.k === 'start' && ev.text.includes(text)).length;

/** A session in the made up repository, written by the machine; its thread as the page follows it. */
async function startSession(desk: Page, machine: string) {
  desk.send({ t: 'create', machine, options: { cwd: '/work/repo', name: 'lab', text: `write for ${WRITE_S}s`, provider: 'claude' } });
  const session = await desk.until('the session of the machine', 30, () => [...desk.sessions.values()].find((each) => each.machine === machine));
  const thread = new Thread(session.id);
  desk.follow(thread);
  return { thread, rawId: session.id.slice(machine.length + 1) };
}

/** The network cut for 30 s, a message sent each way it can go wrong: its receipt lost, or itself. */
async function cutForAWhile(desk: Page, thread: Thread) {
  const [unconfirmed, unheard] = [`receipt-lost-${randomBytes(6).toString('hex')}`, `never-heard-${randomBytes(6).toString('hex')}`];
  const from = Date.now();
  await cut('out');
  desk.send({ t: 'send', sessionId: thread.sessionId, text: unconfirmed });
  await sleep(1000);
  await cut('in');
  desk.send({ t: 'send', sessionId: thread.sessionId, text: unheard });
  const held = thread.events.length;
  await desk.until('the laptop to see the machine offline', 30, () => desk.state.machines[0]?.state === 'offline');
  assert.ok(await machineHas(unconfirmed), 'the first message reached the machine, only its receipt was lost');
  assert.ok(!await machineHas(unheard), 'the second message did not reach the machine');
  await sleep(CUT_MS - (Date.now() - from));
  await back();
  return { held, messages: [unconfirmed, unheard] };
}

async function scenario() {
  step('linked');
  let desk = await page();
  try {
    const machine = await desk.until('the machine to be online', 30, () => desk.linked());
    const { thread, rawId } = await startSession(desk, machine);
    await desk.until('the session to write', 90, () => thread.events.length >= 100);

    step(`${thread.events.length} events, the network is cut for ${CUT_MS / 1000} s`);
    const { held, messages } = await cutForAWhile(desk, thread);
    const written = (await journal(rawId)).length;
    assert.ok(written > held + 20, `the machine went on writing during the cut (${held} events before, ${written} after)`);
    await desk.until('the machine to be back', 40, () => desk.state.machines[0]?.state === 'online');
    await desk.until('the thread to catch up', 30, () => thread.events.length >= written);

    step(`back with ${thread.events.length} events, the laptop's server stops`);
    desk.close();
    await stopLaptop();
    const stoppedAt = (await journal(rawId)).length;
    await sleep(8000);
    await startLaptop();
    desk = await page(thread);
    await desk.until('the machine to be online again', 40, () => desk.linked());
    await desk.until('the session to be still there', 30, () => desk.sessions.has(thread.sessionId));
    await desk.until('the session to have gone on', 30, () => thread.events.length > stoppedAt + 10);

    step(`started again, the session went on (${thread.events.length} events)`);
    await desk.until('the session to be done', WRITE_S + 60, () => {
      const session = desk.sessions.get(thread.sessionId)!;
      return (session.state === 'done' || session.state === 'wait') && !session.queued?.length;
    });
    // the last events can still be on their way, or on their way to the disk
    await sleep(2000);
    const written2 = await journal(rawId);
    await desk.until('the last events', 30, () => thread.events.length >= written2.length);
    assert.ok(written2.length >= EVENTS, `${EVENTS} events at least were written (${written2.length})`);
    const differs = Array.from({ length: Math.max(written2.length, thread.events.length) }, (_, line) => line)
      .find((line) => !isDeepStrictEqual(thread.events[line], written2[line]));
    assert.equal(differs, undefined, differs === undefined ? '' : `line ${differs + 1}: the laptop has ${JSON.stringify(thread.events[differs])}, the machine ${JSON.stringify(written2[differs])}`);
    step(`the thread is the journal of the machine, ${written2.length} lines`);
    for (const message of messages) assert.equal(sent(written2, message), 1, `${message} arrived once`);
    step('the messages sent as the network was cut arrived once');
  } finally {
    desk.close();
  }
}

export async function check() {
  await up();
  const clean = async () => {
    if (!await downMine()) return;
    assert.equal((await docker('ps', '-aq', '--filter', `name=^${BOX}$`)).trim(), '', 'no container is left');
    assert.ok(!existsSync(FOLDER), 'no folder is left');
  };
  downOnSignal();
  let pid: number | undefined;
  let passed = false;
  try {
    await scenario();
    pid = laptopPid();
    passed = true;
  } finally {
    // after a failure, what the cleaning could not do is said beside it, not in its place
    await clean().catch((error: unknown) => {
      if (passed) throw error;
      console.error(reason(error));
    });
  }
  assert.ok(!await laptopRuns(pid), 'no process is left');
  step('down: no container, process or folder left');
}
