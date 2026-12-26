// The /link page (server/src/web/http/ serveLink): what a phone opens from the QR code of Settings > Devices, before it holds
// any cookie. Plain DOM, no React, under a strict CSP. It reads the offer from the fragment (#<offerId>.<code>, never
// sent to a server) and wipes it, makes the device's key (WebCrypto, not extractable) and a nonce, lets the user name
// the phone, asks the computer, shows the 6 digits the computer shows too, then asks every 1.5 s until the computer
// said yes (its device cookie comes, the key is kept, Open Space opens) or no.
import { guessedDeviceName, MAX_DEVICE_NAME, spacedCode, verificationCode } from '../../shared/devices.ts';
import { languageOf } from '../../shared/i18n.ts';
import { link as en } from '../i18n/en/link.ts';
import { link as fr } from '../i18n/fr/link.ts';
import { base64url, newDeviceKey, saveDeviceKey } from '../lib/device-key.ts';
import { forgetOffline } from '../lib/offline.ts';
import '../design/tokens.css';
import '../design/link.css';

const language = languageOf(navigator.languages);
const words = language === 'fr' ? fr : en;
document.documentElement.lang = language;
document.title = `${words.title} · Atrium`;

const POLL_MS = 1500;
/** Network failures in a row before the page gives up asking. */
const MAX_MISSES = 8;
const OFFER = /^([\w-]{12})\.([\w-]{43})$/;

const root = document.getElementById('link') as HTMLElement;

function el<K extends keyof HTMLElementTagNameMap>(tag: K, className: string, text = ''): HTMLElementTagNameMap[K] {
  const node = document.createElement(tag);
  node.className = className;
  if (text) node.textContent = text;
  return node;
}

function show(...nodes: Node[]) {
  root.replaceChildren(el('h1', 'ln__title', words.title), ...nodes);
}

const failure = (text: string) => show(el('p', 'ln__problem', text));

async function post(path: string, body: unknown): Promise<{ status: number; data: Record<string, unknown> }> {
  const answer = await fetch(path, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body), cache: 'no-store', credentials: 'same-origin' });
  const data = (answer.headers.get('content-type') ?? '').startsWith('application/json') ? await answer.json().catch(() => ({})) : {};
  return { status: answer.status, data };
}

type Reason = keyof typeof words.reasons;
const LINK_REASONS: Readonly<Record<string, Reason>> = { refused: 'refused', cancelled: 'cancelled' };
// on a claim, 'refused' is the computer's no
const CLAIM_REASONS: Readonly<Record<string, Reason>> = { refused: 'denied', cancelled: 'cancelled', expired: 'expired', full: 'full' };

function reasonOf(status: number, data: Record<string, unknown>, reasons: Readonly<Record<string, Reason>>): Reason {
  if (status === 429) return 'busy';
  return reasons[String(data.reason)] ?? 'refused';
}

/** Asks the computer every 1.5 s whether it said yes, until it answers yes or no. */
function waitForComputer(requestId: string, code: string, pair: CryptoKeyPair) {
  let misses = 0;
  const ask = async () => {
    let answer: Awaited<ReturnType<typeof post>>;
    try {
      answer = await post('/link/claim', { requestId, code });
    } catch {
      if (++misses >= MAX_MISSES) { failure(words.reasons.network); return; }
      setTimeout(ask, POLL_MS);
      return;
    }
    misses = 0;
    if (answer.status === 202) { setTimeout(ask, POLL_MS); return; }
    if (answer.status === 200) {
      show(el('p', 'ln__text', words.linked));
      await saveDeviceKey(pair).catch(() => undefined);
      location.replace('/');
      return;
    }
    failure(words.reasons[reasonOf(answer.status, answer.data, CLAIM_REASONS)]);
  };
  setTimeout(ask, POLL_MS);
}

async function request(offerId: string, code: string, name: string, button: HTMLButtonElement) {
  button.disabled = true;
  button.textContent = words.sending;
  let key: Awaited<ReturnType<typeof newDeviceKey>>;
  try {
    key = await newDeviceKey();
  } catch {
    failure(words.reasons.noCrypto);
    return;
  }
  const nonce = base64url(crypto.getRandomValues(new Uint8Array(16)));
  let answer: Awaited<ReturnType<typeof post>>;
  try {
    answer = await post('/link', { id: offerId, code, nonce, name, publicKey: key.publicKey });
  } catch {
    failure(words.reasons.network);
    return;
  }
  if (answer.status !== 200 || typeof answer.data.requestId !== 'string') {
    failure(words.reasons[reasonOf(answer.status, answer.data, LINK_REASONS)]);
    return;
  }
  const digits = await verificationCode(code, nonce);
  const shown = el('output', 'ln__code', spacedCode(digits));
  show(el('h2', 'ln__step', words.check), el('p', 'ln__text', words.compare), shown, el('p', 'ln__waiting', words.waiting));
  waitForComputer(answer.data.requestId, code, key.pair);
}

