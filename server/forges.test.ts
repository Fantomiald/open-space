// The forges: what their addresses and CLIs say (shapes taken from gh 2.105 and gt 2.0), and the watch of the pull
// requests, with a runner that plays the CLIs (no network).
import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import type { ForgeStatus, PullRequestLink, SessionInfo } from '../shared/protocol.ts';
import {
  checksOf, type CliResult, Forges, forgeFor, fromGh, fromGt, ghAccounts, gtAccounts, parsePullRequestLinks, parsePullRequestUrl, parseRemote,
  pullRequestNews, PullRequests, type PullRequestsDeps, type Runner,
} from './forges.ts';

describe('what the addresses say', () => {
  it('finds the repository of a git remote, whatever its form', () => {
    const cases: [string, ReturnType<typeof parseRemote>][] = [
      ['https://github.com/Acme/app.git', { host: 'github.com', repo: 'Acme/app' }],
      ['https://github.com/Acme/app', { host: 'github.com', repo: 'Acme/app' }],
      ['http://10.0.0.5:3000/team/app.git\n', { host: '10.0.0.5:3000', repo: 'team/app' }],
      ['https://git.example.com/gitea/team/app.git', { host: 'git.example.com', repo: 'team/app' }],
      // the port of SSH is not the forge's web one
      ['ssh://git@git.example.com:2222/team/app.git', { host: 'git.example.com', repo: 'team/app' }],
      ['git@github.com:Acme/my.app.git', { host: 'github.com', repo: 'Acme/my.app' }],
      ['git.example.com:team/app', { host: 'git.example.com', repo: 'team/app' }],
      ['C:/work/app', null],
      ['/srv/git/app.git', null],
      ['https://github.com/Acme', null],
      ['', null],
    ];
    for (const [remote, expected] of cases) assert.deepEqual(parseRemote(remote), expected, remote);
  });

  it('reads a pull request address of GitHub and of Gitea, under a sub-path too, and nothing else', () => {
    assert.deepEqual(parsePullRequestUrl('https://github.com/Acme/app/pull/12'), { host: 'github.com', repo: 'Acme/app', number: 12 });
    assert.deepEqual(parsePullRequestUrl('https://github.com/Acme/app/pull/12/files#diff'), { host: 'github.com', repo: 'Acme/app', number: 12 });
    assert.deepEqual(parsePullRequestUrl('http://10.0.0.5:3000/team/app/pulls/31'), { host: '10.0.0.5:3000', repo: 'team/app', number: 31 });
    assert.deepEqual(parsePullRequestUrl('https://git.example.com/gitea/team/app/pulls/7'), { host: 'git.example.com', repo: 'team/app', number: 7 });
    for (const wrong of ['https://github.com/Acme/app/issues/12', 'https://github.com/Acme/app/pull/new', 'https://github.com/pull/12', 'file:///Acme/app/pull/12', 'not a url']) {
      assert.equal(parsePullRequestUrl(wrong), null, wrong);
    }
  });

  it('takes github.com for GitHub, and another host for the Gitea one of whose accounts it is', () => {
    const statuses: ForgeStatus[] = [
      { forge: 'github', cli: 'gh', version: 'gh version 2.105.0', accounts: [{ host: 'github.com', user: 'octo' }] },
      { forge: 'gitea', cli: 'gt', version: 'gt version 2.0.0', accounts: [{ host: 'http://10.0.0.5:3000', user: 'me' }, { host: 'https://git.example.com', user: 'me' }] },
    ];
    assert.deepEqual(forgeFor('github.com', []), { forge: 'github', host: 'github.com' });
    assert.deepEqual(forgeFor('10.0.0.5:3000', statuses), { forge: 'gitea', host: 'http://10.0.0.5:3000' });
    assert.deepEqual(forgeFor('git.example.com', statuses), { forge: 'gitea', host: 'https://git.example.com' }, 'an SSH remote names the hostname alone');
    assert.equal(forgeFor('gitlab.com', statuses), null);
  });
});

