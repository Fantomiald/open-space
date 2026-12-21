import assert from 'node:assert/strict';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { after, describe, it } from 'node:test';
import { ConversationTags } from './conversation-tags.ts';

const base = mkdtempSync(path.join(os.tmpdir(), 'office-conversations-'));
after(() => rmSync(base, { recursive: true, force: true, maxRetries: 10 }));

describe('what a conversation keeps when its session leaves', () => {
  it('keeps the title of its session with its tags, read back after a restart', async () => {
    const file = path.join(base, 'kept.json');
    const kept = new ConversationTags(file);
    await kept.set('a', ['lilies'], 'Landing page de Noël');
    await kept.set('b', [], 'Bug de connexion Google');
    const read = new ConversationTags(file);
    await read.load();
    assert.deepEqual(read.get('a'), ['lilies']);
    assert.equal(read.title('a'), 'Landing page de Noël');
    assert.equal(read.get('b'), undefined);
    assert.equal(read.title('b'), 'Bug de connexion Google');
  });

  it('reads a file written before titles were kept', async () => {
    const file = path.join(base, 'older.json');
    writeFileSync(file, JSON.stringify({ conversations: { a: { tags: ['ok'] } } }));
    const read = new ConversationTags(file);
    await read.load();
    assert.deepEqual(read.get('a'), ['ok']);
    assert.equal(read.title('a'), undefined);
  });

  it('forgets a conversation left with neither tags nor title', async () => {
    const file = path.join(base, 'forget.json');
    const kept = new ConversationTags(file);
    await kept.set('a', ['ok'], 'Titre');
    await kept.set('a', []);
    const read = new ConversationTags(file);
    await read.load();
    assert.equal(read.get('a'), undefined);
    assert.equal(read.title('a'), undefined);
  });

  it('renames a tag in every conversation that has it, kept after a restart', async () => {
    const file = path.join(base, 'renamed.json');
    const kept = new ConversationTags(file);
    await kept.set('a', ['Pro', 'PDF'], 'Titre');
    await kept.set('b', ['work', 'Pro']);
    await kept.set('c', ['Perso']);
    await kept.renameTag('pro', 'Work');
    const read = new ConversationTags(file);
    await read.load();
    assert.deepEqual(read.get('a'), ['Work', 'PDF']);
    assert.deepEqual(read.get('b'), ['work']);
    assert.deepEqual(read.get('c'), ['Perso']);
    assert.equal(read.title('a'), 'Titre');
  });
});
