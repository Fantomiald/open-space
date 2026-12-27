// The ACP agents Snowkite ships, as scripts/update-agent-catalog.ts writes them in agent-catalog-data.json, which the Rust
// server reads too.
import type { CatalogAgent } from './agent-catalog.ts';
import catalog from './agent-catalog-data.json' with { type: 'json' };

export const AGENT_CATALOG = catalog as readonly CatalogAgent[];