describe('what the CLIs say', () => {
  it('takes the checks together: a failure first, then one still running, then all passed', () => {
    assert.equal(checksOf([]), 'none');
    assert.equal(checksOf(['SUCCESS', 'IN_PROGRESS', 'FAILURE']), 'failure');
    assert.equal(checksOf(['success', 'error']), 'failure');
    assert.equal(checksOf(['SUCCESS', 'QUEUED']), 'pending');
    assert.equal(checksOf(['success', 'pending']), 'pending');
    assert.equal(checksOf(['SUCCESS', 'SKIPPED', 'NEUTRAL']), 'success');
  });

  it('reads gh pr view: its state, its checks run or reported, and the review', () => {
    const merged = {
      isDraft: false, number: 65, reviewDecision: '', state: 'MERGED', title: 'feat: quiet runs', url: 'https://github.com/Acme/app/pull/65', latestReviews: [],
      statusCheckRollup: [{ __typename: 'CheckRun', conclusion: 'SUCCESS', name: 'check (ubuntu-latest)', status: 'COMPLETED' }],
    };
    assert.deepEqual(fromGh(merged), { number: 65, url: 'https://github.com/Acme/app/pull/65', title: 'feat: quiet runs', state: 'merged', checks: 'success', review: 'none', checkRuns: [{ name: 'check (ubuntu-latest)', state: 'success' }] });
    const draft = fromGh({ ...merged, state: 'OPEN', isDraft: true, statusCheckRollup: [...merged.statusCheckRollup, { __typename: 'CheckRun', conclusion: '', status: 'IN_PROGRESS' }] });
    assert.equal(draft?.state, 'draft');
    assert.equal(draft?.checks, 'pending', 'a check run not completed yet');
    assert.equal(fromGh({ ...merged, statusCheckRollup: [{ __typename: 'StatusContext', context: 'ci/legacy', state: 'FAILURE' }] })?.checks, 'failure');
    assert.equal(fromGh({ ...merged, state: 'CLOSED' })?.state, 'closed');
    assert.equal(fromGh({ ...merged, reviewDecision: 'CHANGES_REQUESTED' })?.review, 'changes_requested');
    assert.equal(fromGh({ ...merged, reviewDecision: 'REVIEW_REQUIRED', latestReviews: [{ author: { login: 'ana' }, state: 'COMMENTED' }] })?.review, 'commented');
    assert.equal(fromGh({ ...merged, latestReviews: [{ author: { login: 'ana' }, state: 'APPROVED' }] })?.review, 'approved', 'no review required: the reviews say it');
    assert.equal(fromGh({ title: 'no number' }), null);
  });

  it('reads gt pr view and gt pr checks, the latest review of each reviewer counting', () => {
    const view = { draft: false, merged: false, number: 31, review_decision: '', state: 'open', title: 'chore: release', url: 'http://10.0.0.5:3000/team/app/pulls/31', reviews: [] };
    assert.deepEqual(fromGt(view, [{ name: 'CI / tests (push)', state: 'success' }]), { number: 31, url: view.url, title: 'chore: release', state: 'open', checks: 'success', review: 'none', checkRuns: [{ name: 'CI / tests (push)', state: 'success' }] });
    assert.equal(fromGt({ ...view, merged: true, state: 'merged' }, [])?.state, 'merged');
    assert.equal(fromGt({ ...view, state: 'closed' }, [])?.state, 'closed');
    assert.equal(fromGt({ ...view, draft: true }, [])?.state, 'draft');
    assert.equal(fromGt(view, [])?.checks, 'none');
    assert.equal(fromGt(view, [{ name: 'a', state: 'success' }, { name: 'b', state: 'pending' }])?.checks, 'pending');
    assert.equal(fromGt({ ...view, review_decision: 'changes_requested' }, [])?.review, 'changes_requested');
    const reviews = [
      { author: 'henri', state: 'APPROVED', submitted_at: '2026-01-15T09:02:01Z', dismissed: false },
      { author: 'henri', state: 'REQUEST_CHANGES', submitted_at: '2026-01-13T01:55:46Z', dismissed: false },
      { author: 'zoe', state: 'REQUEST_CHANGES', submitted_at: '2026-01-16T00:00:00Z', dismissed: true },
    ];
    assert.equal(fromGt({ ...view, reviews }, [])?.review, 'approved', 'changes asked, then approved; a dismissed review does not count');
    assert.equal(fromGt({ ...view, reviews: [{ author: 'zoe', state: 'COMMENT', submitted_at: '2026-01-16T00:00:00Z' }] }, [])?.review, 'commented');
  });

  it('reads the accounts of gh auth status and of gt auth status', () => {
    assert.deepEqual(ghAccounts({ hosts: { 'github.com': [{ state: 'success', active: true, host: 'github.com', login: 'octo', token: 'keyring' }] } }), { accounts: [{ host: 'github.com', user: 'octo' }] });
    const broken = ghAccounts({ hosts: { 'github.com': [{ state: 'error', host: 'github.com', login: 'octo', error: 'token expired' }] } });
    assert.deepEqual(broken.accounts, []);
    assert.ok(broken.error?.includes('token expired'));
    assert.deepEqual(gtAccounts([{ active: true, host: 'http://10.0.0.5:3000', user: 'me' }, { active: true, host: 'https://git.example.com/', user: 'alice' }]), [
      { host: 'http://10.0.0.5:3000', user: 'me' }, { host: 'https://git.example.com', user: 'alice' },
    ]);
  });
});

