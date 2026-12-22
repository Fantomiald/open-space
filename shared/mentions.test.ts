import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { findMentions, isNamedBy, mentionAt, mentionNames } from './mentions.ts';

describe('mentions', () => {
  const names = ['PL', 'Ana', 'Ana Lou', 'Zoé'];

  it('finds the sessions named by "@", the longest name first, in any case', () => {
    assert.deepEqual(findMentions('va demander à @pl comment elle a fait', names), [{ start: 14, end: 17, name: 'PL' }]);
    assert.deepEqual(findMentions('@Ana Lou et @Ana, puis @zoé.', names).map((mention) => mention.name), ['Ana Lou', 'Ana', 'Zoé']);
  });

  it('skips an email, a name that goes on, and a name no session has', () => {
    assert.deepEqual(findMentions('écris à pl@example.com, @Anabelle ou @Bob', names), []);
  });

  it('reads the "@" being typed under the caret', () => {
    assert.deepEqual(mentionAt('va voir @Li', 11), { start: 8, end: 11, typed: 'Li' });
    assert.deepEqual(mentionAt('@', 1), { start: 0, end: 1, typed: '' });
    assert.equal(mentionAt('pl@exa', 6), null);
    assert.equal(mentionAt('@Li puis', 8), null);
  });

  it('goes on after a space while a session’s name does, accents and case aside', () => {
    const long = ['Pull requests en attente', 'Ana', 'Ana Lou', 'Équipe été'];
    const typed = (text: string) => mentionAt(text, text.length, long)?.typed ?? null;
    assert.equal(typed('après @pull '), 'pull ');
    assert.equal(typed('après @pull req'), 'pull req');
    assert.equal(typed('@requests en att'), 'requests en att');
    assert.equal(typed('@equipe é'), 'equipe é');
    assert.equal(typed('@ana l'), 'ana l');
    assert.equal(typed('@Ana '), null, 'a whole name is done: Enter sends');
    assert.equal(typed('@Pull requests en attente '), null);
    assert.equal(typed('@pull puis autre chose'), null);
    assert.equal(typed('@pull\nreq'), null);
    assert.equal(typed('@src/app.ts puis'), null);
  });

  it('reads a quoted path being typed, spaces included, up to its closing quote after the caret', () => {
    assert.deepEqual(mentionAt('lis @"my no', 11), { start: 4, end: 11, typed: '"my no' });
    assert.deepEqual(mentionAt('lis @"my docs/" vite', 14), { start: 4, end: 15, typed: '"my docs/' });
    assert.deepEqual(mentionAt('lis @"my f puis "ceci"', 10), { start: 4, end: 10, typed: '"my f' });
    assert.equal(mentionAt('lis @"my notes.txt" ', 20), null);
  });

  it('does not take a path for a session of the same name', () => {
    const named = ['src', 'PL', 'README'];
    assert.deepEqual(findMentions('lis @src/command/Composer.tsx et @README.md', named), []);
    assert.deepEqual(findMentions('voir @src\\lib', named), []);
    assert.deepEqual(findMentions('demande à @src, puis à @PL.', named).map((mention) => mention.name), ['src', 'PL']);
  });

  it('names a session by any of its tags too', () => {
    const iris = { name: 'Iris', tags: ['dark mode', 'Pro'] };
    const names = mentionNames([iris, { name: 'PL' }]);
    assert.deepEqual(names, ['Iris', 'dark mode', 'Pro', 'PL']);
    assert.deepEqual(findMentions('demande à @dark mode, @pro et @pl', names).map((mention) => mention.name), ['dark mode', 'Pro', 'PL']);
    assert.ok(isNamedBy('Dark Mode', iris));
    assert.ok(isNamedBy('pro', iris));
    assert.ok(isNamedBy('iris', iris));
    assert.ok(!isNamedBy('PL', iris));
  });

  it('names a session by its title too', () => {
    const landing = { name: 'PL', title: 'Landing page, nom à changer', tags: ['landing'] };
    const names = mentionNames([landing, { name: 'Iris' }]);
    assert.deepEqual(names, ['PL', 'Landing page, nom à changer', 'landing', 'Iris']);
    assert.deepEqual(findMentions('demande à @landing page, nom à changer puis @iris', names).map((mention) => mention.name), ['Landing page, nom à changer', 'Iris']);
    assert.ok(isNamedBy('landing page, nom à changer', landing));
    assert.ok(!isNamedBy('Landing page', landing));
  });
});
