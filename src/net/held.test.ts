import assert from 'node:assert/strict';
import { beforeEach, describe, it } from 'node:test';
import type { ClientMessage } from '../../shared/protocol.ts';
import type { Attachment } from '../state/waiting-files.ts';
import { createHeld, patienceFor, RESEND_WITHIN_MS, SILENCE_MS } from './held.ts';

const kept = new Map<string, string>();
Object.assign(globalThis, { localStorage: { getItem: (key: string) => kept.get(key) ?? null, setItem: (key: string, value: string) => { kept.set(key, value); } } });

const say = (text: string, more: object = {}): ClientMessage => ({ t: 'send', sessionId: 's1', text, ...more });
const texts = (list: readonly { message: ClientMessage }[]) => list.map(({ message }) => (message.t === 'send' ? message.text : message.t));

describe('a message sent and not taken yet', () => {
  beforeEach(() => kept.clear());

  it('is sent again, under the same number, when the connection comes back to the same server', () => {
    const page = createHeld();
    const first = page.track(say('one'), 'boot-1', 1000);
    page.track(say('two'), 'boot-1', 1001);
    page.took(first!);
    const { again, lost } = page.reconnected('boot-1', 5000);
    assert.deepEqual([texts(again), texts(lost)], [['two'], []]);
    page.took(again[0]!.mid);
    assert.deepEqual(page.reconnected('boot-1', 6000), { again: [], lost: [] });
  });

  it('comes back to its field, with its files, when the server started anew or too long went by', () => {
    const page = createHeld();
    const picture = { id: 1, kind: 'image', name: 'a.png' } as Attachment;
    page.track(say('look', { images: [{ mediaType: 'image/png', data: 'QQ==' }] }), 'boot-1', 1000);
    page.attach('s1', [picture]);
    const { again, lost } = page.reconnected('boot-2', 2000);
    assert.deepEqual([again, texts(lost), lost[0]!.attachments], [[], ['look'], [picture]]);
    page.track(say('late'), 'boot-2', 3000);
    assert.deepEqual(texts(page.reconnected('boot-2', 3001 + RESEND_WITHIN_MS).lost), ['late']);
    assert.deepEqual(page.reconnected('boot-2', 4000), { again: [], lost: [] });
  });

  it('outlives a page closed by the phone, and is given back once', () => {
    createHeld().track(say('typed in a tunnel'), 'boot-1', 1000);
    assert.deepEqual(texts(createHeld().reconnected('boot-1', 2000).again), ['typed in a tunnel']);
    assert.deepEqual(texts(createHeld().reconnected('boot-2', 3000).lost), ['typed in a tunnel']);
    assert.deepEqual(createHeld().reconnected('boot-2', 4000), { again: [], lost: [] });
  });

  it('is not given back by two tabs', () => {
    const [one, other] = [createHeld(), createHeld()];
    one.track(say('hello'), 'boot-1', 1000);
    assert.equal(other.reconnected('boot-2', 2000).lost.length, 1);
    assert.equal(one.reconnected('boot-2', 2000).lost.length, 0);
  });

  it('watches what only tells the server something, without sending it again', () => {
    const page = createHeld();
    assert.equal(page.track({ t: 'getLogs' }, 'boot-1', 500), null);
    assert.equal(page.waitingSince(), null);
    const mid = page.track({ t: 'presence', active: true }, 'boot-1', 1000);
    assert.equal(page.waitingSince(), 1000);
    assert.deepEqual(page.reconnected('boot-1', 2000), { again: [], lost: [] });
    page.took(mid!);
    assert.equal(page.waitingSince(), null);
  });
});

describe('a connection that says nothing', () => {
  it('is left after a while, later when a long message is on its way', () => {
    assert.equal(patienceFor(0), SILENCE_MS);
    assert.equal(patienceFor(5_000_000), SILENCE_MS + 200_000);
  });
});
