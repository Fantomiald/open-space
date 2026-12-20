import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { markHue, markKind } from './agent-mark.ts';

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
  });

  it('falls back to a robot when nothing says what it does', () => {
    assert.equal(markKind('Margot', ''), 'agent');
    assert.equal(markKind('Margot'), 'agent');
  });

  it('keeps one colour per name', () => {
    assert.equal(markHue('Pico'), markHue('Pico'));
    assert.ok(markHue('Pico') >= 0 && markHue('Pico') < 12);
  });
});
