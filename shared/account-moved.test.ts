import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { accountMoved } from './protocol.ts';

describe('accountMoved', () => {
  it('is true only when signed in as another email than the pinned one', () => {
    assert.equal(accountMoved({ loggedIn: true, email: 'work@example.com', pinnedEmail: 'me@example.com' }), true);
    assert.equal(accountMoved({ loggedIn: true, email: 'Me@Example.com', pinnedEmail: 'me@example.com' }), false);
    assert.equal(accountMoved({ loggedIn: true, email: 'me@example.com' }), false);
    assert.equal(accountMoved({ loggedIn: false, pinnedEmail: 'me@example.com' }), false);
    assert.equal(accountMoved({ loggedIn: true, email: '', pinnedEmail: 'me@example.com' }), false);
  });
});
