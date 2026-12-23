import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { noticeShown, type NoticeFacts } from './notice-cards.ts';

const quiet: NoticeFacts = { signedOut: false, limit: false, blocked: false, ready: null, updateDismissed: '', canRestart: true, phoneDone: false, phonePossible: true, devices: 0, looked: false, starDue: false };

describe('the notice cards', () => {
  it('shows a ready update at once, before anything else', () => {
    assert.equal(noticeShown({ ...quiet, ready: '2.2.0' }), 'update');
    assert.equal(noticeShown({ ...quiet, ready: '2.2.0', looked: true, starDue: true }), 'update');
  });

  it('does not show a version again after « Later », but the next one', () => {
    assert.equal(noticeShown({ ...quiet, ready: '2.2.0', updateDismissed: '2.2.0' }), null);
    assert.equal(noticeShown({ ...quiet, ready: '2.2.1', updateDismissed: '2.2.0' }), 'update');
  });

  it('shows no update where it cannot restart the app', () => {
    assert.equal(noticeShown({ ...quiet, ready: '2.2.0', canRestart: false }), null);
  });

  it('offers to link a phone once a finished session was looked at, and only once', () => {
    assert.equal(noticeShown(quiet), null);
    assert.equal(noticeShown({ ...quiet, looked: true }), 'phone');
    assert.equal(noticeShown({ ...quiet, looked: true, phoneDone: true }), null);
  });

  it('never offers a phone already linked nor where a phone cannot be linked', () => {
    assert.equal(noticeShown({ ...quiet, looked: true, devices: 1 }), null);
    assert.equal(noticeShown({ ...quiet, looked: true, phonePossible: false }), null);
  });

  it('asks what the sessions a limit stopped do before anything else, even over a waiting permission', () => {
    assert.equal(noticeShown({ ...quiet, limit: true, ready: '2.2.0' }), 'limit');
    assert.equal(noticeShown({ ...quiet, limit: true, blocked: true }), 'limit');
  });

  it('asks to sign in again before anything else, even over a limit or a waiting permission', () => {
    assert.equal(noticeShown({ ...quiet, signedOut: true, limit: true, blocked: true }), 'signedOut');
  });

  it('shows nothing else while a session waits for a permission or an answer', () => {
    assert.equal(noticeShown({ ...quiet, blocked: true, ready: '2.2.0' }), null);
  });

  it('asks for the star last', () => {
    assert.equal(noticeShown({ ...quiet, looked: true, starDue: true }), 'phone');
    assert.equal(noticeShown({ ...quiet, looked: true, starDue: true, phoneDone: true }), 'star');
    assert.equal(noticeShown({ ...quiet, starDue: true, phoneDone: true }), null);
  });
});
