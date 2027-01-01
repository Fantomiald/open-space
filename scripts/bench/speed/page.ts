// The screen of the web page: a headless Chrome on one conversation, and what it records of the keys and the pauses.
import type { ChildProcess } from 'node:child_process';
import { openChrome, until } from '../chrome.ts';
import type { Throwaway } from '../throwaway.ts';
import type { Screen } from './scenario.ts';
import { stopTree } from './processes.ts';

/**
 * A beat every 5 ms keeps the gaps between two of them: a long one is a pause. A key is shown once the field holds one
 * character more for it, however late: chrome.ts's own recorder stops at the next frame.
 * __drawn is the last time the drawn conversation changed.
 */
const RECORDERS = `
  window.__beats = [];
  let beat = performance.now();
  setInterval(() => { const now = performance.now(); window.__beats.push(now - beat); beat = now; }, 5);
  window.__shownKeys = [];
  let before = null, typed = 0;
  addEventListener('keydown', (event) => {
    const { id, value } = event.target;
    before ??= value.length;
    const wanted = before + ++typed, at = event.timeStamp;
    const look = () => {
      if (document.getElementById(id).value.length < wanted) return requestAnimationFrame(look);
      const channel = new MessageChannel();
      channel.port1.onmessage = () => window.__shownKeys.push(performance.now() - at);
      channel.port2.postMessage(0);
    };
    requestAnimationFrame(look);
  }, true);
  window.__drawn = 0;
  new MutationObserver((records) => {
    const feed = (node) => node.nodeType === 1 && (node.closest('.cp-feed') || node.querySelector('.cp-feed'));
    if (records.some((record) => (record.target.nodeType === 1 ? record.target : record.target.parentElement)?.closest('.cp-feed') || [...record.addedNodes].some(feed))) window.__drawn = performance.now();
  }).observe(document, { subtree: true, childList: true, characterData: true });
`;

export async function openPage(here: Throwaway, pair: string, sessionId: string): Promise<Screen> {
  let browser: ChildProcess | undefined;
  const run: Throwaway['run'] = (...args) => {
    browser = here.run(...args);
    return browser;
  };
  const layout = JSON.stringify({ columns: [[sessionId]], selectedId: sessionId });
  const launched = Date.now();
  const chrome = await openChrome({ ...here, run }, `${RECORDERS}
    if (!localStorage.getItem('poste:layout')) {
      localStorage.setItem('poste:layout', ${JSON.stringify(layout)});
      localStorage.setItem('poste:onboarded-2', 'true');
      localStorage.setItem('poste:sound', 'false');
      // the news of the version would open over the page
      localStorage.setItem('poste:whats-new', '"999.0.0"');
      localStorage.setItem('poste:tours', '["automata","pipelines","tools","mods","dashboards"]');
      localStorage.setItem('poste:first-steps', '{"done":[],"closed":true}');
    }`);
  await chrome.page('Page.navigate', { url: pair });
  // still for 2 s: what is drawn late (the colours of the code) counts in the start
  await until('the conversation to be drawn', 90, () => chrome.evaluate<boolean>(`!!document.querySelector('.cp-feed .cp-prose') && performance.now() - window.__drawn > 2000`).catch(() => false));
  const startedMs = await chrome.evaluate<number>('window.__drawn');
  const fromLaunchMs = await chrome.evaluate<number>('performance.timeOrigin + window.__drawn') - launched;
  const field = `document.getElementById('composer-field-${sessionId}')`;
  // a dialog over the page would leave the keys going nowhere
  if (!await chrome.evaluate(`${field}?.focus(); !!${field} && document.activeElement === ${field}`)) throw new Error('the message field does not take the focus: something covers the page');

  return {
    pid: browser!.pid!,
    startedMs,
    fromLaunchMs,
    async press(key: string) {
      await chrome.page('Input.dispatchKeyEvent', { type: 'keyDown', key, text: key, unmodifiedText: key });
      await chrome.page('Input.dispatchKeyEvent', { type: 'keyUp', key });
    },
    keys: () => chrome.evaluate<number[]>('window.__shownKeys'),
    pauses: () => chrome.evaluate<number[]>('window.__beats.splice(0)'),
    close: () => stopTree(browser!),
  };
}
