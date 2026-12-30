import assert from 'node:assert/strict';
import { beforeEach, describe, it } from 'node:test';
import type { ClientMessage } from '../../shared/protocol.ts';
import type { Attachment } from '../state/waiting-files.ts';
import { createHeld, isTextOnly, patienceFor, RESEND_WITHIN_MS, SILENCE_MS, SLOW_TO_LEAVE_MS, type Said } from './held.ts';

const kept = new Map<string, string>();
Object.assign(globalThis, { localStorage: { getItem: (key: string) => kept.get(key) ?? null, setItem: (key: string, value: string) => { kept.set(key, value); } } });

const say = (text: string, more: object = {}): Said => ({ t: 'send', sessionId: 's1', text, ...more });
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

  it('comes back to its field, with its files, when the server started anew', () => {
    const page = createHeld();
    const picture = { id: 1, kind: 'image', name: 'a.png' } as Attachment;
    page.track(say('look', { images: [{ mediaType: 'image/png', data: 'QQ==' }] }), 'boot-1', 1000);
    page.attach('s1', [picture]);
    const { again, lost } = page.reconnected('boot-2', 2000);
    assert.deepEqual([again, texts(lost), lost[0]!.attachments], [[], ['look'], [picture]]);
    assert.deepEqual(page.reconnected('boot-2', 4000), { again: [], lost: [] });
  });

  it('is sent again however long the cut was, when an answer to a question no longer is', () => {
    const page = createHeld();
    page.track(say('late'), 'boot-1', 1000);
    page.track({ t: 'answer', sessionId: 's1', requestId: 'r1', decision: 'allow' }, 'boot-1', 1000);
    const { again, lost } = page.reconnected('boot-1', 1001 + RESEND_WITHIN_MS);
    assert.deepEqual([texts(again), texts(lost)], [['late'], ['answer']]);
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

describe('a message written with no connection', () => {
  beforeEach(() => kept.clear());
  const shown = (page: ReturnType<typeof createHeld>, live = false, now = 0) => page.unsent(live, now).map(({ text, state }) => [text, state]);

  it('waits, page closed or not, and is neither sent again nor given back before it left', () => {
    createHeld().keepForLater(say('in the metro'), 1000);
    const reopened = createHeld();
    assert.deepEqual(reopened.reconnected('boot-2', 9_000_000), { again: [], lost: [] });
    assert.deepEqual(texts(reopened.waiting()), ['in the metro']);
    assert.deepEqual(shown(reopened, true), [['in the metro', 'waiting']]);
  });

  it('leaves in the order it was written, once', () => {
    const page = createHeld();
    page.keepForLater(say('one'), 1000);
    page.keepForLater(say('two'), 1001);
    const [one, two] = page.waiting();
    assert.deepEqual(texts([one!, two!]), ['one', 'two']);
    page.leaves(one!.mid, 'boot-1', 5000);
    assert.deepEqual(texts(page.waiting()), ['two']);
    page.took(one!.mid);
    assert.deepEqual(page.reconnected('boot-1', 6000), { again: [], lost: [] });
    assert.deepEqual(texts(page.waiting()), ['two']);
  });

  it('cut again as it left, goes under the same number to the same server, and comes back from another', () => {
    const page = createHeld();
    page.keepForLater(say('twice cut'), 1000);
    const { mid } = page.waiting()[0]!;
    page.leaves(mid, 'boot-1', 2000);
    assert.deepEqual(page.reconnected('boot-1', 3000).again.map((each) => each.mid), [mid]);
    assert.deepEqual(texts(page.reconnected('boot-2', 4000).lost), ['twice cut']);
  });

  it('can be taken back until it leaves, from any tab', () => {
    const [one, other] = [createHeld(), createHeld()];
    one.keepForLater(say('changed my mind'), 1000);
    one.keepForLater(say('gone already'), 1001);
    const [first, second] = one.waiting();
    assert.equal(other.withdraw(first!.mid), true);
    assert.deepEqual(texts(one.waiting()), ['gone already']);
    assert.equal(one.withdraw(first!.mid), false);
    other.leaves(second!.mid, 'boot-1', 2000);
    assert.equal(one.withdraw(second!.mid), false);
    assert.deepEqual(one.waiting(), []);
  });

  it('is kept by the page where the browser stores nothing', () => {
    const { setItem } = localStorage;
    localStorage.setItem = () => { throw new Error('full'); };
    try {
      const page = createHeld();
      page.keepForLater(say('private'), 1000);
      assert.deepEqual(texts(page.waiting()), ['private']);
      page.leaves(page.waiting()[0]!.mid, 'boot-1', 2000);
      assert.deepEqual(texts(page.reconnected('boot-1', 3000).again), ['private']);
    } finally { localStorage.setItem = setItem; }
  });

  it('is told from one that left and was not confirmed, shown only once that lasts or the connection is cut', () => {
    const page = createHeld();
    page.track(say('on its way'), 'boot-1', 1000);
    assert.deepEqual(shown(page, true, 1500), []);
    assert.deepEqual(shown(page, true, 1001 + SLOW_TO_LEAVE_MS), [['on its way', 'unconfirmed']]);
    assert.deepEqual(shown(page, false, 1500), [['on its way', 'unconfirmed']]);
  });

  it('holds text alone', () => {
    assert.equal(isTextOnly(say('text')), true);
    assert.equal(isTextOnly(say('look', { images: [{ mediaType: 'image/png', data: 'QQ==' }] })), false);
    assert.equal(isTextOnly(say('read', { files: ['f1'] })), false);
  });
});

describe('a connection that says nothing', () => {
  it('is left after a while, later when a long message is on its way', () => {
    assert.equal(patienceFor(0), SILENCE_MS);
    assert.equal(patienceFor(5_000_000), SILENCE_MS + 200_000);
  });
});
