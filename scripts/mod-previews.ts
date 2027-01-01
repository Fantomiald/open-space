// Draws the pictures of the catalogue's mods again (public/mod-catalog/<mod>/preview.<language>.webp) from the mods
// themselves, on the made-up work of mod-previews-data.ts. Run by hand when a mod or the kit changes, with a
// chrome-headless-shell and cwebp (`brew install webp`): `OFFICE_CHROME=<its path> node scripts/mod-previews.ts [<mod> …]`.
import { readFileSync, statSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { execFileSync } from 'node:child_process';
import { once } from 'node:events';
import type { AddressInfo } from 'node:net';
import path from 'node:path';
import { PREVIEW_PLANES, PREVIEW_SIZE } from '../shared/mod-previews.ts';
import { openChrome, sleep, until } from './bench/chrome.ts';
import { throwaway } from './bench/throwaway.ts';
import { type Language, NOW, SHOTS } from './mod-previews-data.ts';

const PUBLIC = path.join(import.meta.dirname, '../public');
const TYPES: Record<string, string> = { '.html': 'text/html', '.css': 'text/css', '.js': 'text/javascript', '.woff2': 'font/woff2', '.json': 'application/json' };
/** How wide the part of a page is that fills a picture. */
const SEEN = 480;

/** What a page is dressed in so that `plane` shows its three colours alone, and nothing else is anything but black. */
function inks(plane: number): Record<string, string> {
  const ink = (name: string) => ['#f00', '#0f0', '#00f'][(PREVIEW_PLANES[plane] as readonly string[]).indexOf(name)] ?? '#000';
  const text = ink('--color-text'), muted = ink('--color-text-muted');
  const [good, warn, bad, info, violet, pink] = [...PREVIEW_PLANES[1], ...PREVIEW_PLANES[2]].map(ink);
  const part = (share: number) => `color-mix(in srgb, ${text} ${share}%, transparent)`;
  const series = [info, warn, good, pink, violet, `color-mix(in srgb, ${info} 50%, ${violet})`, bad, muted];
  return {
    'color-scheme': 'dark', '--color-text': text, '--color-accent': text, '--color-focus': text, '--color-text-muted': muted, '--tone-idle': muted,
    '--menu-solid': ink('--menu-solid'), '--tone-reply': good!, '--tone-permission': warn!, '--tone-error': bad!, '--tone-work': info!,
    '--chart-grid': part(7), '--track': part(22), '--color-border': part(10), '--color-border-strong': part(16),
    '--shade-1': 'transparent', '--shade-2': 'transparent', '--shade-3': 'transparent',
    // in the kit these are mixed in another space, where the three inks do not add up
    ...Object.fromEntries(series.map((color, at) => [`--series-${at + 1}`, `color-mix(in srgb, ${color} 75%, ${muted})`])),
  };
}

const STAGE = `<!doctype html><style>:root { color-scheme: dark; } html, body { margin: 0; overflow: hidden; background: #000; } iframe { position: absolute; left: 0; border: 0; height: 2000px; }</style><script>
  // at rest, without the side panel, and its charts no taller than their least
  const STILL = ':root { --chart-extra: 0px !important; } *, *::before, *::after { transition: none !important; animation: none !important; } os-split { grid-template-columns: minmax(0, 1fr) !important; } os-detail { display: none !important; }';
  let frame, answers, dress;
  const tell = (message) => frame.contentWindow.postMessage(message, '*');
  addEventListener('message', ({ data, source }) => {
    if (!frame || source !== frame.contentWindow) return;
    if (data.openSpace === 'ready') tell({ openSpace: 'theme', ...dress });
    if (data.openSpace === 'watch') tell({ openSpace: 'data', name: data.name, value: answers.data?.[data.name] ?? null });
    if (data.openSpace === 'store-get') tell({ openSpace: 'store', name: data.name, value: answers.store?.[data.name] ?? null });
    if (data.openSpace === 'env') tell({ openSpace: 'env', env: {} });
    if (data.openSpace === 'call') tell({ openSpace: 'answer', call: data.call, answer: data.operation in (answers.calls ?? {}) ? { ok: true, value: answers.calls[data.operation] } : { ok: false, reason: 'failed', message: '' } });
  });
  window.open = (mod, width, given, look) => {
    frame?.remove();
    [answers, dress] = [given, look];
    frame = document.createElement('iframe');
    frame.style.width = width + 'px';
    frame.src = '/mod-catalog/' + mod + '/index.html';
    document.body.append(frame);
  };
  const shown = (selector) => { const found = frame.contentDocument?.querySelector(selector); return found?.childElementCount && found.getClientRects().length ? found : null; };
  window.settle = async (from, over, list) => {
    const page = frame.contentDocument;
    if (!page?.head || !frame.contentWindow.OpenSpace) return false;
    if (!page.getElementById('still')) {
      page.head.append(Object.assign(page.createElement('style'), { id: 'still', textContent: STILL }));
      return false;
    }
    if (list) {
      const tabs = page.querySelector('#views');
      if (!shown(from) && tabs?.options?.length > 1) tabs.dispatchEvent(new CustomEvent('change', { detail: tabs.options[1] }));
    }
    const found = shown(from);
    if (!found) return false;
    await page.fonts.ready;
    for (const chosen of page.querySelectorAll('[selected]')) chosen.removeAttribute('selected');
    for (const chosen of page.querySelectorAll('[aria-current]')) chosen.removeAttribute('aria-current');
    frame.style.top = over - found.getBoundingClientRect().top + 'px';
    return true;
  };
  window.wear = (vars) => tell({ openSpace: 'theme', ...dress, vars });
  window.stack = async (shots) => {
    const canvas = Object.assign(document.createElement('canvas'), { width: ${PREVIEW_SIZE.width}, height: ${PREVIEW_SIZE.height} * shots.length });
    const pen = canvas.getContext('2d', { alpha: false });
    for (const [at, shot] of shots.entries()) pen.drawImage(await createImageBitmap(await (await fetch('data:image/png;base64,' + shot)).blob()), 0, at * ${PREVIEW_SIZE.height});
    return canvas.toDataURL('image/png').split(',')[1];
  };
</script>`;

const CLOCK = `
  const Real = Date, began = performance.now(), now = () => ${NOW} + Math.round(performance.now() - began);
  window.Date = class extends Real { constructor(...given) { if (given.length) super(...given); else super(now()); } static now() { return now(); } };
`;

const chrome = process.env.OFFICE_CHROME ?? '';
if (!path.basename(chrome).includes('headless-shell')) throw new Error('OFFICE_CHROME must be the path of a chrome-headless-shell');
const asked = process.argv.slice(2);
const mods = asked.length ? asked : Object.keys(SHOTS);

const server = createServer((request, response) => {
  const name = new URL(request.url!, 'http://x').pathname;
  if (name === '/') return void response.setHeader('content-type', 'text/html').end(STAGE);
  const file = path.join(PUBLIC, name);
  try {
    if (!file.startsWith(PUBLIC)) throw new Error(name);
    response.setHeader('content-type', TYPES[path.extname(file)] ?? 'application/octet-stream').end(readFileSync(file));
  } catch { response.writeHead(404).end(); }
}).listen(0, '127.0.0.1');
await once(server, 'listening');

const here = throwaway();
try {
  const { page, evaluate } = await openChrome(here, CLOCK);
  await page('Emulation.setTimezoneOverride', { timezoneId: 'UTC' });
  await page('Page.navigate', { url: `http://127.0.0.1:${(server.address() as AddressInfo).port}/` });
  await until('the stage', 10, () => evaluate<boolean>('!!window.settle'));
  for (const mod of mods) {
    const shot = SHOTS[mod];
    if (!shot) throw new Error(`no work is made up for "${mod}"`);
    const width = shot.seen ?? SEEN, deviceScaleFactor = PREVIEW_SIZE.width / width;
    await page('Emulation.setDeviceMetricsOverride', { width, height: PREVIEW_SIZE.height / deviceScaleFactor, deviceScaleFactor, mobile: false });
    for (const language of ['fr', 'en'] satisfies Language[]) {
      const answers = shot.answers((fr, en) => (language === 'fr' ? fr : en));
      const given = [mod, shot.width, answers, { vars: inks(0), style: 'dark', language, reducedMotion: true }];
      await evaluate(`open(...${JSON.stringify(given)})`);
      await until(`${mod} to be drawn`, 15, () => evaluate<boolean>(`settle(...${JSON.stringify([shot.from, shot.over ?? 0, !!shot.list])})`));
      const planes: string[] = [];
      for (const plane of PREVIEW_PLANES.keys()) {
        await evaluate(`wear(${JSON.stringify(inks(plane))})`);
        await sleep(300);
        planes.push((await page<{ data: string }>('Page.captureScreenshot', { format: 'png' })).data);
      }
      const file = path.join(PUBLIC, 'mod-catalog', mod, `preview.${language}.webp`);
      const stacked = path.join(here.root, 'stacked.png');
      writeFileSync(stacked, Buffer.from(await evaluate<string>(`stack(${JSON.stringify(planes)})`), 'base64'));
      execFileSync('cwebp', ['-quiet', '-lossless', '-z', '9', stacked, '-o', file]);
      console.log(`${mod} ${language}: ${Math.round(statSync(file).size / 1024)} KB`);
    }
  }
} finally {
  server.close();
  await here.remove();
}
