import assert from 'node:assert/strict';
import { afterEach, describe, it } from 'node:test';
import { call, formatted, GAP_MS, MAX_TEXT, PIECE, pieces, sendText, split, TelegramError } from './telegram.ts';

describe('a message for Telegram', () => {
  it('turns a Markdown link into a tappable label and leaves the rest as it is', () => {
    assert.deepEqual(formatted('Merged [app #12](https://github.com/acme/app/pull/12), see [PROJ-3](https://acme.atlassian.net/browse/PROJ-3).'), {
      text: 'Merged app #12, see PROJ-3.',
      entities: [
        { type: 'text_link', offset: 7, length: 7, url: 'https://github.com/acme/app/pull/12' },
        { type: 'text_link', offset: 20, length: 6, url: 'https://acme.atlassian.net/browse/PROJ-3' },
      ],
    });
  });

  it('sends a text without links unchanged, so Telegram finds its bare addresses itself', () => {
    assert.deepEqual(formatted('Done. https://example.com/a [not a link] (nor this)'), { text: 'Done. https://example.com/a [not a link] (nor this)' });
  });

  it('keeps bare addresses tappable next to links, without the punctuation that ends a sentence', () => {
    const { text, entities } = formatted('[PR](https://g.com/p/1) and https://env.example.com/changes/42.');
    assert.equal(text, 'PR and https://env.example.com/changes/42.');
    assert.deepEqual(entities?.[1], { type: 'url', offset: 7, length: 34 });
  });

  it('counts offsets in UTF-16 units, as Telegram does', () => {
    const { entities } = formatted('Prévu 🚀 [É-1](https://x.net/É-1)');
    assert.deepEqual(entities, [{ type: 'text_link', offset: 9, length: 3, url: 'https://x.net/É-1' }]);
  });

  it('never cuts a text: a longer one is for the caller to send in pieces', () => {
    const { text, entities } = formatted(`${'a'.repeat(5000)} [tail](https://x.net/t)`);
    assert.equal(text, `${'a'.repeat(5000)} tail`);
    assert.deepEqual(entities?.map((each) => each.type), ['text_link']);
    assert.equal(formatted('b'.repeat(5000)).text.length, 5000);
  });
});

describe('a long text for Telegram', () => {
  const whole = (parts: string[], source: string, max: number) => {
    assert.equal(parts.join(''), source);
    assert.ok(parts.every((part) => part.length > 0 && part.length <= max), parts.map((part) => part.length).join(' '));
  };

  it('leaves a short text whole, spaces around it included, and gives nothing for an empty one', () => {
    assert.deepEqual(split('  Done.\n'), ['  Done.\n']);
    assert.deepEqual(split(''), []);
  });

  it('cuts after a paragraph, else a line, else a word, and keeps the separator before the cut', () => {
    assert.deepEqual(split(`${'a'.repeat(50)}\n\n${'b'.repeat(10)}\n${'c'.repeat(30)}`, 80), [`${'a'.repeat(50)}\n\n`, `${'b'.repeat(10)}\n${'c'.repeat(30)}`]);
    assert.deepEqual(split(`${'a'.repeat(50)}\n${'b'.repeat(20)} ${'c'.repeat(30)}`, 80), [`${'a'.repeat(50)}\n`, `${'b'.repeat(20)} ${'c'.repeat(30)}`]);
    assert.deepEqual(split(`${'a'.repeat(50)} ${'b'.repeat(40)}`, 80), [`${'a'.repeat(50)} `, 'b'.repeat(40)]);
  });

  it('does not cut a word that fits in a message, even when the only space is near the start', () => {
    assert.deepEqual(split(`ab ${'c'.repeat(18)}`, 20), ['ab ', 'c'.repeat(18)]);
    assert.deepEqual(split(`ab\ncd ${'e'.repeat(18)}`, 20), ['ab\ncd ', 'e'.repeat(18)]);
  });

  it('gives back every character of words, lines and indentation', () => {
    const words = Array.from({ length: 300 }, (_, index) => `word${index}`).join(' ');
    whole(split(words, 100), words, 100);
    assert.ok(split(words, 100).slice(0, -1).every((part) => part.endsWith(' ')));
    const numbered = Array.from({ length: 200 }, (_, index) => `  line ${index}`).join('\n');
    const lines = `\n  ${numbered}\n\n\n  end  \n`;
    whole(split(lines, 90), lines, 90);
  });

  it('keeps a Markdown link in one piece', () => {
    const link = '[the pull request](https://github.com/acme/app/pull/12)';
    const text = `${'a'.repeat(40)} see ${link} now`;
    const parts = split(text, 60);
    assert.ok(parts.some((part) => part.includes(link)), parts.join('|'));
    whole(parts, text, 60);
  });

  it('cuts a link longer than a message rather than looping on it', () => {
    const text = `[long](https://example.com/${'a'.repeat(100)}) end`;
    const parts = split(text, 30);
    assert.equal(parts[0], text.slice(0, 30));
    whole(parts, text, 30);
  });

  it('cuts a text without spaces at the limit, never inside a character', () => {
    assert.deepEqual(split(`${'a'.repeat(9)}🚀${'b'.repeat(10)}`, 10), ['a'.repeat(9), `🚀${'b'.repeat(8)}`, 'bb']);
    const segmenter = new Intl.Segmenter(undefined, { granularity: 'grapheme' });
    for (const character of ['👨‍👩‍👧‍👦', '🇫🇷', 'é', 'x']) {
      const text = `a${character.repeat(100)}`;
      const boundaries = new Set([...segmenter.segment(text)].map((segment) => segment.index));
      const parts = split(text, 30);
      whole(parts, text, 30);
      let at = 0;
      for (const part of parts) {
        assert.ok(boundaries.has(at), `${character} cut at ${at}`);
        at += part.length;
      }
    }
  });

  it('cuts a character bigger than a message, but not inside a surrogate pair, and always moves on', () => {
    const giant = `e${'\u0301'.repeat(50)}`;
    whole(split(giant, 10), giant, 10);
    const joined = Array.from({ length: 10 }, () => '👩').join('\u200d');
    const parts = split(joined, 10);
    whole(parts, joined, 10);
    assert.ok(parts.every((part) => !/\p{Surrogate}/u.test(part)));
    assert.equal(split('🚀🚀', 1).join(''), '🚀🚀');
  });
});

