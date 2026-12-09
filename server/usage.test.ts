import assert from 'node:assert/strict';
import { appendFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { after, describe, it } from 'node:test';
import { costOf, dayOf, type CostReport, type Tokens } from '../shared/usage.ts';
import { UsageLedger } from './usage.ts';

const base = mkdtempSync(path.join(os.tmpdir(), 'office-usage-'));
after(() => rmSync(base, { recursive: true, force: true, maxRetries: 10 }));

const NOW = new Date(2026, 9, 20, 15, 0, 0).getTime();
const at = (hours: number, minutes = 0) => new Date(2026, 9, 20, hours, minutes, 5).toISOString();

interface Answer { id: string; time: string; session?: string; model?: string; input?: number; output?: number; written?: number; split?: [number, number]; fast?: boolean; request?: string }
/** One assistant line of a transcript, as Claude Code writes it. */
function answer(options: Answer): string {
  const usage: Record<string, unknown> = { input_tokens: options.input ?? 1, cache_creation_input_tokens: options.written ?? 0, cache_read_input_tokens: 0, output_tokens: options.output ?? 1 };
  if (options.split) usage.cache_creation = { ephemeral_1h_input_tokens: options.split[0], ephemeral_5m_input_tokens: options.split[1] };
  if (options.fast) usage.speed = 'fast';
  return `${JSON.stringify({ type: 'assistant', timestamp: options.time, sessionId: options.session ?? 's1', cwd: '/work/app', requestId: options.request ?? `req_${options.id}`, message: { id: options.id, model: options.model ?? 'claude-opus-5-5', usage } })}\n`;
}
const userLine = (time: string, session = 's1') => `${JSON.stringify({ type: 'user', timestamp: time, sessionId: session, cwd: '/work/app', message: { content: 'hi' } })}\n`;

function setup(name: string) {
  const home = path.join(base, name);
  const folder = path.join(home, '.claude', 'projects', '-work-app');
  mkdirSync(path.join(folder, 's1', 'subagents'), { recursive: true });
  const ledger = () => new UsageLedger({ home, cacheFile: path.join(home, 'cache.json'), log: () => {}, now: () => NOW });
  return { main: path.join(folder, 's1.jsonl'), sub: path.join(folder, 's1', 'subagents', 'agent-a.jsonl'), cache: path.join(home, 'cache.json'), ledger };
}

const sum = (report: CostReport): Tokens => report.models.reduce((total, row) => ({
  input: total.input + row.tokens.input, output: total.output + row.tokens.output, cacheWrite5m: total.cacheWrite5m + row.tokens.cacheWrite5m,
  cacheWrite1h: total.cacheWrite1h + row.tokens.cacheWrite1h, cacheRead: total.cacheRead + row.tokens.cacheRead,
}), { input: 0, output: 0, cacheWrite5m: 0, cacheWrite1h: 0, cacheRead: 0 });

describe('usage ledger', () => {
  it('counts a message once, splits cache writes, flags fast, skips synthetic', async () => {
    const files = setup('basic');
    writeFileSync(files.main, userLine(at(9)) + answer({ id: 'm1', time: at(9, 1), input: 10, output: 5, written: 300, split: [200, 100] }).repeat(3)
      + answer({ id: 'm2', time: at(9, 2), input: 2, written: 50 })
      + answer({ id: 'm3', time: at(10), fast: true, input: 1000 })
      + answer({ id: 'm4', time: at(10), model: '<synthetic>', input: 99 })
      + 'not json "usage"\n');
    const report = await files.ledger().report(false);
    assert.deepEqual(sum(report), { input: 1012, output: 7, cacheWrite5m: 150, cacheWrite1h: 200, cacheRead: 0 });
    const fast = report.models.filter((row) => row.fast);
    assert.equal(fast.length, 1);
    assert.equal(fast[0].tokens.input, 1000);
    assert.equal(report.models.reduce((turns, row) => turns + row.turns, 0), 3);
    assert.equal(report.projects[0].project, '/work/app');
    assert.equal(costOf('claude-opus-5-5', { input: 0, output: 0, cacheWrite5m: 0, cacheWrite1h: 1_000_000, cacheRead: 0 }), 8);
  });

  it('adds a sub-agent file to its conversation without counting a minute twice', async () => {
    const files = setup('subagent');
    writeFileSync(files.main, userLine(at(9)) + answer({ id: 'm1', time: at(9, 1), input: 5 }));
    writeFileSync(files.sub, userLine(at(9, 1)) + answer({ id: 'a1', time: at(9, 2), input: 7 }));
    const report = await files.ledger().report(false);
    assert.equal(sum(report).input, 12);
    assert.equal(report.conversations.length, 1);
    assert.equal(report.conversations[0].id, 's1');
    assert.equal(report.conversations[0].minutes, 3, '9:00, 9:01 (in both files), 9:02');
    assert.deepEqual(report.conversations[0].days, [dayOf(NOW)]);
    assert.deepEqual(report.hours, [{ day: dayOf(NOW), hour: 9, minutes: 3 }]);
  });

  it('reads only what was appended, and again from the start when a file shrinks', async () => {
    const files = setup('incremental');
    writeFileSync(files.main, answer({ id: 'm1', time: at(9), input: 5 }));
    const ledger = files.ledger();
    assert.equal(sum(await ledger.report(true)).input, 5);
    appendFileSync(files.main, answer({ id: 'm1', time: at(9), input: 5 }) + answer({ id: 'm2', time: at(9, 1), input: 6 }));
    assert.equal(sum(await ledger.report(true)).input, 11, 'm1 repeated across the reads is not counted again');
    writeFileSync(files.main, answer({ id: 'm9', time: at(11), input: 3 }));
    assert.equal(sum(await ledger.report(true)).input, 3, 'a shorter file replaces what it had');
  });

  it('keeps the report for a minute unless asked for a fresh one', async () => {
    const files = setup('fresh');
    writeFileSync(files.main, answer({ id: 'm1', time: at(9), input: 5 }));
    const ledger = files.ledger();
    await ledger.report(false);
    appendFileSync(files.main, answer({ id: 'm2', time: at(9, 1), input: 6 }));
    assert.equal(sum(await ledger.report(false)).input, 5);
    assert.equal(sum(await ledger.report(true)).input, 11);
  });

  it('reloads its cache: a new ledger reads only the growth', async () => {
    const files = setup('cache');
    writeFileSync(files.main, answer({ id: 'm1', time: at(9), input: 5 }));
    const first = await files.ledger().report(false);
    const second = files.ledger();
    assert.deepEqual(second.current()?.models, first.models);
    assert.equal(second.current()?.scanning, false);
    // same size and date: not read again, so a change that keeps them (a rewrite of the same length) goes unseen
    assert.deepEqual((await second.report(false)).models, first.models);
    appendFileSync(files.main, answer({ id: 'm2', time: at(9, 1), input: 6 }));
    assert.equal(sum(await second.report(true)).input, 11);
  });

  it('writes its cache only when a scan changed something, and reads a long line split over many chunks', async () => {
    const files = setup('unchanged');
    const long = `${JSON.stringify({ type: 'user', timestamp: at(9), sessionId: 's1', cwd: '/work/app', message: { content: 'x'.repeat(9 * 1024 * 1024) } })}\n`;
    writeFileSync(files.main, long + answer({ id: 'm1', time: at(9, 1), input: 5 }));
    const ledger = files.ledger();
    assert.equal(sum(await ledger.report(true)).input, 5);
    writeFileSync(files.cache, 'kept');
    await ledger.report(true);
    assert.equal(readFileSync(files.cache, 'utf8'), 'kept', 'nothing new: not written again');
    appendFileSync(files.main, answer({ id: 'm2', time: at(9, 2), input: 6 }));
    assert.equal(sum(await ledger.report(true)).input, 11);
    assert.notEqual(readFileSync(files.cache, 'utf8'), 'kept');
  });

  it('keeps the last 24 hours hour by hour, with their project', async () => {
    const files = setup('recent');
    // counted from the hour NOW is in, as the buckets are cut: the same in every time zone, half-hour ones included
    const current = Math.floor(NOW / 3_600_000) * 3_600_000;
    const after = (hours: number, minutes = 0) => new Date(current + hours * 3_600_000 + minutes * 60_000 + 5_000).toISOString();
    writeFileSync(files.main, answer({ id: 'm1', time: after(-24, 30), input: 50 }) + answer({ id: 'm2', time: after(-23, 30), input: 7 })
      + answer({ id: 'm3', time: after(-1, 10), input: 3 }) + answer({ id: 'm4', time: after(-1, 50), input: 4 }) + answer({ id: 'm5', time: after(0), input: 2 }));
    const report = await files.ledger().report(false);
    const hours = [...(report.recent ?? [])].sort((a, b) => a.hour - b.hour).map((row) => [(row.hour - current) / 3_600_000, row.tokens.input, row.turns, row.project]);
    assert.deepEqual(hours, [[-23, 7, 1, '/work/app'], [-1, 7, 2, '/work/app'], [0, 2, 1, '/work/app']], 'the hour that started 24 hours ago is left out');
  });

  it('leaves out what is older than 90 days', async () => {
    const files = setup('old');
    const old = new Date(2026, 9, 20 - 95, 9, 0, 5).toISOString();
    const edge = new Date(2026, 9, 20 - 89, 9, 0, 5).toISOString();
    writeFileSync(files.main, userLine(old) + answer({ id: 'm1', time: old, input: 50 }) + answer({ id: 'm2', time: edge, input: 7 }));
    const report = await files.ledger().report(false);
    assert.equal(sum(report).input, 7);
    assert.equal(report.conversations[0].minutes, 1);
  });

  it('counts the cache rebuilds of the main conversation, from one read to the next, sub-agents left out', async () => {
    const files = setup('rebuilds');
    // an hour-long cache written at 9:00, then a message at 11:00 that writes it all again
    writeFileSync(files.main, userLine(at(9)) + answer({ id: 'm1', time: at(9, 1), written: 50_000, split: [50_000, 0] }));
    writeFileSync(files.sub, userLine(at(9)) + answer({ id: 'a1', time: at(9, 1), written: 50_000, split: [50_000, 0] })
      + userLine(at(11)) + answer({ id: 'a2', time: at(11, 1), written: 51_000, split: [51_000, 0] }));
    assert.deepEqual((await files.ledger().report(false)).rebuilds, []);
    appendFileSync(files.main, userLine(at(11)) + answer({ id: 'm2', time: at(11, 1), written: 51_000, split: [51_000, 0] }));
    const rebuilds = (await files.ledger().report(true)).rebuilds ?? [];
    assert.deepEqual(rebuilds.map(({ day, project, model, count }) => ({ day, project, model, count })), [{ day: dayOf(NOW), project: '/work/app', model: 'claude-opus-5-5', count: 1 }]);
    // the 50 000 tokens m1 cached, written again at $8 instead of read at $0.20 per million
    assert.ok(Math.abs(rebuilds[0].usd - 50_000 * 7.8 / 1_000_000) < 1e-9);
  });

  it('drops the persisted rebuild rows that are not valid', async () => {
    const files = setup('rebuild-rows');
    writeFileSync(files.main, userLine(at(9)) + answer({ id: 'm1', time: at(9, 1), written: 50_000, split: [50_000, 0] }));
    await files.ledger().report(true);
    const saved = JSON.parse(readFileSync(files.cache, 'utf8'));
    const hour = new Date(2026, 9, 20, 9).getTime();
    saved.files[files.main].rebuilds = [[hour, 'claude-opus-5-5', 1, 0.5], [hour, 'claude-opus-5-5', -1, 0.5], [hour, 7, 1, 0.5], [hour, 'x', 1, null], [hour, 'y', 'a', 1]];
    writeFileSync(files.cache, JSON.stringify(saved));
    const rebuilds = (await files.ledger().report(false)).rebuilds ?? [];
    assert.deepEqual(rebuilds.map(({ model, count }) => ({ model, count })), [{ model: 'claude-opus-5-5', count: 1 }]);
  });
});
