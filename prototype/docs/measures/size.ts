// What must ship for each screen, written to size.json. Everything is built first: notes/measures.md says how.
//
//   node prototype/docs/measures/size.ts <gpui program, stripped> <rune program, stripped>
import { lstatSync, readdirSync, writeFileSync } from 'node:fs';
import path from 'node:path';

/** The bytes of a file, or of the files of a folder that `wanted` keeps. Links are not followed. */
export function bytes(entry: string, wanted: (file: string) => boolean = () => true): number {
  const found = lstatSync(entry);
  if (found.isDirectory()) return readdirSync(entry).reduce((sum, name) => sum + bytes(path.join(entry, name), wanted), 0);
  return found.isFile() && wanted(entry) ? found.size : 0;
}

/** The app holds the page, the server and the terminal library: the program is what is left. */
export function electron({ app, page, fonts, server, terminal }: Record<'app' | 'page' | 'fonts' | 'server' | 'terminal', number>) {
  return { program: app - page - server - terminal, fonts, server, runtime: null, terminal, page: page - fonts };
}

const font = (file: string) => /\.(woff2?|ttf|otf)$/.test(file);

function main([gpui, rune]: string[]) {
  if (!rune) throw new Error('usage: node prototype/docs/measures/size.ts <gpui program> <rune program>');
  const root = path.resolve(import.meta.dirname, '../../..');
  const at = (...parts: string[]) => path.join(root, ...parts);
  const app = at('release/mac-arm64/Atrium.app');
  const pty = at('prototype/server/bun/out/node/node_modules');
  const page = at('out/dist');
  const runePage = at('prototype/web/dist');
  const server = ['out/server', 'out/chunks', 'out/codex-acp.mjs'].reduce((sum, each) => sum + bytes(at(each)), 0);
  const node = { server, runtime: bytes(process.execPath), terminal: bytes(pty) };
  const bun = at('prototype/server/bun/out/bun');
  const packed = bytes(path.join(bun, 'atrium'));
  const withBun = { server: bytes(bun, (file) => !file.startsWith(path.join(bun, 'dist') + path.sep)) - packed, runtime: packed, terminal: null };
  const phone = { fonts: bytes(page, font), page: bytes(page, (file) => !font(file)) };
  const own = { fonts: bytes(runePage, font), page: bytes(runePage, (file) => !font(file) && !file.endsWith('.d.ts')) };
  const native = (program: string, on: typeof node | typeof withBun, pages = phone) => ({ program: bytes(program), ...pages, ...on });

  writeFileSync(path.join(import.meta.dirname, 'size.json'), `${JSON.stringify({
    how: {
      React: 'the Mac app for Apple chips: npm run app:build, then electron-builder --mac dir --arm64, ad hoc signed, not started. Node is inside Electron',
      program: 'cargo build --release without features, then strip, not started. The fonts a native program carries are inside it',
      server: `on Node: out/server, out/chunks and out/codex-acp.mjs of app:build, the official Node ${process.version}, node-pty as electron-builder.yml ships it. On Bun: the folder of prototype/server/bun/build.ts without its pages, the server and its terminal inside the one program`,
      page: 'the phone page and its font files: out/dist of app:build, or prototype/web/dist (prototype/web/build.sh), raw, not compressed',
      total: 'sum of file sizes, links not followed; MB is 1,000,000 bytes. The native columns are sums of parts, not packages that were built',
    },
    parts: { program: 'Program', fonts: 'Fonts of the page', server: 'Server', runtime: 'Node or Bun', terminal: 'Terminal library', page: 'Phone page' },
    bytes: {
      React: electron({ app: bytes(app), page: bytes(page), fonts: phone.fonts, server, terminal: node.terminal }),
      'GPUI, Node': native(gpui, node),
      'GPUI, Bun': native(gpui, withBun),
      'Rune, Node': native(rune, node),
      'Rune, Bun': native(rune, withBun),
      'Rune, Node, Rune phone page': native(rune, node, own),
    },
  }, null, 2)}\n`);
}

if (process.argv[1] === import.meta.filename) main(process.argv.slice(2));
