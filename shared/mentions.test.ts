import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { findMentions, isNamedBy, mentionAt, mentionNames, writtenNames } from './mentions.ts';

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

  it('finds nothing in a text without "@", and ignores an empty name', () => {
    assert.deepEqual(findMentions('Ana et PL', names), []);
    assert.deepEqual(findMentions('@ seul, @', ['', 'Ana']), []);
    assert.deepEqual(findMentions('@Ana', ['', 'Ana']), [{ start: 0, end: 4, name: 'Ana' }]);
  });

  it('answers the same on a second call with the same names, whose list it leaves as it was', () => {
    const list = ['Ana', 'Ana Lou', 'Élodie', '2nd'];
    const read = () => findMentions('@ANA LOU, @élodie, @ÉLODIE, @2nd et @ana', list).map((mention) => mention.name);
    assert.deepEqual(read(), ['Ana Lou', 'Élodie', 'Élodie', '2nd', 'Ana']);
    assert.deepEqual(read(), ['Ana Lou', 'Élodie', 'Élodie', '2nd', 'Ana']);
    assert.deepEqual(list, ['Ana', 'Ana Lou', 'Élodie', '2nd']);
  });

  it('stays quick with thousands of names, called for every piece of every message', () => {
    const many = Array.from({ length: 5000 }, (_, i) => `${String.fromCodePoint(97 + (i % 26))} session ${i}${' b'.repeat((i * 7) % 13)}`);
    const from = performance.now();
    for (let i = 0; i < 1000; i++) {
      assert.equal(findMentions('a piece of a message with no name in it', many).length, 0);
      assert.equal(findMentions(`ask @${many[25]} about it`, many).length, 1);
    }
    const spent = performance.now() - from;
    assert.ok(spent < 400, `${Math.round(spent)} ms`);
  });

  it('lists every name written after an "@", whatever stands around it: Markdown decides what is a mention', () => {
    assert.deepEqual(writtenNames('_@ana_ and @Ana Lou', names).sort((a, b) => a.localeCompare(b)), ['Ana', 'Ana Lou']);
    assert.deepEqual(writtenNames('Ana, pl@example.com and @Bob', names), []);
    assert.deepEqual(writtenNames('no one here', names), []);
  });
});
