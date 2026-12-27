import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { accountsBrowserOfLane, accountsLanes, usedAccountsLane, browserActionOf, browserLanes, browserTool, drivesBrowser, floatsOutOfSight, isBrowserTool, keyboardLift, KEYS_GUARD, launchedByLooking, modifiersOf, NO_ZOOM, pagePixels, pictureFraction, shownLane, testersAtWork, typedSince, zoomAt } from './browser.ts';
import { CHROME_LANE, SHARED_LANE } from '../../shared/browser.ts';

describe('the picture of a session’s browser', () => {
  const box = { left: 100, top: 50, width: 800, height: 600 };
  const page = { width: 1280, height: 800 };

  it('finds the point of the page under the pointer, the picture centred in its box', () => {
    // 800 wide: the picture is 800 × 500, with 50 px bands above and under it
    assert.deepEqual(pictureFraction(box, page, { x: 500, y: 350 }), { x: 0.5, y: 0.5 });
    assert.deepEqual(pictureFraction(box, page, { x: 100, y: 100 }), { x: 0, y: 0 });
  });

  it('finds nothing over a band, nor before the first picture', () => {
    assert.equal(pictureFraction(box, page, { x: 500, y: 60 }), null);
    assert.equal(pictureFraction(box, { width: 0, height: 0 }, { x: 500, y: 350 }), null);
  });

  it('knows the tools of a Playwright server, whatever its name', () => {
    assert.equal(isBrowserTool('mcp__playwright__browser_click'), true);
    assert.equal(isBrowserTool('mcp__web__browser_navigate'), true);
    assert.equal(isBrowserTool('Bash'), false);
    assert.equal(isBrowserTool('mcp__posthog__exec'), false);
  });

  it('turns what a phone’s keyboard did to its field into letters and erasures', () => {
    const typed = (before: string, after: string) => { const { erased, text } = typedSince(KEYS_GUARD + before, after); return [erased, text]; };
    assert.deepEqual(typed('', `${KEYS_GUARD}a`), [0, 'a']);
    assert.deepEqual(typed('e', `${KEYS_GUARD}é`), [1, 'é']);
    assert.deepEqual(typed('helo', `${KEYS_GUARD}hello `), [1, 'lo ']);
    assert.deepEqual(typed('a👨‍👩‍👧', `${KEYS_GUARD}a`), [1, '']);
    assert.deepEqual(typed('', ''), [1, '']);
    assert.deepEqual(typed('ab', ''), [2, '']);
    assert.deepEqual(typed('', 'saved by a manager'), [0, 'saved by a manager']);
  });

  it('moves the page up by as little as keeps the tapped point over the keyboard', () => {
    assert.equal(keyboardLift(100, 0, 300, 700), 0);
    assert.equal(keyboardLift(600, 0, 300, 700), 364);
    assert.equal(keyboardLift(690, 0, 300, 700), 400);
    assert.equal(keyboardLift(400, 364, 300, 700), 336);
    assert.equal(keyboardLift(600, 0, 700, 700), 0);
  });

  it('sums the modifier keys as CDP counts them', () => {
    assert.equal(modifiersOf({ altKey: false, ctrlKey: false, metaKey: true, shiftKey: true }), 12);
  });
});

describe('whether a session drives its browser', () => {
  const tool = (id: number, name: string, agent: string | null = null) => ({ id, kind: 'tool' as const, at: id, tool: name, detail: '', author: null, agent, ok: true, callId: String(id) });
  const turn = (id: number) => ({ id, kind: 'turn' as const, at: id, ok: true, stopped: false, ms: 1, startId: 0 });

  it('says so from its last tool of the turn, even between two calls', () => {
    assert.equal(drivesBrowser([tool(1, 'Bash'), tool(2, 'mcp__playwright__browser_click')]), true);
    assert.equal(drivesBrowser([tool(1, 'mcp__playwright__browser_click'), tool(2, 'Edit')]), false);
  });

  it('not once the turn is over, nor for a sub-agent’s tools', () => {
    assert.equal(drivesBrowser([tool(1, 'mcp__playwright__browser_click'), turn(2)]), false);
    assert.equal(drivesBrowser([tool(1, 'Bash'), tool(2, 'mcp__playwright__browser_click', 'agent-1')]), false);
  });

  it('tells which tool, the session’s or a tester’s, and what it does', () => {
    const items = [tool(1, 'mcp__playwright__browser_navigate'), tool(2, 'mcp__playwright__browser_type', 'agent-1'), tool(3, 'Bash', 'agent-2')];
    assert.equal(browserTool(items), 'mcp__playwright__browser_navigate');
    assert.equal(browserTool(items, 'agent-1'), 'mcp__playwright__browser_type');
    assert.equal(browserTool(items, 'agent-2'), null);
    assert.equal(browserActionOf('mcp__shared-browser__browser_take_screenshot'), 'take_screenshot');
  });

  it('tells the action at work when several were sent at once: the earliest without a result', () => {
    const pending = (id: number, name: string) => ({ ...tool(id, name), ok: null });
    const sent = [tool(1, 'mcp__playwright__browser_click'), pending(2, 'mcp__playwright__browser_wait_for'), pending(3, 'mcp__playwright__browser_click'), pending(4, 'mcp__playwright__browser_type')];
    assert.equal(browserTool(sent), 'mcp__playwright__browser_wait_for');
    assert.equal(browserTool([tool(1, 'mcp__playwright__browser_click'), tool(2, 'mcp__playwright__browser_type')]), 'mcp__playwright__browser_type');
  });
});

