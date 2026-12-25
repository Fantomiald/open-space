import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { markHue, markKind, markSide } from './agent-mark.ts';

describe('the mark of an agent', () => {
  it('reads its icon from its name, role and command', () => {
    assert.equal(markKind('Lead', 'Chef d’orchestre'), 'lead');
    assert.equal(markKind('QA-staging', 'QA staging', '/qa'), 'test');
    assert.equal(markKind('Deploy-back', 'Deploy back', '/release-deploy'), 'deploy');
    assert.equal(markKind('Health', 'Santé', '/release-health'), 'health');
    assert.equal(markKind('Pico', 'Code le paywall'), 'code');
    assert.equal(markKind('Lulu', 'Maquette le paywall'), 'design');
    assert.equal(markKind('Pricing', 'Recherche les prix', '/kit:pricing'), 'money');
    assert.equal(markKind('Pico', 'Développeur'), 'code');
    assert.equal(markKind('Plume', 'Rédacteur'), 'write');
    assert.equal(markKind('Momo', 'Référencement'), 'store');
    assert.equal(markKind('Bouba', 'Marketing'), 'grow');
    assert.equal(markKind('Lex', 'Juridique'), 'legal');
    assert.equal(markKind('Rex', 'Relecteur de code'), 'review');
    assert.equal(markKind('Nudge stale pull requests'), 'merge');
  });

  it('falls back to a robot when nothing says what it does', () => {
    assert.equal(markKind('Margot', ''), 'agent');
    assert.equal(markKind('Margot'), 'agent');
  });

  it('tells two names of one role and one colour apart by the side their light comes from', () => {
    const [links, nightly] = ['Docs link check', 'Nightly end-to-end tests'];
    assert.equal(markKind(links), markKind(nightly));
    assert.equal(markHue(links), markHue(nightly));
    assert.notEqual(markSide(links), markSide(nightly));
  });

  it('keeps one colour per name', () => {
    assert.equal(markHue('Pico'), markHue('Pico'));
    assert.ok(markHue('Pico') >= 0 && markHue('Pico') < 6);
  });
});
