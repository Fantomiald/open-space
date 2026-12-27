// The list prices Snowkite ships, as scripts/update-model-prices.ts writes them from OpenRouter's catalog in
// model-prices-data.json, which the Rust server reads too.
import prices from './model-prices-data.json' with { type: 'json' };

/** Dollars per million tokens, by model key (modelKey in shared/usage.ts): input, output, cache read. */
export const MODEL_PRICES = prices as unknown as Readonly<Record<string, readonly [number, number, number]>>;
