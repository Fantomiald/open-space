import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { formatted } from './telegram.ts';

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
