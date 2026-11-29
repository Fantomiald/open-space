import { copyFileSync, mkdirSync } from 'node:fs';
import { AGENT_FILES } from '../shared/agent-protocol.ts';

for (const [source, target] of [['preload.cjs', 'preload.cjs'], ['build/icon.png', 'icon.png']]) {
  copyFileSync(new URL(`../desktop/${source}`, import.meta.url), new URL(`../out/desktop/${target}`, import.meta.url));
}

// the remote machines' agent, shipped by the bundled server as files (server/agent-bundle.ts reads out/agent-files/)
for (const file of AGENT_FILES) {
  const target = new URL(`../out/agent-files/${file}`, import.meta.url);
  mkdirSync(new URL('.', target), { recursive: true });
  copyFileSync(new URL(`../${file}`, import.meta.url), target);
}
