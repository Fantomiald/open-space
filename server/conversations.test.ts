import assert from 'node:assert/strict';
import { existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { after, describe, it } from 'node:test';
import { agentLaunch, importConversation, lastUse, lastExchanges, listConversations, projectFolder, searchConversations } from './conversations.ts';

const home = mkdtempSync(path.join(os.tmpdir(), 'office-conversations-'));
after(() => rmSync(home, { recursive: true, force: true, maxRetries: 10 }));
const cwd = '/Users/me/code/my_app';
const A = '0552561c-ed98-44d9-97f9-e8b3abc2bf14';
const B = 'c0e9b38f-6acd-4694-a6dd-7a19abdba4f6';
const line = (record: object) => JSON.stringify(record);

describe('Claude Code conversations on disk', () => {
  const folder = projectFolder(cwd, home);
  mkdirSync(folder, { recursive: true });
  writeFileSync(path.join(folder, `${A}.jsonl`), [
    line({ type: 'last-prompt', sessionId: A }),
    line({ type: 'user', isMeta: true, message: { role: 'user', content: '<local-command-caveat>…' } }),
    line({ type: 'user', message: { role: 'user', content: '<command-name>/model</command-name>' } }),
    line({ type: 'user', message: { role: 'user', content: 'Compare les deux flows Atlas' } }),
    line({ type: 'ai-title', aiTitle: 'Atlas business flows comparison' }),
    line({ type: 'assistant', message: { content: [{ type: 'thinking', thinking: '…' }, { type: 'text', text: 'Le premier est plus simple.' }] } }),
    line({ type: 'user', message: { content: [{ type: 'tool_result', content: 'x' }] } }),
    'not json',
  ].join('\n'));
  writeFileSync(path.join(folder, `${B}.jsonl`), line({ type: 'queue-operation' }));
  writeFileSync(path.join(folder, 'notes.txt'), 'x');

  it('finds the folder of a project the way Claude Code names it', () => {
    assert.equal(path.basename(projectFolder('/Users/me/code/my_app', home)), '-Users-me-code-my-app');
  });

  it('lists the conversations with their title and first message, without empty ones or those already open', async () => {
    assert.deepEqual((await listConversations(cwd, new Set(), home)).map(({ id, title, preview }) => ({ id, title, preview })),
      [{ id: A, title: 'Atlas business flows comparison', preview: 'Compare les deux flows Atlas' }]);
    assert.deepEqual(await listConversations(cwd, new Set([A]), home), []);
    assert.deepEqual(await listConversations('/nowhere', new Set(), home), []);
  });

  it('finds the conversations whose messages hold every word, whatever their case and accents, with the latest such message', async () => {
    const searched = '/Users/me/code/searched';
    mkdirSync(projectFolder(searched, home), { recursive: true });
    writeFileSync(path.join(projectFolder(searched, home), `${A}.jsonl`), [
      line({ type: 'custom-title', customTitle: 'PL' }),
      line({ type: 'user', message: { role: 'user', content: 'Est-ce que PROJ-1539 est faisable ?' } }),
      line({ type: 'user', message: { role: 'user', content: 'et PROJ-1569 avis ?' } }),
      line({ type: 'assistant', message: { content: [{ type: 'text', text: 'Le Déploiement de PROJ-1569 attend la variable.' }] } }),
      line({ type: 'user', message: { content: [{ type: 'tool_result', content: 'déploiement proj-1539 dans un outil' }] } }),
    ].join('\n'));
    const found = (query: string) => searchConversations(searched, query, new Set(), home);
    const [hit] = await found('proj-1569 deploiement');
    assert.equal(hit.title, 'PL · Est-ce que PROJ-1539 est faisable ?');
    assert.equal(hit.match?.text.slice(hit.match.start, hit.match.start + hit.match.length), 'PROJ-1569', 'the first word, when the words are not side by side');
    assert.equal((await found('PROJ-1569'))[0].match?.text, 'Le Déploiement de PROJ-1569 attend la variable.');
    assert.deepEqual(await found('proj-1539 déploiement'), [], 'only a tool result holds both words');
    assert.deepEqual(await searchConversations(searched, 'PROJ-1569', new Set([A]), home), []);
  });

  it('keeps the latest matching message of a file read in several pieces, where most lines match', async () => {
    const searched = '/Users/me/code/large';
    mkdirSync(projectFolder(searched, home), { recursive: true });
    const filler = line({ type: 'user', message: { content: [{ type: 'tool_result', content: `le build ${'x'.repeat(1000)}` }] } });
    writeFileSync(path.join(projectFolder(searched, home), `${A}.jsonl`), [
      line({ type: 'user', message: { role: 'user', content: 'Corrige le build du matin' } }),
      ...Array.from({ length: 20_000 }, () => filler),
      line({ type: 'user', message: { role: 'user', content: 'Relance le build du soir' } }),
    ].join('\n'));
    assert.equal((await searchConversations(searched, 'le build', new Set(), home))[0]?.match?.text, 'Relance le build du soir');
  });

  it('stops a search once its bytes are spent, and throws once it is called off', async () => {
    const searched = '/Users/me/code/budget';
    mkdirSync(projectFolder(searched, home), { recursive: true });
    writeFileSync(path.join(projectFolder(searched, home), `${A}.jsonl`), line({ type: 'user', message: { role: 'user', content: 'Relance le build' } }));
    assert.equal((await searchConversations(searched, 'build', new Set(), home, new Map(), { bytes: 1 })).length, 1, 'the piece read is searched');
    assert.deepEqual(await searchConversations(searched, 'build', new Set(), home, new Map(), { bytes: 0 }), []);
    const controller = new AbortController();
    controller.abort();
    await assert.rejects(searchConversations(searched, 'build', new Set(), home, new Map(), { signal: controller.signal }));
  });

  it('finds first the conversations whose kept tags hold every word, even when no message does', async () => {
    const searched = '/Users/me/code/tagged';
    mkdirSync(projectFolder(searched, home), { recursive: true });
    writeFileSync(path.join(projectFolder(searched, home), `${A}.jsonl`), line({ type: 'user', message: { role: 'user', content: 'Corrige le build' } }));
    writeFileSync(path.join(projectFolder(searched, home), `${B}.jsonl`), line({ type: 'user', message: { role: 'user', content: 'Le build de PROJ-1576 casse' } }));
    const tags = new Map([[A, ['PROJ-1576', 'Acme']]]);
    assert.deepEqual((await searchConversations(searched, 'proj-1576', new Set(), home, tags)).map(({ id, match }) => ({ id, matched: !!match })),
      [{ id: A, matched: false }, { id: B, matched: true }]);
    assert.deepEqual((await searchConversations(searched, 'acme build', new Set(), home, tags)).map(({ id }) => id), [], 'every word in the tags, or every word in one message');
    assert.deepEqual(await searchConversations(searched, 'proj-1576', new Set([A, B]), home, tags), []);
  });

  it('puts the name of an Atrium session (its custom title) before what it was asked', async () => {
    const named = '/Users/me/code/named';
    mkdirSync(projectFolder(named, home), { recursive: true });
    writeFileSync(path.join(projectFolder(named, home), `${A}.jsonl`), [
      line({ type: 'custom-title', customTitle: 'Margot', sessionId: A }),
      line({ type: 'user', message: { role: 'user', content: 'Corrige le bug du login' } }),
    ].join('\n'));
    assert.deepEqual((await listConversations(named, new Set(), home)).map(({ title }) => title), ['Margot · Corrige le bug du login']);
    writeFileSync(path.join(projectFolder(named, home), `${A}.jsonl`), [
      line({ type: 'custom-title', customTitle: 'Session 1', sessionId: A }),
      line({ type: 'user', message: { role: 'user', content: 'Corrige le bug du login' } }),
    ].join('\n'));
    assert.deepEqual((await listConversations(named, new Set(), home)).map(({ title, name }) => [title, name]), [['Corrige le bug du login', undefined]]);
  });

  it('lists the conversations of the folder\'s worktrees (Claude Desktop\'s), and copies one to the folder to reopen it', async () => {
    const repo = '/Users/me/code/desktop';
    const C = '7d1c2e3f-0a1b-4c2d-8e3f-9a0b1c2d3e4f';
    const worktree = projectFolder(path.join(repo, '.claude', 'worktrees', 'fix-login-1a2b3c'), home);
    mkdirSync(path.join(worktree, C, 'subagents'), { recursive: true });
    writeFileSync(path.join(worktree, `${C}.jsonl`), [
      line({ type: 'custom-title', customTitle: 'Réparer le login' }),
      line({ type: 'user', message: { role: 'user', content: 'Le login plante' } }),
    ].join('\n'));
    writeFileSync(path.join(worktree, C, 'subagents', 'agent-1.jsonl'), '{}\n');
    mkdirSync(projectFolder(`${repo}-other`, home), { recursive: true });
    writeFileSync(path.join(projectFolder(`${repo}-other`, home), `${B}.jsonl`), line({ type: 'user', message: { content: 'ailleurs' } }));

    assert.deepEqual((await listConversations(repo, new Set(), home)).map(({ id, title, name }) => ({ id, title, name })), [{ id: C, title: 'Réparer le login', name: undefined }]);
    assert.equal((await searchConversations(repo, 'login', new Set(), home))[0]?.id, C);
    assert.equal(await importConversation(repo, C, home), true);
    assert.ok(existsSync(path.join(projectFolder(repo, home), `${C}.jsonl`)));
    assert.ok(existsSync(path.join(projectFolder(repo, home), C, 'subagents', 'agent-1.jsonl')));
    assert.ok(existsSync(path.join(worktree, `${C}.jsonl`)), 'the Desktop session keeps its own');
    assert.equal(await importConversation(repo, C, home), false);
    assert.deepEqual((await listConversations(repo, new Set(), home)).map(({ id }) => id), [C], 'listed once');
  });

  it('reads the last exchanges, what the user said and what Claude answered', async () => {
    assert.deepEqual(await lastExchanges(cwd, A, 8, home), [
      { who: 'user', text: 'Compare les deux flows Atlas' },
      { who: 'assistant', text: 'Le premier est plus simple.' },
    ]);
    assert.deepEqual(await lastExchanges(cwd, '../etc', 8, home), []);
  });

  it('reads how full the context was: the last answer of the main thread, or what a compaction left', async () => {
    const C = '2f0c8d3e-5b1a-4c7e-9d2f-6a8b0c1e3f57';
    const usage = (input: number) => ({ input_tokens: 2, cache_creation_input_tokens: input, cache_read_input_tokens: 1000, output_tokens: 8 });
    const write = (...records: object[]) => writeFileSync(path.join(folder, `${C}.jsonl`), records.map(line).join('\n'));
    write(
      { type: 'assistant', message: { model: 'claude-opus-5-5', usage: usage(40_000) } },
      { type: 'assistant', isSidechain: true, message: { model: 'claude-haiku-5-5', usage: usage(5) } },
    );
    assert.deepEqual((await lastUse(cwd, C, home)).context, { used: 41_010, model: 'claude-opus-5-5' });
    write(
      { type: 'assistant', message: { model: 'claude-opus-5-5', usage: usage(40_000) } },
      { type: 'system', subtype: 'compact_boundary', compactMetadata: { trigger: 'manual', preTokens: 41_010, postTokens: 5250 } },
    );
    assert.deepEqual((await lastUse(cwd, C, home)).context, { used: 5250, model: 'claude-opus-5-5' });
    assert.equal((await lastUse(cwd, B, home)).context, null, 'no answer yet');
    assert.equal((await lastUse(cwd, '../etc', home)).context, null);
  });

  it('reads the prompt cache of the main thread: one request per answer, sent when the entry before it was written', async () => {
    const C = '7d1e2f30-4a5b-4c6d-8e9f-0a1b2c3d4e5f';
    const usage = (read: number, written: number) => ({ input_tokens: 2, cache_read_input_tokens: read, cache_creation_input_tokens: written, cache_creation: { ephemeral_5m_input_tokens: 0, ephemeral_1h_input_tokens: written }, output_tokens: 10 });
    const answer = (id: string, timestamp: string, read: number, written: number) => ({ type: 'assistant', timestamp, message: { id, model: 'claude-opus-5-5', usage: usage(read, written) } });
    writeFileSync(path.join(folder, `${C}.jsonl`), [
      { type: 'user', timestamp: '2026-11-20T10:00:00.000Z', message: { content: 'go' } },
      answer('m1', '2026-11-20T10:00:05.000Z', 0, 20_000),
      answer('m1', '2026-11-20T10:00:06.000Z', 0, 20_000),
      { type: 'assistant', isSidechain: true, timestamp: '2026-11-20T10:00:07.000Z', message: { id: 's1', model: 'claude-haiku-5-5', usage: usage(0, 9) } },
      { type: 'user', timestamp: '2026-11-20T12:00:00.000Z', message: { content: [{ type: 'tool_result', content: 'x' }] } },
      answer('m2', '2026-11-20T12:00:04.000Z', 0, 20_100),
    ].map(line).join('\n'));
    const { cache } = await lastUse(cwd, C, home);
    assert.deepEqual(cache?.requests.map(({ at, model, read, write }) => ({ at, model, read, write })), [
      { at: Date.parse('2026-11-20T10:00:00.000Z'), model: 'claude-opus-5-5', read: 0, write: 20_000 },
      { at: Date.parse('2026-11-20T12:00:00.000Z'), model: 'claude-opus-5-5', read: 0, write: 20_100 },
    ], 'the repeated block and the sub-agent left out');
    assert.equal(cache?.requests[1].rebuild, 'idle', 'sent two hours after a cache kept one hour');
  });
});


describe('How a sub-agent was launched', () => {
  const subagents = path.join(projectFolder(cwd, home), A, 'subagents');
  mkdirSync(subagents, { recursive: true });
  writeFileSync(path.join(subagents, 'agent-af0bd0a530450e836.meta.json'), line({ agentType: 'opus', description: 'Vidéos', toolUseId: 'toolu_01XrkihB9qTwFQgufxpbKzLp', requestShape: 'background' }));
  writeFileSync(path.join(subagents, 'agent-a2c808b20819e745d.meta.json'), 'not json');

  it('reads its Agent call, type and description from the record next to the transcript', () => {
    assert.deepEqual(agentLaunch(cwd, A, 'af0bd0a530450e836', home), { call: 'toolu_01XrkihB9qTwFQgufxpbKzLp', type: 'opus', description: 'Vidéos' });
  });

  it('gives nothing for an unknown, unreadable or suspicious id', () => {
    assert.equal(agentLaunch(cwd, A, 'a0000000000000000', home), null);
    assert.equal(agentLaunch(cwd, A, 'a2c808b20819e745d', home), null);
    assert.equal(agentLaunch(cwd, A, '../../x', home), null);
  });
});