describe('the testers of a session', () => {
  it('are found by the lane of each sub-agent at work', () => {
    assert.deepEqual(testersAtWork([
      { id: 'a', name: 'Checkout', type: 'browser-tester-2' },
      { id: 'b', name: 'Search', type: 'Explore' },
      { id: 'c', name: 'Sign up', type: 'browser-tester-1' },
    ]), [2, 1]);
  });
});

describe('the browsers of a session to pick from', () => {
  const both = [SHARED_LANE, CHROME_LANE];

  it('offers its own, its testers’ running, then the browsers of the user’s accounts, always', () => {
    assert.deepEqual(browserLanes([2, 0], both), [0, 2, SHARED_LANE, CHROME_LANE]);
    assert.deepEqual(browserLanes([SHARED_LANE, 1], both), [0, 1, SHARED_LANE, CHROME_LANE]);
    assert.deepEqual(browserLanes([2, 0], []), [0, 2]);
    assert.deepEqual(browserLanes([SHARED_LANE, 0], []), [0], 'the shared browser left running is not offered to a folder not trusted');
  });

  it('shows a browser of the accounts when picked even before it runs, a tester’s only while it runs', () => {
    assert.equal(shownLane(SHARED_LANE, [0], both), SHARED_LANE);
    assert.equal(shownLane(CHROME_LANE, [0], both), CHROME_LANE);
    assert.equal(shownLane(SHARED_LANE, [0, SHARED_LANE], []), 0);
    assert.equal(shownLane(3, [0], both), 0);
    assert.equal(shownLane(3, [0, 3], both), 3);
    assert.equal(shownLane(0, [2], both), 2);
  });

  it('offers both browsers of the accounts to a trusted folder, and marks the one the session uses', () => {
    assert.deepEqual(accountsLanes(false, true), both);
    assert.deepEqual(accountsLanes(false, false), [CHROME_LANE], 'no shared browser without a Chrome to run it; the user’s Chrome needs none of Snowkite’s');
    assert.deepEqual(accountsLanes(true, true), []);
    assert.equal(usedAccountsLane('chrome'), CHROME_LANE);
    assert.equal(usedAccountsLane('shared'), SHARED_LANE);
    assert.equal(accountsBrowserOfLane(CHROME_LANE), 'chrome');
    assert.equal(accountsBrowserOfLane(0), null);
  });

  it('starts the session’s own browser and the shared one when looked at, never a tester’s', () => {
    assert.equal(launchedByLooking(0), true);
    assert.equal(launchedByLooking(SHARED_LANE), true);
    assert.equal(launchedByLooking(2), false);
  });
});

describe('a browser at work out of sight', () => {
  it('floats over the office for a tester only, not for the session’s own nor the shared one', () => {
    assert.equal(floatsOutOfSight(2), true);
    assert.equal(floatsOutOfSight(0), false);
    assert.equal(floatsOutOfSight(SHARED_LANE), false);
  });
});

describe('zoomAt', () => {
  const view = { width: 400, height: 300 };
  it('keeps the point under the fingers where it is', () => {
    const zoom = zoomAt(NO_ZOOM, 2, { x: 100, y: 100 }, view);
    assert.deepEqual(zoom, { scale: 2, x: -100, y: -100 });
  });
  it('never lets the page leave a band in the view', () => {
    assert.deepEqual(zoomAt(NO_ZOOM, 2, { x: 0, y: 0 }, view, { x: 50, y: 50 }), { scale: 2, x: 0, y: 0 });
    assert.deepEqual(zoomAt(NO_ZOOM, 2, { x: 400, y: 300 }, view, { x: -50, y: -50 }), { scale: 2, x: -400, y: -300 });
  });
  it('comes back to no zoom below 1 and stops at 5', () => {
    assert.deepEqual(zoomAt({ scale: 2, x: -100, y: -100 }, 0.5, { x: 0, y: 0 }, view), NO_ZOOM);
    assert.equal(zoomAt(NO_ZOOM, 9, { x: 0, y: 0 }, view).scale, 5);
  });
  it('turns a finger move into page pixels', () => {
    assert.equal(pagePixels({ left: 0, top: 0, width: 960, height: 540 }, { width: 1920, height: 1080 }), 2);
  });
});
