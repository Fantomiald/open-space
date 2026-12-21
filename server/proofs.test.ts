import assert from 'node:assert/strict';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, utimesSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { after, describe, it } from 'node:test';
import { browserId, SHARED_LANE } from '../shared/browser.ts';
import type { LoggedEvent } from '../shared/protocol.ts';
import { ATTACHMENT_PATTERN, namedInLogs, sweepAttachments } from './attachments.ts';
import { Browsers } from './browser.ts';
import { expiredProofs, keepShot, MAX_PROOFS, mayCapture, ProofRecorder, proofPath, SECRET_QUIET_MS, SETTLE_MS, type Shot, storeProofs, sweepAgentProofs, writeAgentProofs } from './proofs.ts';

const base = mkdtempSync(path.join(os.tmpdir(), 'office-proofs-'));
after(() => rmSync(base, { recursive: true, force: true, maxRetries: 10 }));

const DAY = 24 * 60 * 60 * 1000;
const shot = (url: string, size: number, at = 0, fill = 1): Shot => ({ data: Buffer.alloc(size, fill), url, at });

describe('the path a capture shows', () => {
  it('is the page path only, without host, query nor fragment', () => {
    assert.equal(proofPath('https://app.example.org/checkout?token=s3cr3t#step-2'), '/checkout');
    assert.equal(proofPath('http://localhost:5173/'), '/');
    assert.equal(proofPath('https://app.example.org'), '/');
  });

  it('is none for what is not a web page', () => {
    assert.equal(proofPath('about:blank'), '');
    assert.equal(proofPath('file:///Users/me/secret.html'), '');
    assert.equal(proofPath('not an address'), '');
  });
});

describe('the captures kept of a turn', () => {
  it('skip a capture that shows what the last one shows', () => {
    const first = shot('https://app.test/a', 10_000, 1);
    assert.equal(keepShot([first], shot('https://app.test/a', 10_000, 2)).length, 1, 'the same bytes');
    assert.equal(keepShot([first], shot('https://app.test/a?page=2', 10_100, 2, 2)).length, 1, 'the same page, nearly the same size');
    assert.equal(keepShot([first], shot('https://app.test/a', 12_000, 2, 2)).length, 2, 'the same page, changed');
    assert.equal(keepShot([first], shot('https://app.test/b', 10_000, 2)).length, 2, 'another page');
  });

  it('stop at the cap, the newest in place of the last one', () => {
    let kept: Shot[] = [];
    for (let index = 0; index < MAX_PROOFS + 5; index++) kept = keepShot(kept, shot(`https://app.test/${index}`, 1000, index));
    assert.equal(kept.length, MAX_PROOFS);
    assert.deepEqual(kept.slice(0, -1).map((each) => each.at), Array.from({ length: MAX_PROOFS - 1 }, (_, index) => index));
    assert.equal(kept.at(-1)?.at, MAX_PROOFS + 4, 'the turn’s end is always there');
  });
});

describe('the pages a capture may be taken of', () => {
  it('are the session’s own browser’s and its testers’', () => {
    assert.equal(mayCapture(browserId('s1'), 'https://app.test/', [], false), true);
    assert.equal(mayCapture(browserId('s1', 2), 'https://app.test/', [], false), true);
  });

  it('never the shared browser, a kept site, a page the user types in, nor a blank page', () => {
    assert.equal(mayCapture(browserId('s1', SHARED_LANE), 'https://app.test/', [], false), false);
    assert.equal(mayCapture(browserId('s1'), 'https://mail.google.com/', [], false), false, 'Google’s are always kept');
    assert.equal(mayCapture(browserId('s1'), 'https://admin.example.org/', ['example.org'], false), false, 'a kept site and its subdomains');
    assert.equal(mayCapture(browserId('s1'), 'https://app.test/', [], true), false);
    assert.equal(mayCapture(browserId('s1'), 'about:blank', [], false), false);
  });
});