describe('what is worth waking a session for', () => {
  const at = (state: PullRequestLink['state'], checks: PullRequestLink['checks'], review: PullRequestLink['review'] = 'none') => ({ state, checks, review });

  it('tells the checks once they finish, a new review, and a merge or a close alone', () => {
    const cases: [ReturnType<typeof at>, ReturnType<typeof at>, string[]][] = [
      [at('open', 'pending'), at('open', 'success'), ['checksPassed']],
      [at('open', 'none'), at('open', 'failure'), ['checksFailed']],
      [at('open', 'failure'), at('open', 'success'), ['checksPassed']],
      [at('open', 'success'), at('open', 'pending'), []],
      [at('open', 'success'), at('open', 'success'), []],
      [at('open', 'success'), at('open', 'success', 'approved'), ['approved']],
      [at('open', 'success', 'approved'), at('open', 'success', 'changes_requested'), ['changesRequested']],
      [at('open', 'success'), at('open', 'success', 'commented'), ['commented']],
      [at('open', 'success', 'approved'), at('open', 'success', 'none'), []],
      [at('draft', 'pending'), at('open', 'failure', 'commented'), ['checksFailed', 'commented']],
      [at('open', 'pending'), at('merged', 'success', 'approved'), ['merged']],
      [at('open', 'pending'), at('closed', 'pending'), ['closed']],
      [at('merged', 'success'), at('merged', 'success', 'approved'), []],
    ];
    for (const [before, after, expected] of cases) assert.deepEqual(pullRequestNews(before, after), expected, `${JSON.stringify(before)} -> ${JSON.stringify(after)}`);
  });
});

/** A runner playing gh, gt and git; what it does not know fails. */
function fakeRunner(answer: (command: string, args: readonly string[], cwd?: string) => Partial<CliResult> | undefined) {
  const calls: string[] = [];
  const run: Runner = async (command, args, cwd) => {
    calls.push(`${command} ${args.join(' ')}`);
    const found = answer(command, args, cwd);
    return found ? { code: 0, stdout: '', stderr: '', ...found } : { code: 1, stdout: '', stderr: `unknown: ${command} ${args.join(' ')}` };
  };
  return { run, calls };
}

const PR_URL = 'https://github.com/acme/app/pull/12';

/** github.com with one pull request (#12 of acme/app, its checks running), gt not installed, the session's folder on acme/app. */
function github() {
  const pr = {
    number: 12, title: 'Add login', url: PR_URL, state: 'OPEN', isDraft: false, reviewDecision: '', latestReviews: [] as unknown[],
    statusCheckRollup: [{ __typename: 'CheckRun', name: 'ci', status: 'IN_PROGRESS', conclusion: '' }],
  };
  const world = { pr, down: false };
  const runner = fakeRunner((command, args, cwd) => {
    if (command === 'gt') return { code: -1, missing: true };
    if (args[0] === '--version') return { stdout: 'gh version 2.105.0 (2026-11-17)\nhttps://github.com/cli/cli/releases/tag/v2.105.0\n' };
    if (command === 'gh' && args[0] === 'auth') return { stdout: JSON.stringify({ hosts: { 'github.com': [{ state: 'success', active: true, host: 'github.com', login: 'octo' }] } }) };
    if (command === 'git' && args.join(' ') === 'remote get-url origin') return cwd === '/work/app' ? { stdout: 'git@github.com:acme/app.git\n' } : { code: 2, stderr: 'error: No such remote' };
    if (command === 'gh' && args[0] === 'pr' && args[2] === '12' && args.some((arg) => arg.toLowerCase() === 'acme/app')) return world.down ? { code: 1, stderr: 'error connecting to api.github.com' } : { stdout: JSON.stringify(world.pr) };
    return undefined;
  });
  return { world, ...runner };
}