describe('a text in numbered messages', () => {
  const body = (piece: string) => piece.slice(piece.indexOf('\n') + 1);

  it('goes as it is when Telegram takes it whole', () => {
    const text = 'a'.repeat(MAX_TEXT);
    assert.deepEqual(pieces(text), [text]);
  });

  it('goes as numbered messages, the header first, when it is one character too long', () => {
    const parts = pieces('a'.repeat(MAX_TEXT + 1));
    assert.equal(parts.length, 2);
    assert.deepEqual(parts.map((part) => part.slice(0, part.indexOf('\n'))), ['1/2', '2/2']);
    assert.equal(parts.map(body).join(''), 'a'.repeat(MAX_TEXT + 1));
  });

  it('gives six messages for 20,000 characters, each with room left on it', () => {
    const text = 'word '.repeat(4000);
    const parts = pieces(text);
    assert.equal(parts.length, 6);
    assert.ok(parts.every((part) => part.length <= PIECE));
    assert.equal(parts.map(body).join(''), text);
  });

  it('leaves a second between two messages to the same chat', () => {
    assert.equal(GAP_MS, 1000);
  });
});

describe('a call to Telegram', () => {
  const realFetch = globalThis.fetch;
  afterEach(() => { globalThis.fetch = realFetch; });
  const reply = (body: unknown) => new Response(JSON.stringify(body), { headers: { 'Content-Type': 'application/json' } });

  it('waits for retry_after and tries again when Telegram says too many requests', async () => {
    let calls = 0;
    globalThis.fetch = (async () => (++calls < 3
      ? reply({ ok: false, error_code: 429, description: 'Too Many Requests: retry after 0', parameters: { retry_after: 0 } })
      : reply({ ok: true, result: { message_id: 7 } }))) as typeof fetch;
    assert.deepEqual(await call('token', 'sendMessage', { text: 'hi' }), { message_id: 7 });
    assert.equal(calls, 3);
  });

  it('gives up after a few tries, or at once on another error', async () => {
    let calls = 0;
    globalThis.fetch = (async () => { calls++; return reply({ ok: false, error_code: 429, description: 'Too Many Requests', parameters: { retry_after: 0 } }); }) as typeof fetch;
    await assert.rejects(call('token', 'sendMessage'), (error: unknown) => error instanceof TelegramError && error.code === 429 && error.retryAfter === 0);
    assert.equal(calls, 4);
    calls = 0;
    globalThis.fetch = (async () => { calls++; return reply({ ok: false, error_code: 400, description: 'Bad Request' }); }) as typeof fetch;
    await assert.rejects(call('token', 'sendMessage'), (error: unknown) => error instanceof TelegramError && error.code === 400);
    assert.equal(calls, 1);
  });

  it('does not wait longer than a minute', async () => {
    let calls = 0;
    globalThis.fetch = (async () => { calls++; return reply({ ok: false, error_code: 429, description: 'Too Many Requests', parameters: { retry_after: 3600 } }); }) as typeof fetch;
    await assert.rejects(call('token', 'sendMessage'));
    assert.equal(calls, 1);
  });

  it('sends a file with its caption as it is', async () => {
    let form: FormData | undefined;
    globalThis.fetch = (async (_url: unknown, init?: RequestInit) => { form = init?.body as FormData; return reply({ ok: true, result: { message_id: 7 } }); }) as typeof fetch;
    await sendText('token', 1, 'request.txt', 'whole', 'c'.repeat(2000));
    assert.equal(String(form?.get('caption')).length, 2000, 'Telegram refuses a caption too long rather than the bot cutting it');
  });
});