describe('the recorder of a turn’s captures', () => {
  const recorder = (options: { enabled?: boolean; working?: boolean } = {}) => {
    let now = 100_000;
    const proofs = new ProofRecorder({ enabled: () => options.enabled ?? true, working: () => options.working ?? true, now: () => now });
    return { proofs, at: (time: number) => { now = time; } };
  };

  it('keeps the turn’s captures until its end, handed once', () => {
    const { proofs } = recorder();
    proofs.offer('s1', shot('https://app.test/a', 100, 100_000));
    proofs.offer('s1', shot('https://app.test/b', 100, 100_100));
    assert.equal(proofs.finish('s1').length, 2);
    assert.deepEqual(proofs.finish('s1'), []);
  });

  it('keeps nothing when turned off or between turns', () => {
    for (const options of [{ enabled: false }, { working: false }]) {
      const { proofs } = recorder(options);
      assert.equal(proofs.wanted('s1'), false);
      proofs.offer('s1', shot('https://app.test/a', 100, 100_000));
      assert.deepEqual(proofs.finish('s1'), []);
    }
  });

  it('keeps nothing around a key typed with os-secret type, before and after it', () => {
    const { proofs, at } = recorder();
    proofs.secretTyped('s1', false);
    assert.equal(proofs.wanted('s1'), false);
    proofs.offer('s1', shot('https://app.test/login', 100, 100_000 + SECRET_QUIET_MS));
    proofs.offer('s1', shot('https://app.test/asked-before', 100, 100_000 - 1000));
    assert.deepEqual(proofs.finish('s1'), [], 'taken while the key was typed, or asked for just before');
    at(100_000 + SECRET_QUIET_MS + 1);
    assert.equal(proofs.wanted('s1'), true);
    proofs.offer('s1', shot('https://app.test/home', 100, 100_000 + SECRET_QUIET_MS + 1));
    assert.equal(proofs.finish('s1').length, 1);
    assert.equal(proofs.wanted('s2'), true, 'another session is not concerned');
  });

  it('keeps nothing after a key typed in a field that shows it, until another page has loaded past the quiet time', () => {
    const { proofs, at } = recorder();
    proofs.secretTyped('s1', true);
    proofs.loaded('s1');
    at(100_000 + 5 * 60_000);
    assert.equal(proofs.wanted('s1'), false, 'a page loaded within the quiet time does not count');
    proofs.loaded('s1');
    assert.equal(proofs.wanted('s1'), true);
  });
});

describe('the browsers’ captures', () => {
  const JPEG = Buffer.from('a picture of the page');

  it('are taken once a page of the session’s browser settled, never in the shared browser nor on a kept site', async () => {
    const proofs = new ProofRecorder({ enabled: () => true, working: () => true });
    const browsers = new Browsers({ chrome: null, folder: base, onState: () => {}, log: () => {}, keptSites: () => ['kept.example'], proofs });
    const asked: string[] = [];
    const view = (id: string, url: string) => ({
      chrome: { cdp: { send: async (method: string) => { asked.push(`${id} ${method}`); return method === 'Page.captureScreenshot' ? { data: JPEG.toString('base64') } : {}; } } },
      tabs: new Map([['tab', { id: 'tab', url, title: '' }]]), active: 'tab', attached: { tab: 'tab', session: `page-${id}` }, typing: false, viewers: new Set(), frame: null, pointer: null,
    });
    const inside = browsers as unknown as { live: Map<string, unknown>; onEvent: (id: string, live: unknown, method: string, params: Record<string, unknown>, session?: string) => void; pointed: (id: string, message: Record<string, unknown>) => void };
    const lives = { own: view('s1', 'https://app.test/checkout?token=x'), shared: view(browserId('s2', SHARED_LANE), 'https://app.test/'), kept: view('s3', 'https://www.kept.example/') };
    inside.live.set('s1', lives.own);
    inside.live.set(browserId('s2', SHARED_LANE), lives.shared);
    inside.live.set('s3', lives.kept);
    inside.onEvent('s1', lives.own, 'Page.loadEventFired', {}, 'page-s1');
    inside.pointed('s1', { method: 'Input.dispatchMouseEvent', params: { type: 'mousePressed', x: 1, y: 1 } });
    inside.onEvent(browserId('s2', SHARED_LANE), lives.shared, 'Page.loadEventFired', {}, `page-${browserId('s2', SHARED_LANE)}`);
    inside.onEvent('s3', lives.kept, 'Page.loadEventFired', {}, 'page-s3');
    await new Promise((resolve) => setTimeout(resolve, SETTLE_MS + 200));
    inside.live.clear();
    browsers.shutdown();
    assert.deepEqual(asked, ['s1 Page.captureScreenshot'], 'a load and a click right after make one picture');
    const kept = proofs.finish('s1');
    assert.equal(kept.length, 1);
    assert.deepEqual(kept[0].data, JPEG);
    assert.deepEqual(proofs.finish('s2'), []);
    assert.deepEqual(proofs.finish('s3'), []);
  });
});