function harness(run: Runner, enabled: { github?: boolean; gitea?: boolean } = { github: true }, extra: Partial<PullRequestsDeps> = {}) {
  const clock = { now: 1_000 };
  const sessions = [{ id: 's1', name: 'Ada', cwd: '/work/app', state: 'wait' } as SessionInfo];
  const woken: string[] = [];
  const told: string[] = [];
  const forges = new Forges({ enabled: () => enabled, run });
  const pullRequests = new PullRequests({
    forges, sessions: () => sessions, now: () => clock.now, log: () => {},
    setLinks: (id, links) => { sessions.find((each) => each.id === id)!.pullRequests = links.length ? [...links] : undefined; },
    wake: (_id, text) => woken.push(text), notify: (_id, text) => told.push(text), ...extra,
  });
  return { clock, sessions, woken, told, forges, pullRequests, links: () => sessions[0]!.pullRequests ?? [] };
}

describe('the forges’ CLIs', () => {
  it('reads every version, but the accounts only of the forges that are on', async () => {
    const { run, calls } = github();
    const { forges } = harness(run, { github: false });
    const [gh, gt] = await forges.detect();
    assert.equal(gh?.version, '2.105.0 (2026-11-17)', 'without the name of the command');
    assert.deepEqual(gh?.accounts, []);
    assert.equal(gt?.version, undefined, 'not installed');
    assert.ok(!calls.some((call) => call.includes('auth')), 'a forge that is off is not asked who is signed in');
    const on = harness(run, { github: true });
    assert.deepEqual((await on.forges.detect())[0]?.accounts, [{ host: 'github.com', user: 'octo' }]);
  });

  it('reads a Gitea pull request whose checks still run, though gt exits 8 then', async () => {
    const host = 'http://10.0.0.5:3000';
    const { run } = fakeRunner((command, args) => {
      if (args[0] === '--version') return command === 'gt' ? { stdout: 'gt version 2.0.0 (2026-11-18)\n' } : { code: -1, missing: true };
      if (args[0] === 'auth') return { stdout: JSON.stringify([{ active: true, host, user: 'me' }]) };
      const where = args.includes('--host') && args[args.indexOf('--host') + 1] === host && args[args.indexOf('-R') + 1] === 'team/app' && args[2] === '31';
      if (!where) return undefined;
      if (args[1] === 'view') return { stdout: JSON.stringify({ draft: false, merged: false, number: 31, review_decision: 'review_required', state: 'open', title: 'Release', url: `${host}/team/app/pulls/31`, reviews: [] }) };
      if (args[1] === 'checks') return { code: 8, stdout: JSON.stringify([{ name: 'CI', state: 'pending' }]) };
      return undefined;
    });
    const { pullRequests, links } = harness(run, { gitea: true });
    await pullRequests.link('s1', { url: `${host}/team/app/pulls/31` }, true);
    assert.deepEqual(links().map(({ forge, host: where, repo, number, state, checks, review, watched }) => ({ forge, where, repo, number, state, checks, review, watched })), [
      { forge: 'gitea', where: host, repo: 'team/app', number: 31, state: 'open', checks: 'pending', review: 'none', watched: true },
    ]);
  });
});

