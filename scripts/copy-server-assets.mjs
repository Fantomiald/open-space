import { copyFileSync } from 'node:fs';

for (const [source, target] of [['dist/index.js', 'codex-acp.mjs'], ['LICENSE', 'codex-acp.LICENSE']]) {
  copyFileSync(new URL(`../node_modules/@agentclientprotocol/codex-acp/${source}`, import.meta.url), new URL(`../out/${target}`, import.meta.url));
}
