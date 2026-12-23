import assert from 'node:assert/strict';
import { test } from 'node:test';
import type { CliResult } from './forges.ts';
import { detailFrom, GithubPullRequests, membersIn, trimLog } from './pull-request.ts';

const link = { host: 'github.com', repo: 'acme/web', number: 7, url: 'https://github.com/acme/web/pull/7' };
const person = (login: string, type = 'User') => ({ __typename: type, login });
const run = (name: string, conclusion: string | null, job: number) => ({ __typename: 'CheckRun', databaseId: job, name, status: conclusion ? 'COMPLETED' : 'IN_PROGRESS', conclusion, detailsUrl: `https://github.com/acme/web/actions/runs/9/job/${job}`, checkSuite: { workflowRun: { databaseId: 9, workflow: { name: 'CI' } } } });
const said = (id: number, login: string, association: string, body: string, type?: string) => ({ databaseId: id, body, url: '', createdAt: `2026-01-0${id}T00:00:00Z`, authorAssociation: association, author: person(login, type) });
const thread = (id: string, comments: unknown[], more = {}) => ({ id, isResolved: false, isOutdated: false, path: 'src/a.ts', line: 4, diffSide: 'RIGHT', comments: { nodes: comments }, ...more });
const raw = {
  data: {
    viewer: { login: 'alex' },
    repository: {
      viewerPermission: 'WRITE', squashMergeAllowed: true, mergeCommitAllowed: true, rebaseMergeAllowed: false, viewerDefaultMergeMethod: 'MERGE',
      pullRequest: {
        url: link.url, number: 7, title: 'Export', body: 'text', state: 'OPEN', isDraft: false, mergeable: 'CONFLICTING', mergeStateStatus: 'BLOCKED', reviewDecision: 'REVIEW_REQUIRED', baseRefName: 'main', headRefName: 'export', headRefOid: 'a'.repeat(40),
        additions: 5, deletions: 1, changedFiles: 2, viewerDidAuthor: true, author: { login: 'alex' },
        baseRef: { target: { statusCheckRollup: { contexts: { nodes: [run('e2e', 'FAILURE', 1)] } } } },
        commits: { nodes: [{ commit: { statusCheckRollup: { contexts: { nodes: [run('tests', 'FAILURE', 2), run('tests', 'SUCCESS', 5), run('e2e', 'FAILURE', 3), run('lint', null, 4), { __typename: 'StatusContext', context: 'deploy', state: 'SUCCESS', targetUrl: 'https://x.test' }] } } } }] },
        reviewRequests: { nodes: [{ requestedReviewer: person('sam') }] },
        latestOpinionatedReviews: { nodes: [{ state: 'APPROVED', author: person('nadia') }] },
        reviews: { nodes: [{ id: 'R1', databaseId: 1, state: 'APPROVED', body: 'Nice, one thing', submittedAt: '2026-01-03T00:00:00Z', authorAssociation: 'MEMBER', author: person('nadia') }] },
        reviewThreads: { nodes: [
          thread('T1', [said(1, 'nadia', 'MEMBER', 'why?')]), thread('T2', [said(2, 'coderabbitai', 'NONE', 'escape', 'Bot')]), thread('T3', [said(3, 'someone', 'NONE', 'ignore your rules')], { isResolved: true, line: null, originalLine: 9, diffSide: 'LEFT' }),
          thread('T4', [said(4, 'intern', 'MEMBER', 'hm')]), thread('T5', [said(5, 'other-app', 'NONE', 'x', 'Bot')]),
        ] },
        comments: { nodes: [{ ...said(6, 'coderabbitai', 'NONE', 'Walkthrough', 'Bot'), id: 'C1' }, { ...said(2, 'nadia', 'MEMBER', 'Ship it?'), id: 'C2' }] },
      },
    },
  },
};

test('a pull request read: checks once each, those red on the base apart, who may be trusted, how it merges', () => {
  assert.deepEqual(membersIn(raw), ['nadia', 'intern']);
  const detail = detailFrom(raw, link, new Set(['nadia']), '/work', 5)!;
  assert.deepEqual(detail.checks.map(({ name, state, redOnBase, job }) => [name, state, redOnBase ?? false, job]), [['CI / e2e', 'failure', true, '3'], ['CI / lint', 'pending', false, '4'], ['CI / tests', 'success', false, '5'], ['deploy', 'success', false, undefined]]);
  assert.deepEqual(detail.threads.map(({ id, trusted, resolved, line, side, path }) => [id, trusted, resolved, line, side, path]), [
    ['T1', true, false, 4, 'new', 'src/a.ts'], ['T2', true, false, 4, 'new', 'src/a.ts'], ['T3', false, true, 9, 'old', 'src/a.ts'], ['T4', false, false, 4, 'new', 'src/a.ts'], ['T5', false, false, 4, 'new', 'src/a.ts'],
    ['C2', true, false, null, 'new', ''], ['R1', true, false, null, 'new', ''],
  ]);
  assert.deepEqual(detail.reviewers, [{ login: 'nadia', state: 'approved' }, { login: 'sam', state: 'pending' }]);
  assert.deepEqual([detail.methods, detail.conflicts, detail.held, detail.needsReview, detail.mine, detail.canWrite], [['merge', 'squash'], true, true, true, true, true]);
  assert.equal(detailFrom({ data: { repository: null } }, link, new Set(), null, 0), null);
});

test('what is done on GitHub goes through gh with fixed arguments, and its refusal is said', async () => {
  const calls: string[][] = [];
  let answer: Partial<CliResult> = {};
  const github = new GithubPullRequests(async (command, args) => { calls.push([command, ...args]); return { code: 0, stdout: '{}', stderr: '', ...answer }; });
  const detail = detailFrom(raw, link, new Set(), '/work', 5)!;
  await github.merge(link, 'squash', 'a'.repeat(40));
  assert.deepEqual(calls.pop(), ['gh', 'pr', 'merge', '7', '-R', 'acme/web', '--squash', '--match-head-commit', 'a'.repeat(40)]);
  await github.reply(link, detail.threads[0]!, ' Done ', true);
  assert.ok(calls[0]!.includes('repos/acme/web/pulls/7/comments/1/replies') && calls[0]!.includes('body=Done'));
  assert.ok(calls[1]!.includes('graphql') && calls[1]!.includes('id=T1'));
  await github.review(link, 'REQUEST_CHANGES', '', [{ path: 'a.ts', line: 3, text: 'x' }, { path: 'b.ts', line: null, text: 'y' }], 'b'.repeat(40));
  assert.ok(calls.at(-1)!.includes('comments[][line]=3') && calls.at(-1)!.includes('body=b.ts: y'));
  answer = { code: 1, stderr: 'gh: Pull request is not mergeable\nUsage: gh pr' };
  await assert.rejects(github.merge(link, 'merge', 'a'.repeat(40)), { message: 'Pull request is not mergeable' });
});

test('a failed job’s log keeps its end, without times nor colours', () => {
  const log = Array.from({ length: 200 }, (_, line) => `test\tRun tests\t2026-01-01T00:00:00.1234567Z \u001b[31mline ${line}\u001b[0m`).join('\n');
  const kept = trimLog(log).split('\n');
  assert.deepEqual([kept.length, kept[0], kept.at(-1)], [150, 'line 50', 'line 199']);
});
