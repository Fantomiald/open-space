import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { ASK_MODES, WORKER_CLIS, type AskMode } from '../../shared/providers.ts';
import { AGENTS } from './agents.ts';

describe('the permission modes offered for an agent', () => {
  it('are the ones it runs differently', () => {
    for (const cli of WORKER_CLIS.filter((each) => each !== 'custom')) {
      const { sessionModes, modeEnv } = AGENTS[cli];
      const run = (mode: AskMode) => JSON.stringify([sessionModes[mode], modeEnv?.(mode)]);
      const offered = ASK_MODES[cli].map(run);
      assert.equal(new Set(offered).size, offered.length, `${cli}: two modes offered run the same`);
      for (const mode of ASK_MODES.claude) assert.ok(offered.includes(run(mode)), `${cli}: ${mode} runs like none of the modes offered`);
    }
  });
});
