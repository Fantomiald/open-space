import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import type { SessionInfo } from '../shared/protocol.ts';
import { awaitsResult, cleanResult, resultPrompt } from './turn-result.ts';

const session = (more: Partial<SessionInfo> = {}) => ({ id: 's', state: 'wait', stateSince: 1500, turns: 2, lastSeq: 9, seenSeq: 4, permissions: [], subagents: [], ...more }) as unknown as SessionInfo;

describe('the result of a turn', () => {
  it('is asked in the language of the page', () => {
    assert.match(resultPrompt('fr'), /write French only/);
    assert.match(resultPrompt('en'), /write English only/);
  });

  it('is one plain sentence, or nothing', () => {
    assert.equal(cleanResult('RESULT: **Le panier** marche — 12 tests passent.\n'), 'Le panier marche, 12 tests passent.');
    assert.equal(cleanResult('RESULT: "La page `/prix` charge en 1,1 s."'), 'La page /prix charge en 1,1 s.');
    assert.equal(cleanResult('RESULT: Le champ first_name est obligatoire.'), 'Le champ first_name est obligatoire.');
    assert.equal(cleanResult('NONE'), null);
    assert.equal(cleanResult('RESULT: NONE'), null);
    assert.equal(cleanResult('Le message ne contient aucun résultat.'), null);
    assert.equal(cleanResult(`RESULT: ${'x'.repeat(300)}`), null);
  });

  it('is asked once per turn, for a finished session nobody read since', () => {
    assert.equal(awaitsResult(session(), 1000), true);
    assert.equal(awaitsResult(session(), 1600), false);
    for (const more of [{ state: 'work' }, { seenSeq: 9 }, { quietFrom: 4 }, { turnFailed: true }, { result: { text: 'done', turn: 2 } }, { hidden: true }, { subagents: [{}] }, { background: [{}] }]) {
      assert.equal(awaitsResult(session(more as Partial<SessionInfo>), 1000), false, JSON.stringify(more));
    }
  });
});