describe('the captures kept on disk', () => {
  it('are stored as attachments, and copied for the agent with their time and path', async () => {
    const attachments = path.join(base, 'attachments');
    const shots = [shot('https://app.test/checkout?token=s3cr3t', 50, Date.UTC(2026, 0, 1, 14, 8)), shot('https://app.test/paid', 60, Date.UTC(2026, 0, 1, 14, 9), 2)];
    const captures = storeProofs(attachments, shots);
    assert.deepEqual(captures.map((capture) => capture.path), ['/checkout', '/paid']);
    assert.ok(captures.every((capture) => existsSync(path.join(attachments, capture.stored))));
    const folder = await writeAgentProofs(path.join(base, 'agents'), 's1', captures, shots, Date.UTC(2026, 0, 1, 14, 10));
    const index = readFileSync(path.join(folder, 'index.md'), 'utf8');
    assert.match(index, /\/checkout · 01\.jpg/);
    assert.doesNotMatch(index, /s3cr3t/);
    assert.deepEqual(readFileSync(path.join(folder, '02.jpg')), shots[1].data);
  });

  it('are swept once older than the days they are kept, unless a fresher turn names them too', async () => {
    const now = Date.UTC(2026, 5, 1);
    const logs = path.join(base, 'logs');
    const attachments = path.join(base, 'swept');
    mkdirSync(logs, { recursive: true });
    const [old, both, fresh] = storeProofs(attachments, [shot('https://a.test/old', 10, 0, 1), shot('https://a.test/both', 10, 0, 2), shot('https://a.test/fresh', 10, 0, 3)]).map((capture) => capture.stored);
    const line = (seq: number, at: number, names: string[]): string => `${JSON.stringify({ seq, at, ev: { k: 'proofs', captures: names.map((stored) => ({ stored, at, path: '/' })) } } satisfies LoggedEvent)}\n`;
    writeFileSync(path.join(logs, 's1.jsonl'), line(1, now - 8 * DAY, [old, both]) + line(2, now - DAY, [both, fresh]));
    for (const name of [old, both, fresh]) utimesSync(path.join(attachments, name), new Date(now - 9 * DAY), new Date(now - 9 * DAY));
    assert.deepEqual([...await expiredProofs(logs, 7, now)], [old]);
    assert.deepEqual([...await expiredProofs(logs, 30, now)], []);
    const [named] = await namedInLogs(logs, [ATTACHMENT_PATTERN]);
    for (const name of await expiredProofs(logs, 7, now)) named.delete(name);
    assert.equal(await sweepAttachments(attachments, named, now), 1);
    assert.equal(existsSync(path.join(attachments, old)), false);
    assert.ok(existsSync(path.join(attachments, both)) && existsSync(path.join(attachments, fresh)));
  });

  it('copied for the agent go with their turn once older than the days they are kept', async () => {
    const now = Date.UTC(2026, 5, 1);
    const folder = path.join(base, 'agent-sweep');
    for (const [session, turn, age] of [['s1', 'old', 2 * DAY], ['s1', 'fresh', DAY / 2], ['s2', 'old', 2 * DAY]] as const) {
      const turnFolder = path.join(folder, session, turn);
      mkdirSync(turnFolder, { recursive: true });
      writeFileSync(path.join(turnFolder, 'index.md'), '');
      utimesSync(turnFolder, new Date(now - age), new Date(now - age));
    }
    assert.equal(await sweepAgentProofs(folder, 1, now), 2);
    assert.ok(existsSync(path.join(folder, 's1', 'fresh')));
    assert.equal(existsSync(path.join(folder, 's1', 'old')), false);
    assert.equal(existsSync(path.join(folder, 's2')), false, 'a session left without captures goes');
  });
});
