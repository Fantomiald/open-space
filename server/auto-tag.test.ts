import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { buildTagArgs, cleanTag, readTagOutput, tagPrompt } from './auto-tag.ts';

describe('automatic tag', () => {
  it('keeps two words at most, without quotes, punctuation or capitals', () => {
    assert.equal(cleanTag('Paywall'), 'paywall');
    assert.equal(cleanTag('"Session renommée."'), 'session renommée');
    assert.equal(cleanTag('dark mode for the blog'), 'dark mode');
    assert.equal(cleanTag('auto-tag'), 'auto-tag');
    assert.equal(cleanTag('-'), null);
    assert.equal(cleanTag('  '), null);
    assert.equal(cleanTag("Je n'ai pas assez de contexte pour donner un tag."), null);
  });

  it('follows the user\'s rule, capitals included', () => {
    assert.equal(cleanTag('PROJ-1576', true), 'PROJ-1576');
    assert.ok(buildTagArgs('PROJ-1576 fix the login', 'the ticket key').includes(tagPrompt('the ticket key')));
    assert.match(tagPrompt('the ticket key'), /the ticket key$/);
    assert.ok(!tagPrompt('').includes('rule'));
  });

  it('picks among the user\'s tags, spelled as theirs, with what each is for', () => {
    const named = (...names: string[]) => names.map((name) => ({ name, hint: '' }));
    const prompt = tagPrompt('', [{ name: 'Pro', hint: 'work tickets' }, { name: 'Acme Media', hint: '' }]);
    assert.match(prompt, /"Pro" \(work tickets\), "Acme Media"/);
    assert.ok(!tagPrompt('').includes('files their sessions'));
    assert.ok(buildTagArgs('fix the paywall', '', named('Pro', 'Acme Media')).includes(tagPrompt('', named('Pro', 'Acme Media'))));
    assert.equal(readTagOutput(JSON.stringify({ result: '"acme média".' }), false, named('Pro', 'Acme Media')), 'Acme Media');
    assert.equal(readTagOutput(JSON.stringify({ result: 'Acme Media Digital' }), false, named('Acme Media Digital')), 'Acme Media Digital', 'a saved tag may be longer than two words');
    assert.equal(readTagOutput(JSON.stringify({ result: 'Paywall' }), false, named('Pro')), 'paywall', 'none fits: a tag of its own, lowercase');
  });

  it('reads the answer of claude -p, and nothing from an error', () => {
    assert.equal(readTagOutput(JSON.stringify({ type: 'result', is_error: false, result: 'listagents' })), 'listagents');
    assert.equal(readTagOutput(JSON.stringify({ type: 'result', is_error: true, result: 'Not logged in' })), null);
    assert.equal(readTagOutput('not json'), null);
  });

  it('asks Haiku without the folder\'s settings, MCP servers nor commands, the message after "--"', () => {
    const args = buildTagArgs('--help me with the paywall');
    assert.deepEqual(args.slice(args.indexOf('--model'), args.indexOf('--model') + 2), ['--model', 'haiku']);
    for (const flag of ['--no-session-persistence', '--strict-mcp-config', '--disable-slash-commands']) assert.ok(args.includes(flag));
    assert.ok(!args.includes('--tools'));
    assert.equal(args.at(-2), '--');
    assert.equal(args.at(-1), 'Request:\n--help me with the paywall');
  });
});
