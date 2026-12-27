import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import type { AddedAgent } from '../../shared/providers.ts';
import { agentOffers, FEW_AGENTS, fewOffers, lacksNode, ownAgentId, withAgent, withoutAgent } from './agent-catalog.ts';

const goose: AddedAgent = { id: 'acp-goose', name: 'Goose', command: 'goose acp', on: false, model: 'big' };

describe('the agents on offer', () => {
  it('puts those installed and not added first, and says how each stands', () => {
    const offers = agentOffers({ preferences: { agents: [goose] }, status: { codex: 'ready' }, catalogFound: ['goose', 'cline'] });
    assert.deepEqual(offers[0], { cli: 'acp-cline', name: 'Cline', state: 'here' });
    assert.equal(offers.find((offer) => offer.cli === 'acp-goose')?.state, 'added');
    assert.equal(offers.find((offer) => offer.cli === 'codex')?.state, 'added');
    assert.equal(offers.find((offer) => offer.cli === 'gemini')?.state, 'missing');
  });

  it('shows only a few at first: those installed, none already in the list', () => {
    const few = fewOffers({ preferences: { agents: [goose] }, status: { codex: 'ready' }, catalogFound: ['cline'] });
    assert.equal(few.length, FEW_AGENTS);
    assert.equal(few[0]?.cli, 'acp-cline');
    assert.ok(few.every((offer) => offer.state !== 'added'));
  });

  it('searches by name, whatever the case', () => {
    assert.deepEqual(agentOffers({ preferences: {}, status: {}, catalogFound: [] }, ' COPIL ').map((offer) => offer.name), ['GitHub Copilot']);
  });
});

describe('an agent installed on a computer without Node', () => {
  it('lacks it until it has a status, and only when the computer says so', () => {
    assert.equal(lacksNode('codex', { status: {}, needsNode: ['codex', 'browser'] }), true);
    assert.equal(lacksNode('codex', { status: { codex: 'signedOut' }, needsNode: ['codex'] }), false);
    assert.equal(lacksNode('gemini', { status: {}, needsNode: ['codex'] }), false);
    assert.equal(lacksNode('codex', { status: {}, needsNode: [] }), false);
  });
});

describe('the list of added agents', () => {
  it('keeps the others when one is added or removed', () => {
    const { agents } = withAgent({ agents: [goose] }, { id: 'acp-cline', name: 'Cline', command: 'cline --acp' });
    assert.deepEqual(agents, [goose, { id: 'acp-cline', name: 'Cline', command: 'cline --acp', on: true, model: '' }]);
    assert.deepEqual(withoutAgent({ agents, defaultProvider: 'codex' }, 'acp-cline'), { agents: [goose] });
  });

  it('gives new sessions back to Claude when the default agent is removed', () => {
    assert.deepEqual(withoutAgent({ agents: [goose], defaultProvider: 'acp-goose' }, 'acp-goose'), { agents: [], defaultProvider: 'claude' });
  });

  it('gives each command of the user’s own an id of its own', () => {
    assert.equal(ownAgentId({}), 'acp-own-1');
    assert.equal(ownAgentId({ agents: [{ ...goose, id: 'acp-own-1' }] }), 'acp-own-2');
  });
});
