// The browser each session may drive (see server/drivers/src/browser/): what the page shows of it and what the user does in it.

/**
 * Which browser of a session: its own (lane 0, driven by its Playwright server) or the one of its nth tester, a
 * sub-agent with a browser of its own (lane n). Used as the key of the browsers, in the server and in the page.
 */
export const browserId = (sessionId: string, lane = 0) => (lane ? `${sessionId}.${lane}` : sessionId);
/** The lane of a session's view of the shared browser (server/drivers/src/browser/shared/): the one signed in to the user's own accounts. */
export const SHARED_LANE = 99;
/** The lane of the user's own Chrome in a session's Browser view: no browser of Snowkite's, what the agent last saw there. */
export const CHROME_LANE = 98;
/** The name of the server `claude --chrome` adds, on the user's own Chrome: its tools' prefix. */
export const CHROME_SERVER = 'claude-in-chrome';
/** The name of the session's Playwright server on the shared browser (server/drivers/src/browser/shared/), its tools' prefix. */
export const SHARED_SERVER = 'shared-browser';
/** The name of the session's Playwright server on its own browser when the user has none of theirs (server/drivers/src/browser/). */
export const PLAYWRIGHT_SERVER = 'playwright';
export const sessionOfBrowser = (id: string) => id.split('.')[0];
export const laneOf = (id: string) => Number(id.split('.')[1] ?? 0);
/** The lanes of a session's running browsers, its own first. */
export const lanesOf = (ids: readonly string[], sessionId: string) => ids.filter((id) => sessionOfBrowser(id) === sessionId).map(laneOf).sort((a, b) => a - b);

/** The most sites the user may keep in the shared browser (Preferences.keptSites), on top of Google's. */
export const MAX_KEPT_SITES = 50;
/** A plain host name of two labels or more, the last one not a number (no IP, scheme, port, path nor wildcard). */
const KEPT_SITE = /^(?=.{1,253}$)(?:[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?\.)+[a-z](?:[a-z0-9-]{0,61}[a-z0-9])?$/;

/**
 * A site whose logins the shared browser keeps, as typed in the settings: its host name in lower case, or null.
 * ponytail: no public suffix list, so "co.uk" passes; it only widens what the user's own browser keeps.
 */
export function keptSiteOf(typed: string): string | null {
  const host = typed.trim().toLowerCase();
  return KEPT_SITE.test(host) ? host : null;
}

/** The user's kept sites from untrusted input: the valid ones, once each, MAX_KEPT_SITES at most. */
export const keptSitesOf = (list: readonly unknown[]): string[] => [...new Set(list.flatMap((each) => (typeof each === 'string' ? keptSiteOf(each) ?? [] : [])))].slice(0, MAX_KEPT_SITES);

export interface BrowserTab { id: string; url: string; title: string }

/** The screen the browser's pages lay out for, whatever the size of the view showing them. */
export type BrowserFormat = 'desktop' | 'mobile';

/** `scale`: the picture's pixels per page pixel, sharp enough in a view smaller than the page. */
export const FORMATS: Record<BrowserFormat, { width: number; height: number; scale: number; mobile: boolean }> = {
  desktop: { width: 1920, height: 1080, scale: 1, mobile: false },
  mobile: { width: 390, height: 844, scale: 2, mobile: true },
};

export interface BrowserState {
  tabs: BrowserTab[];
  /** the tab shown, and the one the user's clicks and keys go to */
  active: string | null;
  /** the one picked in Snowkite */
  format: BrowserFormat;
  /** the page's size in its last picture: the format's, or the one its agent set (Playwright's browser_resize) */
  size: { width: number; height: number } | null;
  /** where its agent's mouse last went, as fractions of the page: Playwright's moves and clicks, never the user's */
  pointer: BrowserPointer | null;
  /** a field to type in has focus in the shown page, after the user's last click: a phone then shows its keyboard */
  typing: boolean;
  password?: boolean;
  typingChecks?: number;
}

/** `clicks` counts the agent's presses since the browser started, so that a view sees each new one. */
export interface BrowserPointer { x: number; y: number; clicks: number }

/** below this width, a page reads as laid out for a phone */
const PHONE_WIDTH = 768;

/** The format the shown page looks like: its agent may have resized it since the one picked. */
export const shownFormat = (state: BrowserState): BrowserFormat => (state.size ? (state.size.width < PHONE_WIDTH ? 'mobile' : 'desktop') : state.format);

/** Where an element is in the picture of its page, as fractions of it. */
export interface ElementBox { x: number; y: number; width: number; height: number }

/** An element of a page the user points at; once picked, `text` for the agent (the page's words as data) and its `picture` (JPEG, base64). */
export interface PageElement { label: string; box: ElementBox; text?: string; picture?: string }

export type BrowserAction =
  | { kind: 'open' }
  | { kind: 'navigate'; url: string }
  | { kind: 'back' | 'forward' | 'reload' | 'stop' }
  | { kind: 'tab' | 'closeTab'; id: string }
  | { kind: 'format'; format: BrowserFormat };

/** Bits of CDP's `modifiers`. */
export const MODIFIERS = { alt: 1, ctrl: 2, meta: 4, shift: 8 } as const;

export type MouseButton = 'left' | 'middle' | 'right' | 'none';

/** What the user does over the picture of the page: x and y as fractions of it, the server turns them into the page's pixels. */
export type BrowserInput =
  | { kind: 'mouse'; type: 'mousePressed' | 'mouseReleased' | 'mouseMoved'; x: number; y: number; button: MouseButton; clicks: number; modifiers: number }
  | { kind: 'wheel'; x: number; y: number; dx: number; dy: number }
  | { kind: 'key'; type: 'keyDown' | 'keyUp'; key: string; code: string; modifiers: number }
  | { kind: 'text'; text: string };

const LOCAL = /^(localhost|127(\.\d+){3}|0\.0\.0\.0|\[::1\]|[\w-]+:\d+)(:\d+)?([/?#]|$)/i;
const HOST = /^[\w-]+(\.[\w-]+)+(:\d+)?([/?#]|$)/;

/**
 * What the address bar opens: a web address as typed, a local one in http ("localhost:5173"), a host in https,
 * anything else searched for. Other schemes (file:, javascript:, chrome:) are refused.
 */
export function addressOf(typed: string): string | null {
  const text = typed.trim();
  if (!text) return null;
  if (/^(https?:\/\/\S|about:blank$)/i.test(text)) return text;
  if (/\s/.test(text)) return `https://www.google.com/search?q=${encodeURIComponent(text)}`;
  if (LOCAL.test(text)) return `http://${text}`;
  if (HOST.test(text)) return `https://${text}`;
  if (/^[a-z][\w+.-]*:/i.test(text)) return null;
  return `https://www.google.com/search?q=${encodeURIComponent(text)}`;
}
