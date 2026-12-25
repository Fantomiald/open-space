// The picture of a session's browser in its window (BrowserView): where the pointer is on the page shown. Pure functions.
import { CHROME_LANE, MODIFIERS, SHARED_LANE } from '../../shared/browser.ts';
import type { AccountsBrowser, SubagentInfo } from '../../shared/protocol.ts';
import type { FeedItem } from './feed.ts';

type Rect = { left: number; top: number; width: number; height: number };
type Point = { x: number; y: number };

/** The view zoomed into the page: scaled from its top left corner, then moved by x and y (pixels of the view). */
export interface Zoom { scale: number; x: number; y: number }
export const NO_ZOOM: Zoom = { scale: 1, x: 0, y: 0 };

export function keyboardLift(point: number, lift: number, visible: number, height: number): number {
  const room = Math.min(64, visible / 3);
  const kept = Math.min(Math.max(lift, point - visible + room), point - room);
  return Math.round(Math.min(Math.max(kept, 0), Math.max(0, height - visible)));
}

export const KEYS_GUARD = '\u200b';
const letters = (text: string) => [...new Intl.Segmenter().segment(text)].map((each) => each.segment);

export function typedSince(before: string, after: string): { erased: number; text: string } {
  const old = letters(before.replace(KEYS_GUARD, '')), now = letters(after.replace(KEYS_GUARD, ''));
  if (!after && !old.length) return { erased: 1, text: '' };
  let same = 0;
  while (same < old.length && old[same] === now[same]) same++;
  return { erased: old.length - same, text: now.slice(same).join('') };
}
const MAX_ZOOM = 5;

/** `zoom` brought to `scale` around `at` (a point of the view), then moved by `pan`: the page always covers the view. */
export function zoomAt(zoom: Zoom, scale: number, at: Point, view: { width: number; height: number }, pan: Point = { x: 0, y: 0 }): Zoom {
  const next = Math.min(MAX_ZOOM, Math.max(1, scale));
  if (next <= 1.01) return NO_ZOOM;
  const clamp = (value: number, size: number) => Math.min(0, Math.max(size - size * next, value));
  return {
    scale: next,
    x: clamp(at.x - ((at.x - zoom.x) * next) / zoom.scale + pan.x, view.width),
    y: clamp(at.y - ((at.y - zoom.y) * next) / zoom.scale + pan.y, view.height),
  };
}

/** How many pixels of the page one pixel of its picture on screen stands for: a finger's move turns into a scroll. */
export function pagePixels(box: Rect, picture: { width: number; height: number }): number {
  const scale = Math.min(box.width / picture.width, box.height / picture.height);
  return scale > 0 ? 1 / scale : 1;
}

/**
 * The pointer over the page, as fractions of it: the picture keeps its proportions inside its box (object-fit:
 * contain), with bands around it; null over a band or before the first picture.
 */
export function pictureFraction(box: Rect, picture: { width: number; height: number }, pointer: { x: number; y: number }): { x: number; y: number } | null {
  if (!picture.width || !picture.height) return null;
  const scale = Math.min(box.width / picture.width, box.height / picture.height);
  const width = picture.width * scale, height = picture.height * scale;
  const x = (pointer.x - box.left - (box.width - width) / 2) / width;
  const y = (pointer.y - box.top - (box.height - height) / 2) / height;
  return x >= 0 && x <= 1 && y >= 0 && y <= 1 ? { x, y } : null;
}

export const modifiersOf = (event: { altKey: boolean; ctrlKey: boolean; metaKey: boolean; shiftKey: boolean }) =>
  (event.altKey ? MODIFIERS.alt : 0) | (event.ctrlKey ? MODIFIERS.ctrl : 0) | (event.metaKey ? MODIFIERS.meta : 0) | (event.shiftKey ? MODIFIERS.shift : 0);

/**
 * The lanes of the browsers of the user's accounts a session's view offers, to look at and to switch to: the shared
 * browser when Open Space can run one, and their own Chrome; none for a folder not trusted, which reaches neither.
 */
export function accountsLanes(untrusted: boolean, available: boolean): number[] {
  if (untrusted) return [];
  return [...(available ? [SHARED_LANE] : []), CHROME_LANE];
}

/** The lane of the browser of the user's accounts a session uses (its own choice, else the setting's). */
export const usedAccountsLane = (used: AccountsBrowser) => (used === 'chrome' ? CHROME_LANE : SHARED_LANE);

/** The browser of the user's accounts a lane stands for, or null for another lane. */
export const accountsBrowserOfLane = (lane: number): AccountsBrowser | null => (lane === CHROME_LANE ? 'chrome' : lane === SHARED_LANE ? 'shared' : null);

/** The lanes of a session's browsers to pick from: its own, its testers' running, then the browsers of the user's accounts (always offered with it). */
export function browserLanes(running: readonly number[], accounts: readonly number[]): number[] {
  const testers = running.filter((lane) => lane !== 0 && accountsBrowserOfLane(lane) === null).sort((a, b) => a - b);
  return [0, ...testers, ...accounts];
}

/** The lane shown: the one picked while it runs (an accounts' one even before: looking at it starts it), else the session's own, else the first running. */
export function shownLane(chosen: number, running: readonly number[], accounts: readonly number[]): number {
  if (accounts.includes(chosen) || (running.includes(chosen) && accountsBrowserOfLane(chosen) === null)) return chosen;
  return running.includes(0) || !running.length ? 0 : running[0];
}

/** Whether looking at a browser starts it: the session's own and the shared one, never a tester's (only its tester does). */
export const launchedByLooking = (lane: number) => lane === 0 || lane === SHARED_LANE;

/** Whether a browser taken to a page out of sight floats over the office: a tester's, not those the session's own agent drives. */
export const floatsOutOfSight = (lane: number) => !launchedByLooking(lane);

/** A tool of the session's Playwright server (any name the user gave it): the agent is using its browser. */
export const isBrowserTool = (tool: string) => /^mcp__[^_].*__browser_/.test(tool);

/**
 * The turn under way is at work in the browser: its agent's last tool is one of Playwright's. Not only while a call
 * runs: they last a moment, and the agent thinks between them.
 */
export const drivesBrowser = (items: readonly FeedItem[]): boolean => browserTool(items) !== null;

/** The Playwright tool the agent (`agent`: a sub-agent's id, null for the session's own) is at in the turn under way, as drivesBrowser. */
export function browserTool(items: readonly FeedItem[], agent: string | null = null): string | null {
  // an agent often sends several browser actions at once, which run one after the other: the one at work is the
  // earliest of them without a result, not the last one sent
  let current: string | null = null;
  for (let at = items.length - 1; at >= 0; at--) {
    const item = items[at];
    if (item.kind === 'turn') break;
    if (item.kind !== 'tool' || item.agent !== agent) continue;
    if (!isBrowserTool(item.tool)) break;
    if (item.ok === null || current === null) current = item.tool;
  }
  return current;
}

/** What a Playwright tool does, as its name says after `browser_` (click, type, navigate…). */
export const browserActionOf = (tool: string) => /__browser_(\w+)$/.exec(tool)?.[1] ?? '';

/** The lanes of the session's testers at work: the sub-agents of type browser-tester-<lane>. */
export const testersAtWork = (subagents: readonly SubagentInfo[]): number[] =>
  subagents.flatMap((agent) => { const lane = /^browser-tester-(\d+)$/.exec(agent.type)?.[1]; return lane ? [Number(lane)] : []; });
