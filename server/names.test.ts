import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { draftTitle } from './names.ts';

describe('the draft title of a new session', () => {
  it('takes the first words of the first message, with a capital', () => {
    assert.equal(draftTitle('salut ca va tu fais quoi'), 'Salut ca va tu fais quoi');
  });
  it('cuts a long message on a word, under 30 characters', () => {
    const title = draftTitle('refais le readme avec les nouvelles captures et le logo');
    assert.equal(title, 'Refais le readme avec les…');
    assert.ok(title.length <= 31);
  });
  it('keeps the first line and its spaces tidy', () => {
    assert.equal(draftTitle('\n  fix   the build\nthen ship it'), 'Fix the build');
  });
  it('cuts a word with no space in it', () => {
    assert.equal(draftTitle('x'.repeat(40)), `X${'x'.repeat(29)}…`);
  });
  it('gives nothing for an empty message', () => {
    assert.equal(draftTitle('  \n '), '');
  });
});
