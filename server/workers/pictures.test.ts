import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { after, describe, it } from 'node:test';
import { pathToFileURL } from 'node:url';
import { callPictures, PICTURE_MAX_BYTES, PICTURE_MAX_COUNT, pictureSize, readPicture, resolvePictures, textPictures, waitForPicture } from './pictures.ts';

const PNG = Buffer.concat([Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13]), Buffer.from('IHDR'), Buffer.from([0, 0, 4, 0xe6, 0, 0, 2, 0x10])]);
const JPEG = Buffer.from([0xff, 0xd8, 0xff, 0xe0, 0, 4, 0, 0, 0xff, 0xc0, 0, 11, 8, 0, 0x80, 0x01, 0x00, 3, 0, 0, 0]);
const WEBP = Buffer.concat([Buffer.from('RIFF\x10\x00\x00\x00WEBPVP8X', 'latin1'), Buffer.from([10, 0, 0, 0, 0, 0, 0, 0, 0xff, 0x03, 0, 0x3f, 0x02, 0])]);
const GIF = Buffer.concat([Buffer.from('GIF89a', 'latin1'), Buffer.from([0x40, 0x01, 0xf0, 0x00]), Buffer.alloc(6)]);
const WAVE = Buffer.from('RIFF\x10\x00\x00\x00WAVEfmt ', 'latin1');
const b64 = (bytes: Buffer) => bytes.toString('base64');

const base = mkdtempSync(path.join(os.tmpdir(), 'pictures-'));
after(() => rmSync(base, { recursive: true, force: true }));
const folder = path.join(base, 'generated_images');
const outside = path.join(base, 'elsewhere');
mkdirSync(path.join(folder, 'thread'), { recursive: true });
mkdirSync(outside, { recursive: true });
writeFileSync(path.join(folder, 'thread', 'one.png'), PNG);
writeFileSync(path.join(folder, 'thread', 'notes.png'), 'not a picture at all');
writeFileSync(path.join(outside, 'secret.png'), PNG);
symlinkSync(path.join(outside, 'secret.png'), path.join(folder, 'thread', 'link.png'));

describe('callPictures', () => {
  it('reads codex-acp’s image generation from rawOutput.result, typed by its first bytes', () => {
    assert.deepEqual(callPictures({ rawOutput: { status: 'completed', revisedPrompt: 'a square', result: b64(PNG) } }), [{ data: { mediaType: 'image/png', data: b64(PNG) } }]);
    assert.deepEqual(callPictures({ rawOutput: { result: b64(WEBP) } }), [{ data: { mediaType: 'image/webp', data: b64(WEBP) } }]);
  });

  it('reads an ACP image block first, by its bytes whatever type it says', () => {
    const content = [{ type: 'content', content: { type: 'image', mimeType: 'image/png', data: b64(JPEG) } }];
    assert.deepEqual(callPictures({ content, rawOutput: { result: b64(PNG) } }), [{ data: { mediaType: 'image/jpeg', data: b64(JPEG) } }]);
  });

  it('takes the file Codex saved when it kept no base64 (fileId, savedPath or a resource link)', () => {
    assert.deepEqual(callPictures({ rawOutput: { status: 'completed', fileId: 'file_1', savedPath: '/home/u/.codex/generated_images/t/a.png' } }), [{ file: '/home/u/.codex/generated_images/t/a.png' }]);
    const content = [{ type: 'content', content: { type: 'resource_link', name: 'x', uri: '/home/u/.codex/generated_images/t/b.png' } }];
    assert.deepEqual(callPictures({ content, rawOutput: { fileId: 'file_2' } }), [{ file: '/home/u/.codex/generated_images/t/b.png' }]);
  });

  it('takes a picture linked as a file:// URI, and none from a call that only read an image', () => {
    const saved = path.resolve('/home/u/.codex/generated_images/t/a.png');
    const content = [{ type: 'content', content: { type: 'resource_link', name: 'a', uri: pathToFileURL(saved).href } }];
    assert.deepEqual(callPictures({ content, rawOutput: { fileId: 'f' } }), [{ file: saved }]);
    assert.deepEqual(callPictures({ kind: 'read', rawOutput: { result: b64(PNG) } }), [], 'view_image: looked at, not made');
  });

  it('takes the stem OpenCode’s background job saves to', () => {
    const output = 'Image job image_1 started in the background with openai/gpt-image-2. It will be saved as /tmp/opencode/images/ses_1/image_abc with the extension of its real format (.png, .jpg); the notice gives the exact path.';
    assert.deepEqual(callPictures({}, output), [{ stem: '/tmp/opencode/images/ses_1/image_abc' }]);
  });

  it('finds nothing in a call that made no picture', () => {
    assert.deepEqual(callPictures({ rawOutput: { exit_code: 0 } }, 'ok'), []);
    assert.deepEqual(callPictures({ rawOutput: { result: b64(WAVE) } }), [], 'a RIFF that is no WEBP');
    assert.deepEqual(callPictures({ rawOutput: { savedPath: 'relative.png' } }), [], 'only an absolute path');
    assert.deepEqual(callPictures({ rawOutput: { result: b64(Buffer.concat([PNG, Buffer.alloc(PICTURE_MAX_BYTES)])) } }), [], 'no bigger in base64 than as a file');
    assert.deepEqual(callPictures({ content: [{ type: 'content', content: { type: 'resource_link', uri: '/x/readme.md' } }] }), [], 'only a picture file');
  });
});