describe('a session’s pull requests', () => {
  it('never calls a forge that is off, and links nothing', async () => {
    const { run, calls } = github();
    const { pullRequests, links } = harness(run, { github: false });
    await assert.rejects(pullRequests.link('s1', { url: PR_URL }, true));
    assert.ok(!calls.some((call) => call.startsWith('gh pr')));
    assert.deepEqual(links(), []);
  });

  it('links a pull request by its number in the folder’s origin, once whatever the address, watched unless asked not to', async () => {
    const { run } = github();
    const { pullRequests, links } = harness(run);
    const linked = await pullRequests.link('s1', { number: 12 }, true);
    assert.deepEqual({ forge: linked.forge, host: linked.host, repo: linked.repo, number: linked.number, url: linked.url, state: linked.state, checks: linked.checks, watched: linked.watched }, {
      forge: 'github', host: 'github.com', repo: 'acme/app', number: 12, url: PR_URL, state: 'open', checks: 'pending', watched: true,
    });
    await pullRequests.link('s1', { url: 'https://github.com/Acme/App/pull/12/files' }, false);
    assert.equal(links().length, 1, 'the same pull request');
    assert.equal(links()[0]?.watched, false);
  });

  it('links a merged pull request without watching it', async () => {
    const { run, world } = github();
    world.pr = { ...world.pr, state: 'MERGED' };
    const { pullRequests } = harness(run);
    assert.equal((await pullRequests.link('s1', { url: PR_URL }, true)).watched, false);
  });

  it('does not wake its session for checks that pass nor a merge, tells the user once merged, then stops reading it', async () => {
    const { run, world, calls } = github();
    const { pullRequests, woken, told, links, clock } = harness(run);
    await pullRequests.link('s1', { url: PR_URL }, true);
    await pullRequests.poll();
    assert.equal(woken.length, 0, 'nothing new');

    world.pr = { ...world.pr, statusCheckRollup: [{ __typename: 'CheckRun', name: 'ci', status: 'COMPLETED', conclusion: 'SUCCESS' }] };
    clock.now += 60_000;
    await pullRequests.poll();
    assert.equal(woken.length, 0, 'checks that pass cost no turn');
    assert.equal(told.length, 0, 'checks that pass are no news for the user');
    assert.equal(links()[0]?.checks, 'success');
    assert.equal(links()[0]?.checkedAt, clock.now);

    world.pr = { ...world.pr, state: 'MERGED' };
    await pullRequests.poll();
    assert.equal(woken.length, 0, 'nor a merge');
    assert.equal(told.length, 1);
    assert.equal(links()[0]?.state, 'merged');
    assert.equal(links()[0]?.watched, false);
    const reads = calls.length;
    await pullRequests.poll();
    assert.equal(calls.length, reads, 'a merged pull request is not read again');
  });

  it('wakes its session again for checks failing on a new head commit, and for changes asked again in a new review', async () => {
    const { run, world } = github();
    const { pullRequests, woken, links } = harness(run);
    const failing = [{ __typename: 'CheckRun', name: 'ci', status: 'COMPLETED', conclusion: 'FAILURE' }];
    world.pr = { ...world.pr, headRefOid: 'aaa111', statusCheckRollup: failing } as typeof world.pr;
    await pullRequests.link('s1', { url: PR_URL }, true);
    world.pr = { ...world.pr, headRefOid: 'aaa111' } as typeof world.pr;
    await pullRequests.poll();
    assert.equal(woken.length, 0, 'the same failure is no news');
    world.pr = { ...world.pr, headRefOid: 'bbb222' } as typeof world.pr;
    await pullRequests.poll();
    assert.equal(woken.length, 1, 'the fix pushed failed too');
    assert.equal(links()[0]?.headSha, 'bbb222');
    const asked = (at: string) => ({ author: { login: 'ana' }, state: 'CHANGES_REQUESTED', submittedAt: at });
    world.pr = { ...world.pr, reviewDecision: 'CHANGES_REQUESTED', latestReviews: [asked('2026-12-01T10:00:00Z')] };
    await pullRequests.poll();
    assert.equal(woken.length, 2);
    await pullRequests.poll();
    assert.equal(woken.length, 2, 'the same review is no news');
    world.pr = { ...world.pr, latestReviews: [asked('2026-12-01T12:00:00Z')] };
    await pullRequests.poll();
    assert.equal(woken.length, 3, 'changes asked again after the fix');
    assert.deepEqual(parsePullRequestLinks(links())?.map((link) => [link.headSha, link.changesAt]), [['bbb222', '2026-12-01T12:00:00Z']], 'kept in sessions.json');
  });

  it('keeps the last state when the forge cannot be read, and tries again later and later', async () => {
    const { run, world, calls } = github();
    const { pullRequests, woken, links, clock } = harness(run);
    await pullRequests.link('s1', { url: PR_URL }, true);
    world.down = true;
    await pullRequests.poll();
    assert.equal(links()[0]?.checks, 'pending');
    const reads = calls.length;
    clock.now += 60_000;
    await pullRequests.poll();
    assert.equal(calls.length, reads, 'waits longer than a tick after a failure');
    world.down = false;
    world.pr = { ...world.pr, statusCheckRollup: [{ __typename: 'CheckRun', name: 'ci', status: 'COMPLETED', conclusion: 'FAILURE' }] };
    clock.now += 2 * 60_000;
    await pullRequests.poll();
    assert.equal(links()[0]?.checks, 'failure');
    assert.equal(woken.length, 1);
  });

  it('does not poll a watched pull request whose forge was turned off', async () => {
    const { run, calls } = github();
    const enabled = { github: true };
    const { pullRequests } = harness(run, enabled);
    await pullRequests.link('s1', { url: PR_URL }, true);
    enabled.github = false;
    const reads = calls.length;
    await pullRequests.poll();
    assert.equal(calls.length, reads);
  });

  it('reads neither the pull requests no longer watched nor those of a closed session', async () => {
    const { run, calls } = github();
    const { pullRequests, sessions } = harness(run);
    await pullRequests.link('s1', { url: PR_URL }, true);
    sessions[0]!.state = 'closed';
    const reads = calls.length;
    await pullRequests.poll();
    sessions[0]!.state = 'wait';
    assert.ok(pullRequests.setWatched('s1', 'https://github.com/acme/app/pull/12', false));
    await pullRequests.poll();
    assert.equal(calls.length, reads);
    assert.equal(pullRequests.setWatched('s1', 'https://github.com/acme/app/pull/99', true), null, 'not linked');
    pullRequests.setWatched('s1', PR_URL, false, true);
    assert.equal(sessions[0]!.pullRequests, undefined, 'unlinked');
  });
});

