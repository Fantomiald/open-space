import assert from 'node:assert/strict';
import { chmodSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { after, describe, it } from 'node:test';
import { createTranscriber, findBinary, VoiceUnavailable } from './voice.ts';

const base = mkdtempSync(path.join(os.tmpdir(), 'voice-'));
after(() => rmSync(base, { recursive: true, force: true, maxRetries: 10 }));

const script = (name: string, body: string) => {
  const file = path.join(base, name);
  writeFileSync(file, `#!/bin/sh\n${body}\n`);
  chmodSync(file, 0o755);
  return file;
};

describe('voice messages', { skip: process.platform === 'win32' }, () => {
  it('finds a tool on the PATH, and says when it is nowhere', () => {
    const ffmpeg = script('ffmpeg', 'exit 0');
    assert.equal(findBinary('ffmpeg', base), ffmpeg);
    assert.equal(findBinary('no-such-tool-here', base), null);
  });

  it('names the tools missing', async () => {
    const transcribe = createTranscriber((name) => (name === 'ffmpeg' ? '/bin/echo' : null));
    await assert.rejects(transcribe(Buffer.from('ogg'), 'fr-FR'), (error: unknown) => error instanceof VoiceUnavailable && error.missing.join() === 'yap');
  });

  it('converts the voice to a WAV, then gives what yap heard on one line', async () => {
    const ffmpeg = script('fake-ffmpeg', 'for last; do :; done; cp "$6" "$last"');
    const yap = script('fake-yap', 'echo "$1 $2 $3"; echo "  bonjour   JD  "; test -s "$4"');
    const transcribe = createTranscriber((name) => (name === 'ffmpeg' ? ffmpeg : yap));
    assert.equal(await transcribe(Buffer.from('ogg bytes'), 'fr-FR'), 'transcribe --locale fr-FR bonjour JD');
  });
});
