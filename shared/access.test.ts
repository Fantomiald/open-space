import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { accessNews, serveAgain, tailscaleState, RESERVE_MAX, RESERVE_WINDOW_MS, type AccessState, type AccessWatch, type TailscaleFacts } from './access.ts';

const NAME = 'studio.tail0000aa.ts.net';
const seen: TailscaleFacts = { enabled: true, checked: true, installed: true, name: NAME, serve: { name: NAME, ok: true } };

describe('the Tailscale access', () => {
  it('is ready with its address once Tailscale serves this computer’s name', () => {
    assert.deepEqual(tailscaleState(seen), { state: 'ready', address: `https://${NAME}` });
  });

  it('is off when switched off, whatever Tailscale does', () => {
    assert.deepEqual(tailscaleState({ ...seen, enabled: false }), { state: 'off' });
  });

  it('waits, with the step that is missing, whenever something is', () => {
    const reasons = [
      tailscaleState({ ...seen, checked: false }),
      tailscaleState({ ...seen, installed: false }),
      tailscaleState({ ...seen, name: null }),
      tailscaleState({ ...seen, serve: null }),
      // served under the name it had before (renamed since)
      tailscaleState({ ...seen, serve: { name: 'old.tail0000aa.ts.net', ok: true } }),
      tailscaleState({ ...seen, serve: { name: NAME, error: 'Serve is not enabled on your tailnet. To enable, visit: https://login.tailscale.com/f/serve?node=x' } }),
      tailscaleState({ ...seen, serve: { name: NAME, error: 'Command failed: tailscale serve (killed by SIGTERM)' } }),
      tailscaleState({ ...seen, serve: { name: NAME, error: 'permission denied' } }),
    ].map((state) => (state.state === 'waiting' ? state.reason : state.state));
    assert.deepEqual(reasons, ['starting', 'noTailscale', 'signedOut', 'starting', 'starting', 'httpsOff', 'httpsOff', 'failed']);
  });

  it('says what went wrong when it is nothing it knows', () => {
    assert.deepEqual(tailscaleState({ ...seen, serve: { name: NAME, error: 'permission denied' } }), { state: 'waiting', reason: 'failed', detail: 'permission denied' });
  });
});


describe('the news of the phone’s access, outside Settings', () => {
  const READY: AccessState = { state: 'ready', address: `https://${NAME}` };
  const STOPPED: AccessState = { state: 'waiting', reason: 'signedOut' };
  const STARTING: AccessState = { state: 'waiting', reason: 'starting' };
  const START = 1_000_000;
  /** The news told along a run of states seen, each `step` ms after the last, from the start. */
  const told = (states: AccessState[], step = 7_000) => {
    let watch: AccessWatch = { known: null, since: START };
    return states.map((state, index) => {
      const next = accessNews(watch, state, START + (index + 1) * step);
      watch = next.watch;
      return next.news;
    });
  };

  it('tells once that it went down, once that it came back, nothing on the polls between', () => {
    assert.deepEqual(told([READY, STOPPED, STOPPED, STOPPED, READY, READY]), [null, 'lost', null, null, 'back', null]);
  });

  it('tells nothing at the start while it is only starting, nor once it gets ready', () => {
    assert.deepEqual(told([STARTING, STARTING, READY]), [null, null, null]);
  });

  it('at the start, tells that it does not work only once a minute went by (Tailscale launched later in the morning)', () => {
    assert.deepEqual(told([STOPPED, STOPPED, STOPPED], 25_000), [null, null, 'lost']);
    assert.deepEqual(told([STOPPED, READY], 25_000), [null, null]);
  });

  it('tells nothing of the access switched off, and gives it a minute again once switched back on', () => {
    assert.deepEqual(told([READY, { state: 'off' }, STOPPED, READY]), [null, null, null, null]);
  });
});

describe('serving the address again when another program takes it', () => {
  it('serves again twice within ten minutes, then stops so the two programs do not fight', () => {
    let times: number[] = [];
    const answers = [0, 30_000, 60_000, 90_000].map((now) => {
      const next = serveAgain(times, now);
      times = next.times;
      return next.serve;
    });
    assert.deepEqual(answers, [true, true, false, false]);
    assert.equal(RESERVE_MAX, 2);
  });

  it('counts only what is within the window: it serves again once the old ones are older than ten minutes', () => {
    assert.equal(serveAgain([0, 30_000], RESERVE_WINDOW_MS).serve, true);
    assert.equal(serveAgain([0, 30_000], RESERVE_WINDOW_MS - 1).serve, false);
  });

  it('is waiting, with its own reason, while taken', () => {
    assert.deepEqual(tailscaleState({ ...seen, taken: true }), { state: 'waiting', reason: 'taken' });
  });
});