function start() {
  const offer = OFFER.exec(location.hash.slice(1));
  // the code leaves the address bar and the history at once: it is the one secret of this page
  if (location.hash) history.replaceState(null, '', location.pathname + location.search);
  if (!offer) {
    void notLinked(new URLSearchParams(location.search).get('reason'));
    return;
  }
  if (!globalThis.crypto?.subtle || !('indexedDB' in globalThis)) { failure(words.reasons.noCrypto); return; }
  linkForm(offer);
}

async function linkByTailscale(): Promise<boolean> {
  if (!globalThis.crypto?.subtle || !('indexedDB' in globalThis)) return false;
  try {
    const key = await newDeviceKey();
    const name = guessedDeviceName(navigator.userAgent, navigator.maxTouchPoints, words.fallbackName).slice(0, MAX_DEVICE_NAME);
    const answer = await post('/link/tailscale', { name, publicKey: key.publicKey });
    if (answer.status !== 200) return false;
    await saveDeviceKey(key.pair);
    location.replace('/');
    return true;
  } catch {
    return false;
  }
}

/** Set for the tab once the page sent a linked device back to Open Space: never twice in a row (no loop). */
const BACK_ONCE = 'open-space:link-back';

/**
 * Sent here by the server (a page asked without a device it knows) or by the app (connection.ts relink). A launch from
 * the home screen comes from no site, so the browser keeps the device's SameSite=Strict cookie off that first load:
 * the page asks for a challenge (same site, the cookie goes) and a device the computer knows goes back to Open Space.
 * Otherwise this device is not linked, so the installed app's worker and what it kept go.
 */
async function notLinked(reason: string | null) {
  let once = false;
  try { once = sessionStorage.getItem(BACK_ONCE) !== null; sessionStorage.removeItem(BACK_ONCE); } catch { /* no storage: asked anyway, at most once per load */ }
  if (!reason && !once) {
    const known = await post('/device/challenge', {}).then((answer) => answer.status === 200, () => false);
    if (known) {
      try { sessionStorage.setItem(BACK_ONCE, '1'); } catch { /* no storage */ }
      location.replace('/');
      return;
    }
  }
  if (!reason && await linkByTailscale()) return;
  void forgetOffline();
  const installed = matchMedia('(display-mode: standalone)').matches || (navigator as { standalone?: boolean }).standalone === true;
  show(
    el('p', 'ln__problem', reason === 'old' ? words.none.old : reason === 'key' && !installed ? words.none.key : words.none.plain),
    el('p', 'ln__text', installed ? words.none.installed : words.none.how),
    ...(installed ? [] : [el('p', 'ln__text', words.none.otherBrowser)]),
    pasteForm(),
  );
}

function pasteForm() {
  const form = el('form', 'ln__form');
  const label = el('label', 'ln__label', words.paste.label);
  const input = el('input', 'ln__input');
  input.type = 'url';
  input.placeholder = words.paste.placeholder;
  input.required = true;
  input.autocomplete = 'off';
  input.spellcheck = false;
  label.htmlFor = input.id = 'offer-link';
  const button = el('button', 'ln__button', words.continue);
  button.type = 'submit';
  form.append(label, input, button);
  form.addEventListener('submit', (event) => {
    event.preventDefault();
    const offer = OFFER.exec(input.value.trim().split('#').pop() ?? '');
    if (!offer) { input.setCustomValidity(words.paste.invalid); input.reportValidity(); return; }
    if (!globalThis.crypto?.subtle || !('indexedDB' in globalThis)) { failure(words.reasons.noCrypto); return; }
    linkForm(offer);
  });
  input.addEventListener('input', () => input.setCustomValidity(''));
  return form;
}

function linkForm(offer: RegExpExecArray) {
  const [, offerId = '', code = ''] = offer;
  const form = el('form', 'ln__form');
  const label = el('label', 'ln__label', words.nameLabel);
  const input = el('input', 'ln__input');
  input.value = guessedDeviceName(navigator.userAgent, navigator.maxTouchPoints, words.fallbackName);
  input.maxLength = MAX_DEVICE_NAME;
  input.required = true;
  input.autocomplete = 'off';
  input.spellcheck = false;
  label.htmlFor = input.id = 'device-name';
  const button = el('button', 'ln__button', words.continue);
  button.type = 'submit';
  form.append(label, input, button);
  form.addEventListener('submit', (event) => {
    event.preventDefault();
    const name = input.value.trim();
    if (name) void request(offerId, code, name, button);
  });
  show(el('p', 'ln__text', words.intro), form);
}

start();
