import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, utimesSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { after, describe, it } from 'node:test';
import { ATTACHMENT_NAME, ATTACHMENT_PATTERN, bundlePage, copyAttachment, namedInLogs, readBundle, sweepAttachments } from './attachments.ts';
import { UPLOAD_PATTERN } from './uploads.ts';

const base = mkdtempSync(path.join(os.tmpdir(), 'office-attachments-'));
const named = async (logs: string) => (await namedInLogs(logs, [ATTACHMENT_PATTERN]))[0];
after(() => rmSync(base, { recursive: true, force: true, maxRetries: 10 }));

describe('attachments', () => {
  it('keeps a copy of a file a session sent, named by its content, once', async () => {
    const source = path.join(base, 'Shot.JPEG');
    writeFileSync(source, 'picture');
    const folder = path.join(base, 'kept');
    const name = await copyAttachment(folder, source);
    assert.ok(name && ATTACHMENT_NAME.test(name) && name.endsWith('.jpg'));
    assert.equal(await copyAttachment(folder, source), name, 'the same file twice is the same copy');
    writeFileSync(source, 'changed');
    assert.equal(readFileSync(path.join(folder, name), 'utf8'), 'picture', 'the copy stays as it was sent');
    writeFileSync(path.join(base, 'notes'), 'x');
    assert.match(await copyAttachment(folder, path.join(base, 'notes')) ?? '', /\.bin$/);
    assert.equal(await copyAttachment(folder, path.join(base, 'missing.png')), null);
    assert.equal(await copyAttachment(folder, base), null, 'not a folder');
    assert.deepEqual(readdirSync(folder).filter((entry) => !ATTACHMENT_NAME.test(entry)), [], 'no copy left half-way');
  });

  it('names a large file by the hash of its whole content', async () => {
    const bytes = Buffer.alloc(3 * 1024 * 1024 + 7, 1);
    const source = path.join(base, 'clip.mp4');
    writeFileSync(source, bytes);
    assert.equal(await copyAttachment(path.join(base, 'large'), source), `${createHash('sha256').update(bytes).digest('hex')}.mp4`);
  });

  it('bundles a page with the files it loads, by the path the page names them with', async () => {
    const folder = path.join(base, 'bundled');
    writeFileSync(path.join(base, 'cover.png'), 'cover');
    const bundle = await bundlePage(folder, `${'d'.repeat(64)}.html`, { 'img/cover.png': path.join(base, 'cover.png'), '_blob/0a1b': path.join(base, 'missing.jpg') }) ?? '';
    assert.ok(bundle.endsWith('.bundle') && ATTACHMENT_NAME.test(bundle));
    const read = await readBundle(folder, bundle.slice(0, 64));
    assert.equal(read?.page, `${'d'.repeat(64)}.html`);
    assert.deepEqual(Object.keys(read?.files ?? {}), ['img/cover.png'], 'a file that cannot be read is left out');
    assert.equal(readFileSync(path.join(folder, read?.files['img/cover.png'] ?? ''), 'utf8'), 'cover');
    assert.equal(await bundlePage(folder, 'page.html', { 'a.png': path.join(base, 'missing.png') }), null, 'no file, no bundle');
    assert.equal(await readBundle(folder, 'e'.repeat(64)), null);
  });

  it('removes the stored files no log names any more, but not the ones just stored', async () => {
    const folder = path.join(base, 'swept');
    const logs = path.join(base, 'logs');
    mkdirSync(folder, { recursive: true });
    mkdirSync(logs, { recursive: true });
    const [kept, forgotten, fresh] = ['a', 'b', 'c'].map((letter) => `${letter.repeat(64)}.png`);
    const hourAgo = (Date.now() - 2 * 60 * 60 * 1000) / 1000;
    for (const name of [kept, forgotten, fresh]) writeFileSync(path.join(folder, name), name);
    for (const name of [kept, forgotten]) utimesSync(path.join(folder, name), hourAgo, hourAgo);
    writeFileSync(path.join(folder, 'notes.txt'), 'not ours');
    utimesSync(path.join(folder, 'notes.txt'), hourAgo, hourAgo);
    writeFileSync(path.join(logs, 's1.jsonl'), `${JSON.stringify({ seq: 1, at: 1, ev: { k: 'start', text: 'look', images: [kept] } })}\n`);
    assert.equal(await sweepAttachments(folder, await named(logs)), 1);
    assert.deepEqual([kept, forgotten, fresh, 'notes.txt'].map((name) => existsSync(path.join(folder, name))), [true, false, true, true]);
    writeFileSync(path.join(base, 'shot.png'), 'shot');
    const bundle = await bundlePage(folder, kept, { 'shot.png': path.join(base, 'shot.png') }) ?? '';
    const shot = (await readBundle(folder, bundle.slice(0, 64)))?.files['shot.png'] ?? '';
    for (const name of [bundle, shot]) utimesSync(path.join(folder, name), hourAgo, hourAgo);
    writeFileSync(path.join(logs, 's2.jsonl'), `${JSON.stringify({ seq: 1, at: 1, ev: { k: 'artifact', bundle } })}\n`);
    assert.equal(await sweepAttachments(folder, await named(logs)), 0, 'the files a kept bundle names are kept');
    assert.equal(await sweepAttachments(path.join(base, 'none'), await named(logs)), 0, 'no folder yet');
  });

  it('keeps the pictures still shown, which no log names (the last screenshot in the user’s Chrome)', async () => {
    const folder = path.join(base, 'shown');
    const logs = path.join(base, 'logs-shown');
    mkdirSync(folder, { recursive: true });
    mkdirSync(logs, { recursive: true });
    const shown = `${'d'.repeat(64)}.jpg`;
    writeFileSync(path.join(folder, shown), 'shot');
    const hoursAgo = (Date.now() - 2 * 60 * 60 * 1000) / 1000;
    utimesSync(path.join(folder, shown), hoursAgo, hoursAgo);
    assert.equal(await sweepAttachments(folder, await named(logs), Date.now(), new Set([shown])), 0);
    assert.equal(await sweepAttachments(folder, await named(logs)), 1, 'gone once nothing shows it');
  });

  it('finds the names a file beside the logs holds too: what waits in a pipeline for an agent not started', async () => {
    const logs = path.join(base, 'logs-teams');
    mkdirSync(logs, { recursive: true });
    const teams = path.join(base, 'teams.json');
    writeFileSync(teams, JSON.stringify({ runs: [{ feed: [{ images: [`${'1'.repeat(64)}.png`], uploads: [{ id: `${'2'.repeat(16)}/a.csv` }] }] }] }));
    const [pictures, uploads] = await namedInLogs(logs, [ATTACHMENT_PATTERN, UPLOAD_PATTERN], [teams, path.join(base, 'missing.json')]);
    assert.deepEqual([[...pictures], uploads.has('2'.repeat(16))], [[`${'1'.repeat(64)}.png`], true]);
  });

  it('finds the names of every kind in one pass over the logs, the switched off ones included, line by line', async () => {
    const logs = path.join(base, 'logs-both');
    mkdirSync(path.join(logs, 'off'), { recursive: true });
    const picture = `${'e'.repeat(64)}.png`;
    const upload = `${'f'.repeat(16)}/report.pdf`;
    const long = 'x'.repeat(300 * 1024);
    writeFileSync(path.join(logs, 's1.jsonl'), `${JSON.stringify({ seq: 1, at: 1, ev: { k: 'say', text: `${long} ${picture}` } })}\n`);
    writeFileSync(path.join(logs, 'off', 'c1.jsonl'), `${JSON.stringify({ seq: 1, at: 1, ev: { k: 'start', text: '', files: [{ id: upload }] } })}\n`);
    const [pictures, uploads] = await namedInLogs(logs, [ATTACHMENT_PATTERN, UPLOAD_PATTERN]);
    assert.deepEqual([...pictures], [picture]);
    assert.deepEqual([...uploads], ['f'.repeat(16)]);
  });
});
