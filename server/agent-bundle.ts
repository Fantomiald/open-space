// The agent's files as the hub ships them with `install` (shared/agent-protocol.ts AGENT_FILES), and their version.
// With `npm start` they are the repository's own; in the app, the bundled server sits in out/server/ and finds them
// copied under out/agent-files/ (scripts/copy-desktop-assets.mjs).
import { existsSync, readFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { agentVersion } from '../agent/version.ts';
import { AGENT_FILES } from '../shared/agent-protocol.ts';

export interface AgentBundle { version: string; files: { path: string; data: string }[] }

/** The folder holding AGENT_FILES at their relative paths: out/agent-files in the app, else the repository. */
export function agentRoot(): string {
  // server/agent-bundle.ts, or out/server/index.js once bundled: either way one level below the root
  const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
  const copied = path.join(root, 'agent-files');
  return existsSync(path.join(copied, AGENT_FILES[0])) ? copied : root;
}

const bundles = new Map<string, AgentBundle>();

/** The files (base64) and their version, read once per root: they only change with Open Space itself. */
export function readAgentBundle(root: string = agentRoot()): AgentBundle {
  const cached = bundles.get(root);
  if (cached) return cached;
  const contents = new Map(AGENT_FILES.map((file) => [file, readFileSync(path.join(root, file))]));
  const bundle = {
    version: agentVersion((file) => contents.get(file as (typeof AGENT_FILES)[number])?.toString('utf8') ?? ''),
    files: AGENT_FILES.map((file) => ({ path: file, data: contents.get(file)?.toString('base64') ?? '' })),
  };
  bundles.set(root, bundle);
  return bundle;
}
