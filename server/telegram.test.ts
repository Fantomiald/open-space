import assert from 'node:assert/strict';
import { afterEach, describe, it } from 'node:test';
import { call, formatted, split, TelegramError } from './telegram.ts';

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

  it('cuts a long text to the limit and drops the links that no longer fit whole', () => {
    const { text, entities } = formatted(`${'a'.repeat(20)} [tail](https://x.net/t)`, 23);
    assert.equal(text.length, 23);
    assert.equal(entities, undefined);
  });
});

describe('a long text for Telegram', () => {
  it('leaves a short text whole', () => {
    assert.deepEqual(split('Done.'), ['Done.']);
  });

  it('cuts between paragraphs, then lines, then words, never past the limit', () => {
    const paragraphs = `${'a'.repeat(60)}\n\n${'b'.repeat(30)} ${'c'.repeat(30)}`;
    assert.deepEqual(split(paragraphs, 80), ['a'.repeat(60), `${'b'.repeat(30)} ${'c'.repeat(30)}`]);
    const words = Array.from({ length: 300 }, (_, index) => `word${index}`).join(' ');
    const parts = split(words, 100);
    assert.ok(parts.every((part) => part.length <= 100 && !part.startsWith(' ') && !part.endsWith(' ')));
    assert.equal(parts.join(' '), words);
  });

  it('keeps a Markdown link in one piece', () => {
    const text = `${'a'.repeat(40)} see [the pull request](https://github.com/acme/app/pull/12) now`;
    const parts = split(text, 60);
    assert.ok(parts.some((part) => part.includes('[the pull request](https://github.com/acme/app/pull/12)')), parts.join('|'));
  });

  it('cuts a text without spaces at the limit, without splitting an emoji', () => {
    const parts = split(`${'a'.repeat(9)}🚀${'b'.repeat(10)}`, 10);
    assert.equal(parts[0], 'a'.repeat(9));
    assert.ok(parts[1]!.startsWith('🚀'));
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
});
