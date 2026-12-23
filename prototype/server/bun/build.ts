// Two folders that hold what each runtime has to ship, the server's own code untouched in both:
//   out/node   the server bundled by Vite as for the app, the pages, node-pty, the Codex adapter (Node comes on top)
//   out/bun    one program made by `bun build --compile`, the pages, the Codex adapter, a `node` that is the program
// The `node` never fetches: without --no-install, Bun downloads a package it does not find, by itself.
// Run `npm run build` at the root first (the pages), then `npm run build` here.
import { $, type BunPlugin } from 'bun';
import { chmodSync, cpSync, existsSync, rmSync } from 'node:fs';
import path from 'node:path';

const here = import.meta.dir, root = path.resolve(here, '../../..');
const out = path.join(here, 'out'), forNode = path.join(out, 'node'), forBun = path.join(out, 'bun');
if (!existsSync(path.join(root, 'dist', 'index.html'))) throw new Error('the pages are not built: npm run build at the root first');

/** Replaces one line of the server in the packed code only; stops the build when the line has changed. */
function rewrite(source: string, from: string, to: string) {
  if (!source.includes(from)) throw new Error(`server/index.ts no longer says: ${from}`);
  return source.replace(from, to);
}

// The changes the server would need to be packed, made at build time instead (see prototype/notes/server-bun.md)
const changes: BunPlugin = {
  name: 'the server, packed',
  setup(build) {
    build.onResolve({ filter: /^node-pty$/ }, () => ({ path: path.join(here, 'pty.ts') }));
    build.onLoad({ filter: /[\\/]server[\\/]index\.ts$/ }, async ({ path: file }) => {
      let source = await Bun.file(file).text();
      // inside a compiled program, the code's own path is not on the disk: what ships is beside the program
      source = rewrite(source, "path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..')", 'path.dirname(process.execPath)');
      // the program's own path starts the server again: the Codex adapter gets the `node` beside it
      source = rewrite(source, ': process.execPath, codexScript', ": path.join(ROOT, 'node'), codexScript");
      return { contents: source, loader: 'ts' };
    });
  },
};

rmSync(out, { recursive: true, force: true });

await $`${path.join(root, 'node_modules/.bin/vite')} build -c vite.desktop.config.ts --outDir ${forNode} --logLevel warn`.cwd(root);
rmSync(path.join(forNode, 'desktop'), { recursive: true, force: true });
const pty = path.join(root, 'node_modules/node-pty');
for (const part of ['package.json', 'lib', `prebuilds/${process.platform}-${process.arch}`]) {
  cpSync(path.join(pty, part), path.join(forNode, 'node_modules/node-pty', part), { recursive: true, filter: (file) => !/\.(map|test\.js|pdb)$/.test(file) });
}

const result = await Bun.build({
  entrypoints: [path.join(here, 'packed.ts')],
  // by default such a program obeys the bunfig.toml and .env of the folder it starts in: a project's code would run
  compile: { outfile: path.join(forBun, 'atrium'), autoloadBunfig: false, autoloadDotenv: false },
  plugins: [changes],
});
if (!result.success) throw new AggregateError(result.logs, 'the program was not built');
// what `node` starts is Bun again: none of the folder's settings, and BUN_BE_BUN is not left to what it starts in turn
await Bun.write(path.join(forBun, 'as-node.js'), 'delete process.env.BUN_BE_BUN;\n');
await Bun.write(path.join(forBun, 'node'), '#!/bin/sh\ndir=$(dirname "$0")\nBUN_BE_BUN=1 exec "$dir/atrium" --no-install --no-env-file --config=/dev/null --preload="$dir/as-node.js" "$@"\n');
chmodSync(path.join(forBun, 'node'), 0o755);

for (const folder of [forNode, forBun]) {
  cpSync(path.join(root, 'dist'), path.join(folder, 'dist'), { recursive: true });
  cpSync(path.join(root, 'package.json'), path.join(folder, 'package.json'));
  cpSync(path.join(root, 'node_modules/@agentclientprotocol/codex-acp/dist/index.js'), path.join(folder, 'codex-acp.mjs'));
}
console.log(`built ${path.relative(root, forNode)} and ${path.relative(root, forBun)}`);