describe('the pull requests of a saved session', () => {
  it('keeps the valid ones and drops the others', () => {
    const valid: PullRequestLink = {
      forge: 'gitea', host: 'http://10.0.0.5:3000', repo: 'team/app', number: 31, url: 'http://10.0.0.5:3000/team/app/pulls/31',
      title: 'Release', state: 'open', checks: 'pending', review: 'none', watched: true, checkedAt: 5,
    };
    assert.deepEqual(parsePullRequestLinks([valid, { ...valid, forge: 'gitlab' }, { ...valid, number: -1 }, { ...valid, url: 'javascript:alert(1)' }, { ...valid, state: 'reopened' }, 'nope']), [valid]);
    assert.equal(parsePullRequestLinks(undefined), undefined);
    assert.equal(parsePullRequestLinks([{ ...valid, repo: '../etc' }]), undefined);
  });
});

describe('the diff of a pull request, for its pre-review', () => {
  const HEAD = 'a'.repeat(40);
  const link = { forge: 'github' as const, host: 'github.com', repo: 'acme/app', number: 12, base: 'main', headSha: HEAD };
  const git = (world: { remoteRef: boolean; head?: string; fetchWorks?: boolean; remotes?: string }) => fakeRunner((command, args) => {
    if (args[0] === '--version') return command === 'gh' ? { stdout: 'gh version 2.105.0\n' } : { code: -1, missing: true };
    if (command === 'gh' && args[0] === 'auth') return { stdout: JSON.stringify({ hosts: { 'github.com': [{ state: 'success', host: 'github.com', login: 'octo' }] } }) };
    const line = `${command} ${args.join(' ')}`;
    if (line === 'git remote -v') return { stdout: world.remotes ?? 'origin\tgit@github.com:acme/app.git (fetch)\n' };
    if (line === 'git rev-parse HEAD') return { stdout: `${world.head ?? HEAD}\n` };
    if (line === 'git rev-parse --verify --quiet refs/remotes/origin/main') return world.remoteRef ? { stdout: 'b'.repeat(40) } : { code: 1 };
    if (line === 'git fetch --no-tags origin refs/heads/main:refs/remotes/origin/main') { if (world.fetchWorks) world.remoteRef = true; return world.fetchWorks ? {} : { code: 128 }; }
    if (line === 'git merge-base refs/remotes/origin/main HEAD') return { stdout: `${'c'.repeat(40)}\n` };
    if (line === `git diff --no-color --no-ext-diff ${'c'.repeat(40)}..HEAD`) return { stdout: 'diff --git a/x b/x\n+local\n' };
    if (line === 'gh pr diff 12 -R acme/app --color never') return { stdout: 'diff --git a/x b/x\n+remote\n' };
    return undefined;
  });

  it('is git\'s, from the merge base with origin/<base> to HEAD, without any fetch when the base is there', async () => {
    const { run, calls } = git({ remoteRef: true });
    const { forges } = harness(run);
    await forges.detect();
    assert.equal(await forges.pullRequestDiff('/work/app', link), 'diff --git a/x b/x\n+local\n');
    assert.ok(!calls.some((call) => call.startsWith('git fetch') || call.startsWith('gh pr')), calls.join('\n'));
  });

  it('fetches the base only when it is missing', async () => {
    const { run, calls } = git({ remoteRef: false, fetchWorks: true });
    const { forges } = harness(run);
    await forges.detect();
    assert.equal(await forges.pullRequestDiff('/work/app', link), 'diff --git a/x b/x\n+local\n');
    assert.equal(calls.filter((call) => call.startsWith('git fetch')).length, 1);
  });

  it('asks gh when HEAD is not the pull request\'s head, the base cannot be had, or its name is not a branch\'s', async () => {
    for (const [world, asked] of [[{ remoteRef: true, head: 'd'.repeat(40) }, link], [{ remoteRef: false, fetchWorks: false }, link], [{ remoteRef: true }, { ...link, base: '--upload-pack=evil' }]] as const) {
      const { run, calls } = git({ ...world });
      const { forges } = harness(run);
      await forges.detect();
      assert.equal(await forges.pullRequestDiff('/work/app', asked), 'diff --git a/x b/x\n+remote\n');
      assert.ok(!calls.some((call) => call.includes('--upload-pack')), calls.join('\n'));
    }
  });

  it('takes the base of the pull request’s repository, never the one of the fork the folder was cloned from', async () => {
    const { run } = git({ remoteRef: true, remotes: 'origin\thttps://github.com/octo/app.git (fetch)\n' });
    const { forges } = harness(run);
    await forges.detect();
    assert.equal(await forges.pullRequestDiff('/work/app', link), 'diff --git a/x b/x\n+remote\n', 'no remote is acme/app: gh says it');
    const listed = fakeRunner(() => ({ stdout: 'origin\thttps://github.com/octo/app.git (fetch)\nupstream\tgit@work:Acme/App.git (fetch)\nupstream\tgit@work:Acme/App.git (push)\n' }));
    assert.equal(await harness(listed.run).forges.remoteOf('/work/app', link), 'upstream', 'by an alias of the SSH config too');
    assert.equal(await harness(fakeRunner(() => ({ stdout: 'origin\thttps://git.example.com/acme/app.git (fetch)\n' })).run).forges.remoteOf('/work/app', link), null, 'another host');
  });

  it('is null when GitHub is off and git cannot compute it', async () => {
    const { run, calls } = git({ remoteRef: true, head: 'd'.repeat(40) });
    const { forges } = harness(run, { github: false });
    assert.equal(await forges.pullRequestDiff('/work/app', link), null);
    assert.ok(!calls.some((call) => call.startsWith('gh pr')));
  });

  it('tells the pre-review at each link, and keeps what it came to when the pull request is linked again', async () => {
    const { run } = github();
    const linked: number[] = [];
    const { pullRequests, links } = harness(run, { github: true }, { onLinked: (_id, each) => linked.push(each.number) });
    await pullRequests.link('s1', { url: PR_URL }, true);
    pullRequests.setPreReview('s1', PR_URL, { id: 'r1', head: '', status: 'done', risk: 'high', points: 2 });
    await pullRequests.link('s1', { url: PR_URL }, true);
    assert.deepEqual(linked, [12, 12]);
    assert.deepEqual(links()[0]?.preReview, { id: 'r1', head: '', status: 'done', risk: 'high', points: 2 });
    assert.deepEqual(parsePullRequestLinks(JSON.parse(JSON.stringify(links())))?.[0]?.preReview, { id: 'r1', head: '', status: 'done', risk: 'high', points: 2 });
  });
});
