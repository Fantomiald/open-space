import { copyFileSync } from 'node:fs';

for (const [source, target] of [['preload.cjs', 'desktop/preload.cjs'], ['build/icon.png', 'desktop/icon.png'], ['simulator-host.mjs', 'desktop/simulator-host.mjs'], ['dictation-host.mjs', 'desktop/dictation-host.mjs'], ['licenses/serve-sim.LICENSE', 'serve-sim.LICENSE'], ['licenses/sherpa-onnx.LICENSE', 'sherpa-onnx.LICENSE']]) {
  copyFileSync(new URL(`../desktop/${source}`, import.meta.url), new URL(`../out/${target}`, import.meta.url));
}

for (const [source, target] of [['dist/index.js', 'codex-acp.mjs'], ['LICENSE', 'codex-acp.LICENSE']]) {
  copyFileSync(new URL(`../node_modules/@agentclientprotocol/codex-acp/${source}`, import.meta.url), new URL(`../out/${target}`, import.meta.url));
}