describe('textPictures', () => {
  it('finds the absolute paths of pictures in an agent’s words, once each', () => {
    const text = 'Done: /Users/u/.gemini/antigravity-cli/brain/b1/fox_17.jpg (see /Users/u/.gemini/antigravity-cli/brain/b1/fox_17.jpg). Not ./local.png nor /etc/passwd';
    assert.deepEqual(textPictures(text), [{ file: '/Users/u/.gemini/antigravity-cli/brain/b1/fox_17.jpg' }]);
    assert.deepEqual(textPictures('no picture here'), []);
    assert.deepEqual(textPictures('Image : [carre_bleu.jpg](file:///Users/u/.gemini/antigravity-cli/brain/b2/carre_bleu_1.jpg).'), [{ file: '/Users/u/.gemini/antigravity-cli/brain/b2/carre_bleu_1.jpg' }]);
    assert.deepEqual(textPictures('[x](file:///Users/u/My%20Pictures/a%20b.png)'), [{ file: '/Users/u/My Pictures/a b.png' }]);
    assert.deepEqual(textPictures('[x](file:///C:/Users/u/.gemini/antigravity-cli/brain/b/fox.jpg)'), [{ file: 'C:/Users/u/.gemini/antigravity-cli/brain/b/fox.jpg' }], 'a Windows file:// link');
    assert.deepEqual(textPictures('Saved: C:\\Users\\u\\.gemini\\antigravity-cli\\brain\\b\\fox.png'), [{ file: 'C:\\Users\\u\\.gemini\\antigravity-cli\\brain\\b\\fox.png' }], 'a bare Windows path');
  });
});

describe('readPicture', () => {
  it('reads a picture inside one of the agent’s folders', async () => {
    assert.deepEqual(await readPicture(path.join(folder, 'thread', 'one.png'), [folder]), { mediaType: 'image/png', data: b64(PNG) });
  });

  it('refuses a file outside the folders, through a link too, a file that is no picture, or one too big', async () => {
    assert.equal(await readPicture(path.join(outside, 'secret.png'), [folder]), null);
    assert.equal(await readPicture(path.join(folder, 'thread', 'link.png'), [folder]), null, 'a link out of the folder');
    assert.equal(await readPicture(path.join(folder, 'thread', '..', '..', 'elsewhere', 'secret.png'), [folder]), null);
    assert.equal(await readPicture(path.join(folder, 'thread', 'notes.png'), [folder]), null, 'its bytes are what count');
    assert.equal(await readPicture(path.join(folder, 'thread', 'missing.png'), [folder]), null);
    assert.equal(await readPicture(path.join(folder, 'thread', 'one.png'), []), null, 'no folder, no read');
    const big = path.join(folder, 'thread', 'big.png');
    writeFileSync(big, Buffer.concat([PNG, Buffer.alloc(PICTURE_MAX_BYTES)]));
    assert.equal(await readPicture(big, [folder]), null);
  });
});

describe('waitForPicture and resolvePictures', () => {
  it('waits for the file a background job saves under its stem, with the extension of its format', async () => {
    const stem = path.join(folder, 'thread', 'image_late');
    setTimeout(() => writeFileSync(`${stem}.jpg`, JPEG), 30);
    assert.deepEqual(await waitForPicture(stem, [folder], 2000, 10), { mediaType: 'image/jpeg', data: b64(JPEG) });
  });

  it('gives up after its time, or once the run is stopped', async () => {
    assert.equal(await waitForPicture(path.join(folder, 'thread', 'never'), [folder], 30, 10), null);
    assert.equal(await waitForPicture(path.join(folder, 'thread', 'never'), [folder], 60_000, 10, () => true), null);
  });

  it('keeps no more than PICTURE_MAX_COUNT pictures from one run', async () => {
    const many = Array.from({ length: PICTURE_MAX_COUNT + 3 }, (_, index) => ({ data: { mediaType: 'image/png' as const, data: b64(Buffer.concat([PNG, Buffer.from([index])])) } }));
    assert.equal((await resolvePictures(many, [folder])).length, PICTURE_MAX_COUNT);
  });

  it('keeps each picture once, whatever way it was named', async () => {
    const file = path.join(folder, 'thread', 'one.png');
    const found = await resolvePictures([{ data: { mediaType: 'image/png', data: b64(PNG) } }, { file }, { file: path.join(outside, 'secret.png') }], [folder]);
    assert.deepEqual(found, [{ mediaType: 'image/png', data: b64(PNG) }]);
  });
});

describe('pictureSize', () => {
  it('reads the width and height of a PNG, a JPEG, a WebP and a GIF', () => {
    assert.deepEqual(pictureSize(PNG), { width: 1254, height: 528 });
    assert.deepEqual(pictureSize(JPEG), { width: 256, height: 128 });
    assert.deepEqual(pictureSize(WEBP), { width: 1024, height: 576 });
    assert.deepEqual(pictureSize(GIF), { width: 320, height: 240 });
    assert.deepEqual(pictureSize(WAVE), {});
  });
});
