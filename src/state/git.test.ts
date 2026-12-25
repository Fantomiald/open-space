import assert from 'node:assert/strict';
import { test } from 'node:test';
import { newPilot, type GitFile, type GitRepo, type PrDetail } from '../../shared/git.ts';
import type { PullRequestLink } from '../../shared/protocol.ts';
import { batchesOf, dropWaiting, firstWords, isTicked, placesOf, repliesOf, repoNameOf, setGitTransport, toneOf, useGit } from './git.ts';

const file = (path: string, given: Partial<GitFile> = {}): GitFile => ({ path, status: 'modified', added: 1, removed: 0, patch: '', mine: true, ...given });
const repo = (name: string, files: GitFile[] = [], given: Partial<GitRepo> = {}): GitRepo => ({ root: `/w/${name}`, name, branch: 'export', base: 'main', onBase: false, behind: 0, unpushed: 0, published: true, remote: { host: 'github.com', repo: `acme/${name}` }, files, more: 0, commits: [], ...given });
const link = (repoName: string, number: number, head: string, given: Partial<PullRequestLink> = {}): PullRequestLink => ({ forge: 'github', host: 'github.com', repo: `acme/${repoName}`, number, url: `https://github.com/acme/${repoName}/pull/${number}`, title: 't', state: 'open', checks: 'none', review: 'none', watched: false, checkedAt: 0, head, ...given });

test('each repository comes with its branch’s latest pull request, the others after', () => {
  const places = placesOf([repo('web'), repo('api')], [link('web', 1, 'old', { state: 'merged' }), link('Web', 2, 'export'), link('web', 3, 'nadia')]);
  assert.deepEqual(places.map(({ name, link: each }) => [name, each?.number]), [['web', 2], ['api', undefined], ['#3', 3]]);
});

test('a place is named after its remote, a worktree or a lone pull request included, else after its folder', () => {
  const worktree = repo('os-lina', [], { remote: { host: 'github.com', repo: 'acme/web' } });
  const places = placesOf([worktree, repo('notes', [], { remote: undefined })], [link('api', 4, 'nadia')]);
  assert.deepEqual(places.map(repoNameOf), ['web', 'notes', 'api']);
});

test('the session’s files are ticked, the others’ and those in conflict are not; each repository is its own batch', () => {
  const web = repo('web', [file('a'), file('b', { mine: false }), file('c', { status: 'conflict' })]), api = repo('api', [file('x', { mine: false })]);
  assert.deepEqual(web.files.map((each) => isTicked(undefined, web.root, each)), [true, false, false]);
  assert.deepEqual(batchesOf([web, api], undefined).map(({ repo: { name }, files }) => [name, files]), [['web', ['a']]]);
  assert.deepEqual(batchesOf([web, api], { '/w/web/a': false, '/w/api/x': true }).map(({ files }) => files), [['x']]);
  assert.equal(batchesOf([repo('web', [], { operation: 'merge' })], undefined).length, 1);
});

test('a comment’s first words, out of the Markdown of the review apps', () => {
  assert.equal(firstWords('_⚠️ Potential issue_ | _Major_\n\n**Escape the client name.** It breaks the line.'), 'Escape the client name.');
  assert.equal(firstWords('<!-- x -->\n```ts\ncode\n```\n**Escape the client name.** It breaks.'), 'Escape the client name.');
  assert.ok(firstWords('word '.repeat(60)).endsWith('word…'));
});

test('a pull request’s colour before and after it was read', () => {
  assert.equal(toneOf(link('web', 1, 'x', { checks: 'failure' }), undefined), 'bad');
  assert.equal(toneOf(link('web', 1, 'x', { state: 'merged', checks: 'failure' }), undefined), 'done');
});

test('the answers that leave: the fix’s, those of what is left, the user’s words over them', () => {
  const thread = (id: string) => ({ id, path: 'a', line: 1, side: 'new' as const, resolved: false, trusted: true, comments: [{ id: 1, author: 'nadia', body: 'x', at: 0 }] });
  const detail = { url: 'u', author: 'alex', conflicts: false, checks: [], threads: [thread('A'), thread('B'), thread('C')] } as unknown as PrDetail;
  const pilot = { ...newPilot(), verdicts: { B: { verdict: 'leave' as const, reply: 'No.', heard: 1 } }, fix: { status: 'ready' as const, items: ['A'], from: 'x', at: 0, replies: { A: 'Done.' } } };
  assert.deepEqual(repliesOf(detail, pilot, { 'reply u A': 'Done, thanks.' }).map(({ thread: { id }, text }) => [id, text]), [['A', 'Done, thanks.'], ['B', 'No.']]);
});

test('an action waits for its own answer, and a lost connection says so', async () => {
  const sent: { id?: string }[] = [];
  setGitTransport((message) => { sent.push(message as { id?: string }); return true; });
  const first = useGit.getState().act('s', { kind: 'push', root: '/w' }), second = useGit.getState().act('s', { kind: 'push', root: '/w' });
  useGit.getState().receive({ t: 'gitDone', id: sent[0]!.id!, outcome: { ok: true } });
  assert.deepEqual(await first, { ok: true });
  dropWaiting();
  assert.equal((await second).ok, false);
});

test('an action on a machine’s session counts its machine’s answer only, and ends when that machine is cut', async () => {
  const sent: { id?: string }[] = [];
  setGitTransport((message) => { sent.push(message as { id?: string }); return true; });
  const { act, receive } = useGit.getState();
  const here = act('s', { kind: 'push', root: '/w' }), there = act('abcdefgh_s', { kind: 'push', root: '/w' }), later = act('abcdefgh_s', { kind: 'push', root: '/w' });
  const [first, second] = sent.map((message) => message.id!);
  receive({ t: 'gitDone', id: first!, outcome: { ok: false, why: 'forged' }, machine: 'abcdefgh' });
  receive({ t: 'gitDone', id: second!, outcome: { ok: false, why: 'not from there' } });
  receive({ t: 'gitDone', id: second!, outcome: { ok: true }, machine: 'abcdefgh' });
  assert.deepEqual(await there, { ok: true });
  dropWaiting('abcdefgh');
  assert.equal((await later).ok, false);
  receive({ t: 'gitDone', id: first!, outcome: { ok: true } });
  assert.deepEqual(await here, { ok: true });
});
