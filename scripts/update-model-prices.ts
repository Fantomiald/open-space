// Rewrites the list prices Atrium ships for the models it has no price of its own for (shared/model-prices-data.ts), from
// OpenRouter's public catalog. Run by hand before a release: `node scripts/update-model-prices.ts`.
import { writeFileSync } from 'node:fs';
import { modelKey } from '../shared/usage.ts';

interface Listed { id: string; pricing: { prompt?: string; completion?: string; input_cache_read?: string }; architecture?: { output_modalities?: string[] } }

const answer = await fetch('https://openrouter.ai/api/v1/models');
if (!answer.ok) throw new Error(`OpenRouter answered ${answer.status}`);
const { data } = await answer.json() as { data: Listed[] };

const perMillion = (price: string | undefined) => Number((Number(price ?? 0) * 1_000_000).toFixed(4));
const prices = new Map<string, [number, number, number]>();
for (const { id, pricing, architecture } of data) {
  if (id.startsWith('anthropic/') || id.includes(':') || !architecture?.output_modalities?.includes('text')) continue;
  const input = perMillion(pricing.prompt);
  const output = perMillion(pricing.completion);
  if (!(input > 0) || !(output > 0)) continue;
  const key = modelKey(id);
  const known = prices.get(key);
  if (!known || known[1] < output) prices.set(key, [input, output, perMillion(pricing.input_cache_read) || input]);
}
if (prices.size < 100) throw new Error(`only ${prices.size} prices: the catalog changed shape`);

const lines = [...prices].sort(([a], [b]) => (a < b ? -1 : 1)).map(([key, price]) => `  ${JSON.stringify(key)}: ${JSON.stringify(price)},`);
writeFileSync(new URL('../shared/model-prices-data.ts', import.meta.url), `// Written by scripts/update-model-prices.ts from OpenRouter's catalog (openrouter.ai/api/v1/models), ${new Date().toISOString().slice(0, 10)}: never by hand.
/** Dollars per million tokens, by model key (modelKey in shared/usage.ts): input, output, cache read. */
export const MODEL_PRICES: Readonly<Record<string, readonly [number, number, number]>> = {
${lines.join('\n')}
};
`);
console.log(`${prices.size} prices`);
