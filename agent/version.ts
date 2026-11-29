// The agent's version: a hash of its shipped files. The hub computes it over its own copy and the agent over what is
// on the machine; when they differ, the hub installs its files.
import { createHash } from 'node:crypto';
import { AGENT_FILES } from '../shared/agent-protocol.ts';

/** sha256 of every shipped file in AGENT_FILES order (`${path}\n${content}\n`), hex, first 16 characters. */
export function agentVersion(read: (file: string) => string): string {
  const hash = createHash('sha256');
  for (const file of AGENT_FILES) hash.update(`${file}\n${read(file)}\n`);
  return hash.digest('hex').slice(0, 16);
}
