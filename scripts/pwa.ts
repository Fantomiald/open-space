// Open Space installable on a linked phone (vite.config.ts): the manifest, the tags of both pages that point to it
// (crossorigin="use-credentials": without its cookie, the server refuses the manifest), and the service worker
// (src/pwa/sw.ts), built on its own into one classic script at the root, sw.js, once the pages are written: it is told
// which compiled files they load, to keep them from the start, and this build's cache name (shared/pwa.ts).
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import path from 'node:path';
import { build, type HtmlTagDescriptor, type Plugin, type ResolvedConfig } from 'vite';
import { PWA_COLORS } from '../src/design/pwa.ts';
import { APPLE_TOUCH_ICON, cacheName, ICONS, MANIFEST, SERVICE_WORKER, SHELL } from '../shared/pwa.ts';

const NAME = 'Open Space';

const manifest = {
  id: SHELL, name: NAME, short_name: NAME, description: 'Un bureau en pixel art pour piloter plusieurs sessions Claude Code en même temps.',
  lang: 'fr', start_url: SHELL, scope: SHELL, display: 'standalone',
  background_color: PWA_COLORS.background, theme_color: PWA_COLORS.background, icons: ICONS,
};

const meta = (name: string, content: string): HtmlTagDescriptor => ({ tag: 'meta', attrs: { name, content }, injectTo: 'head' });
const MANIFEST_TAG: HtmlTagDescriptor = { tag: 'link', attrs: { rel: 'manifest', href: MANIFEST, crossorigin: 'use-credentials' }, injectTo: 'head' };
const TAGS: HtmlTagDescriptor[] = [
  meta('theme-color', PWA_COLORS.background),
  meta('mobile-web-app-capable', 'yes'),
  meta('apple-mobile-web-app-capable', 'yes'),
  // the app draws under the status bar and keeps clear of it (env(safe-area-inset-top), components.css)
  meta('apple-mobile-web-app-status-bar-style', 'black-translucent'),
  meta('apple-mobile-web-app-title', NAME),
  { tag: 'link', attrs: { rel: 'apple-touch-icon', href: APPLE_TOUCH_ICON }, injectTo: 'head' },
];

export function pwa(version: string): Plugin {
  let config: ResolvedConfig;
  return {
    name: 'open-space:pwa',
    apply: 'build',
    configResolved(resolved) { config = resolved; },
    // the manifest only on the app's page: link.html is opened by a device not linked yet, which the server refuses it to
    transformIndexHtml: (_html, { filename }) => (path.basename(filename) === 'index.html' ? [MANIFEST_TAG, ...TAGS] : TAGS),
    generateBundle() {
      this.emitFile({ type: 'asset', fileName: MANIFEST.slice(1), source: `${JSON.stringify(manifest, null, 2)}\n` });
    },
    async closeBundle() {
      const outDir = path.resolve(config.root, config.build.outDir);
      const page = readFileSync(path.join(outDir, 'index.html'), 'utf8');
      const compiled = [...new Set([...page.matchAll(/(?:src|href)="(\/assets\/[^"?#]+)"/g)].map((match) => match[1]!))];
      const precache = [SHELL, MANIFEST, APPLE_TOUCH_ICON, ...ICONS.map((icon) => icon.src), ...compiled];
      const buildId = createHash('sha256').update(precache.join('\n')).digest('base64url').slice(0, 10);
      await build({
        configFile: false, root: config.root, publicDir: false, logLevel: 'warn',
        define: { __SW_CACHE__: JSON.stringify(cacheName(version, buildId)), __SW_PRECACHE__: JSON.stringify(precache) },
        build: {
          outDir, emptyOutDir: false, copyPublicDir: false, target: 'es2022',
          lib: { entry: path.join(config.root, 'src/pwa/sw.ts'), formats: ['iife'], name: 'openSpaceWorker', fileName: () => SERVICE_WORKER.slice(1) },
        },
      });
    },
  };
}
