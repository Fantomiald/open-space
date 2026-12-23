// One GitHub pull request in detail, for the Git panel: its checks (and which of them already fail on the base), its
// comments, its reviewers, how it may be merged; and what the user does to it from there. Only through gh, only for a
// forge the user turned on (server/forges.ts), under the account gh is signed in as.
import type { CheckState, GitFile, MergeMethod, PrCheck, PrComment, PrDetail, PrReviewer, PrThread, ReviewPoint } from '../shared/git.ts';
import { MERGE_METHODS } from '../shared/git.ts';
import type { PullRequestLink } from '../shared/protocol.ts';
import { PATCH_LIMIT } from './changes.ts';
import type { CliResult, Runner } from './forges.ts';
import { st } from './i18n/index.ts';
import { asArray, asJson, asNumber, asString, isJson, type Json } from './json.ts';

const BODY_LIMIT = 6_000;
const LOG_LINES = 150;
const LOG_CHARS = 8_000;
const FILE_PAGES = 3;

/** Review apps whose comments count as a reviewer's: their words come from their own reading of the code. */
export const REVIEW_BOTS: ReadonlySet<string> = new Set([
  'coderabbitai', 'copilot-pull-request-reviewer', 'copilot', 'cursor', 'greptile-apps', 'sourcery-ai', 'claude', 'chatgpt-codex-connector', 'gemini-code-assist', 'sonarqubecloud', 'codacy-production', 'github-advanced-security', 'graphite-app', 'ellipsis-dev', 'qodo-merge-pro',
]);
const TRUSTED: ReadonlySet<string> = new Set(['OWNER', 'COLLABORATOR']);

const CHECKS = `statusCheckRollup { contexts(first: 100) { nodes {
  __typename
  ... on CheckRun { databaseId name status conclusion detailsUrl checkSuite { workflowRun { databaseId workflow { name } } } }
  ... on StatusContext { context state targetUrl }
} } }`;

export const DETAIL_QUERY = `query($owner: String!, $name: String!, $number: Int!) {
  viewer { login }
  repository(owner: $owner, name: $name) {
    viewerPermission squashMergeAllowed mergeCommitAllowed rebaseMergeAllowed viewerDefaultMergeMethod
    pullRequest(number: $number) {
      url number title body state isDraft mergeable mergeStateStatus reviewDecision baseRefName headRefName headRefOid isCrossRepository
      additions deletions changedFiles viewerDidAuthor author { login }
      baseRef { target { ... on Commit { ${CHECKS} } } }
      commits(last: 1) { nodes { commit { ${CHECKS} } } }
      reviewRequests(first: 20) { nodes { requestedReviewer { __typename ... on User { login } ... on Team { name } ... on Mannequin { login } } } }
      latestOpinionatedReviews(first: 30) { nodes { state author { login } } }
      reviews(last: 40) { nodes { id databaseId state body url submittedAt authorAssociation author { __typename login } } }
      reviewThreads(first: 100) { nodes { id isResolved isOutdated path line originalLine diffSide comments(first: 30) { nodes { databaseId body url createdAt authorAssociation author { __typename login } } } } }
      comments(last: 40) { nodes { id databaseId body url createdAt authorAssociation author { __typename login } } }
    }
  }
}`;

const nodes = (value: unknown): Json[] => asArray(asJson(value).nodes).filter(isJson);
const at = (value: unknown) => Date.parse(asString(value)) || 0;

const RUN_STATES: Record<string, CheckState> = { success: 'success', neutral: 'skipped', skipped: 'skipped', stale: 'skipped' };
function checkOf(raw: Json): PrCheck | null {
  if (raw.__typename === 'StatusContext') {
    const name = asString(raw.context), state = asString(raw.state).toLowerCase(), url = asString(raw.targetUrl);
    return name ? { name, state: state === 'success' ? 'success' : state === 'failure' || state === 'error' ? 'failure' : 'pending', ...(url ? { url } : {}) } : null;
  }
  const suite = asJson(asJson(raw.checkSuite).workflowRun), workflow = asString(asJson(suite.workflow).name), own = asString(raw.name);
  if (!own) return null;
  const state: CheckState = asString(raw.status).toUpperCase() !== 'COMPLETED' ? 'pending' : RUN_STATES[asString(raw.conclusion).toLowerCase()] ?? 'failure';
  const url = asString(raw.detailsUrl), run = asNumber(suite.databaseId), job = asNumber(raw.databaseId);
  return { name: workflow && workflow !== own ? `${workflow} / ${own}` : own, state, ...(url ? { url } : {}), ...(run ? { run: String(run), ...(job ? { job: String(job) } : {}) } : {}) };
}

/** The checks of a commit, each name once: one run again keeps its latest run (the last given). */
function checksFrom(commit: unknown): PrCheck[] {
  const found = new Map<string, PrCheck>();
  for (const raw of nodes(asJson(asJson(commit).statusCheckRollup).contexts)) {
    const check = checkOf(raw);
    if (!check) continue;
    const before = found.get(check.name);
    if (!before || Number(check.job ?? 0) >= Number(before.job ?? 0)) found.set(check.name, check);
  }
  const order: Record<CheckState, number> = { failure: 0, pending: 1, success: 2, skipped: 3 };
  return [...found.values()].sort((a, b) => order[a.state] - order[b.state] || a.name.localeCompare(b.name));
}

const authorOf = (raw: Json) => asString(asJson(raw.author).login) || 'ghost';
const isBot = (raw: Json) => asJson(raw.author).__typename === 'Bot';
const commentOf = (raw: Json, time: unknown): PrComment => ({ id: asNumber(raw.databaseId), author: authorOf(raw), ...(isBot(raw) ? { bot: true as const } : {}), body: asString(raw.body).trim().slice(0, BODY_LIMIT), at: at(time) });

/** The organisation's members among the authors: MEMBER says nothing of their rights here, read apart. */
export function membersIn(raw: unknown): string[] {
  const pr = asJson(asJson(asJson(asJson(raw).data).repository).pullRequest);
  const all = [...nodes(pr.reviews), ...nodes(pr.comments), ...nodes(pr.reviewThreads).flatMap((thread) => nodes(thread.comments))];
  return [...new Set(all.filter((each) => asString(each.authorAssociation) === 'MEMBER').map(authorOf))].filter((login) => /^[A-Za-z\d][\w-]*$/.test(login)).slice(0, 15);
}

/** What GitHub says of a pull request (DETAIL_QUERY), as the panel reads it; null when it is not one. `writers`: the members who may write here. */
export function detailFrom(raw: unknown, link: Pick<PullRequestLink, 'host' | 'repo' | 'url'>, writers: ReadonlySet<string>, root: string | null, now: number): PrDetail | null {
  const data = asJson(asJson(raw).data), repository = asJson(data.repository), pr = asJson(repository.pullRequest);
  const number = asNumber(pr.number);
  if (!number) return null;
  const viewer = asString(asJson(data.viewer).login), author = authorOf(pr);
  const trusts = (each: Json) => (isBot(each) ? REVIEW_BOTS.has(authorOf(each).toLowerCase()) : TRUSTED.has(asString(each.authorAssociation)) || authorOf(each) === viewer || writers.has(authorOf(each)));
  const red = new Set(checksFrom(asJson(pr.baseRef).target).filter((check) => check.state === 'failure').map((check) => check.name));
  const checks = checksFrom(nodes(pr.commits)[0]?.commit).map((check) => (check.state === 'failure' && red.has(check.name) ? { ...check, redOnBase: true as const } : check));
  const inline = nodes(pr.reviewThreads).flatMap((thread): PrThread[] => {
    const said = nodes(thread.comments);
    if (!said.length) return [];
    const line = typeof thread.line === 'number' ? thread.line : typeof thread.originalLine === 'number' ? thread.originalLine : null;
    return [{
      id: asString(thread.id), path: asString(thread.path), line, side: thread.diffSide === 'LEFT' ? 'old' : 'new', resolved: thread.isResolved === true, ...(thread.isOutdated === true ? { outdated: true as const } : {}),
      trusted: said.every((each) => trusts(each)), url: asString(said[0]!.url), comments: said.map((each) => commentOf(each, each.createdAt)),
    }];
  });
  // a person's words on the whole pull request; an app's are its report, read on GitHub
  const general = [...nodes(pr.reviews).map((each) => ({ each, time: each.submittedAt })), ...nodes(pr.comments).map((each) => ({ each, time: each.createdAt }))]
    .filter(({ each }) => !isBot(each) && asString(each.body).trim())
    .sort((a, b) => at(a.time) - at(b.time));
  const lastOwn = Math.max(0, ...general.filter(({ each }) => authorOf(each) === author).map(({ time }) => at(time)));
  const remarks = general.filter(({ each }) => authorOf(each) !== author).map(({ each, time }): PrThread => ({
    // the author wrote after it: answered, as far as a page without threads can tell
    id: asString(each.id), path: '', line: null, side: 'new', resolved: at(time) < lastOwn, trusted: trusts(each), url: asString(each.url), comments: [commentOf(each, time)],
  }));
  const reviewers = new Map<string, PrReviewer>();
  for (const review of nodes(pr.latestOpinionatedReviews)) {
    const state = asString(review.state).toLowerCase();
    if (authorOf(review) !== author && (state === 'approved' || state === 'changes_requested')) reviewers.set(authorOf(review), { login: authorOf(review), state });
  }
  for (const review of nodes(pr.reviews)) if (!isBot(review) && authorOf(review) !== author && !reviewers.has(authorOf(review))) reviewers.set(authorOf(review), { login: authorOf(review), state: 'commented' });
  for (const request of nodes(pr.reviewRequests)) {
    const who = asJson(request.requestedReviewer), login = asString(who.login) || asString(who.name);
    if (login) reviewers.set(login, { login, state: 'pending' });
  }
  const allowed: Record<MergeMethod, boolean> = { squash: repository.squashMergeAllowed === true, merge: repository.mergeCommitAllowed === true, rebase: repository.rebaseMergeAllowed === true };
  const preferred = asString(repository.viewerDefaultMergeMethod).toLowerCase();
  const permission = asString(repository.viewerPermission), state = asString(pr.state).toUpperCase(), decision = asString(pr.reviewDecision), mergeState = asString(pr.mergeStateStatus);
  return {
    url: link.url, number, host: link.host, repo: link.repo, title: asString(pr.title), body: asString(pr.body).slice(0, 20_000),
    state: state === 'MERGED' ? 'merged' : state === 'CLOSED' ? 'closed' : pr.isDraft === true ? 'draft' : 'open',
    author, viewer, mine: pr.viewerDidAuthor === true || root !== null, canWrite: ['ADMIN', 'MAINTAIN', 'WRITE'].includes(permission),
    base: asString(pr.baseRefName), head: asString(pr.headRefName), headSha: asString(pr.headRefOid),
    conflicts: pr.mergeable === 'CONFLICTING', computing: pr.mergeable === 'UNKNOWN' && state === 'OPEN', held: mergeState === 'BLOCKED', needsReview: decision === 'REVIEW_REQUIRED' || decision === 'CHANGES_REQUESTED',
    checks, threads: [...inline, ...remarks], reviewers: [...reviewers.values()],
    methods: MERGE_METHODS.filter((method) => allowed[method]).sort((a, b) => Number(b === preferred) - Number(a === preferred)),
    added: asNumber(pr.additions), removed: asNumber(pr.deletions), files: asNumber(pr.changedFiles), root, readAt: now,
  };
}

const parsed = (text: string): unknown => { try { return JSON.parse(text); } catch { return undefined; } };
const COLOURS = new RegExp(`${String.fromCharCode(27)}\\[[\\d;]*m`, 'g');

/** The end of a failed job's log, without its colours nor the runner's times. */
export function trimLog(text: string): string {
  const kept = text.replace(COLOURS, '').split('\n').map((line) => line.replace(/^[^\t]*\t[^\t]*\t/, '').replace(/^\uFEFF?\d{4}-\d\d-\d\dT[\d:.]+Z ?/, '')).slice(-LOG_LINES).join('\n');
  return kept.length > LOG_CHARS ? kept.slice(-LOG_CHARS) : kept;
}

type Target = Pick<PullRequestLink, 'host' | 'repo' | 'number' | 'url'>;

/** What the panel asks of GitHub about one pull request, each through gh. */
export class GithubPullRequests {
  private readonly run: Runner;
  private readonly writers = new Map<string, { writes: boolean; at: number }>();
  private readonly now: () => number;

  constructor(run: Runner, now: () => number = Date.now) { this.run = run; this.now = now; }

  private async gh(args: readonly string[]): Promise<CliResult> {
    const result = await this.run('gh', args);
    if (result.missing) throw new Error(st.forges.missing('gh'));
    if (result.code !== 0) throw new Error(ghWords(result));
    return result;
  }
  private host(link: Target) { return link.host === 'github.com' ? [] : ['--hostname', link.host]; }
  private repo(link: Target) { return link.host === 'github.com' ? link.repo : `${link.host}/${link.repo}`; }
  private api(link: Target, args: readonly string[]) { return this.gh(['api', ...this.host(link), ...args]); }
  private graphql(link: Target, query: string, fields: Record<string, string | number>) {
    return this.api(link, ['graphql', '-f', `query=${query}`, ...Object.entries(fields).flatMap(([name, value]) => [typeof value === 'number' ? '-F' : '-f', `${name}=${value}`])]);
  }

  async detail(link: Target, root: string | null): Promise<PrDetail> {
    const [owner = '', name = ''] = link.repo.split('/');
    const raw = parsed((await this.graphql(link, DETAIL_QUERY, { owner, name, number: link.number })).stdout);
    const members = membersIn(raw);
    await Promise.all(members.map((login) => this.mayWrite(link, login)));
    const detail = detailFrom(raw, link, new Set(members.filter((login) => this.writers.get(`${link.host}/${link.repo}/${login}`)?.writes)), root, this.now());
    if (!detail) throw new Error(st.forges.unreadable('gh'));
    return detail;
  }

  private async mayWrite(link: Target, login: string) {
    const key = `${link.host}/${link.repo}/${login}`, known = this.writers.get(key);
    if (known && this.now() - known.at < 3_600_000) return;
    const answer = await this.run('gh', ['api', ...this.host(link), `repos/${link.repo}/collaborators/${login}/permission`]);
    const said = asJson(parsed(answer.stdout));
    this.writers.set(key, { at: this.now(), writes: answer.code === 0 && ['write', 'maintain', 'admin'].some((level) => level === said.permission || level === said.role_name) });
  }

  /** The pull request's files as GitHub holds them, for one whose branch is not in the session's folder. */
  async files(link: Target): Promise<GitFile[]> {
    const found: GitFile[] = [];
    for (let page = 1; page <= FILE_PAGES; page++) {
      const rows = asArray(parsed((await this.api(link, [`repos/${link.repo}/pulls/${link.number}/files?per_page=100&page=${page}`])).stdout)).filter(isJson);
      for (const row of rows) {
        const patch = asString(row.patch), long = patch.length > PATCH_LIMIT;
        found.push({ path: asString(row.filename), status: row.status === 'added' ? 'added' : row.status === 'removed' ? 'deleted' : 'modified', added: asNumber(row.additions), removed: asNumber(row.deletions), patch: long ? patch.slice(0, patch.lastIndexOf('\n', PATCH_LIMIT) + 1) : patch, mine: true, ...(long ? { truncated: true as const } : {}), ...(!patch && asNumber(row.changes) === 0 ? { binary: true as const } : {}) });
      }
      if (rows.length < 100) break;
    }
    return found;
  }

  /** The end of a failed check's log, or where to read it. */
  async log(link: Target, check: PrCheck): Promise<string> {
    if (!check.job) return check.url ? st.git.logElsewhere(check.url) : '';
    const result = await this.run('gh', ['run', 'view', '--job', check.job, '-R', this.repo(link), '--log-failed']);
    return result.code === 0 && result.stdout.trim() ? trimLog(result.stdout) : check.url ? st.git.logElsewhere(check.url) : '';
  }

  async rerun(link: Target, check: PrCheck) {
    if (!check.run) throw new Error(st.git.cannotRerun);
    await this.gh(['run', 'rerun', ...(check.job ? ['--job', check.job] : [check.run, '--failed']), '-R', this.repo(link)]);
  }

  /** Answers a thread (a comment on the pull request itself for words that have none), then marks it settled if asked. */
  async reply(link: Target, thread: PrThread, text: string, resolve: boolean) {
    if (text.trim()) {
      const root = thread.comments[0];
      if (thread.path && root) await this.api(link, ['-X', 'POST', `repos/${link.repo}/pulls/${link.number}/comments/${root.id}/replies`, '-f', `body=${text.trim()}`]);
      else await this.api(link, ['-X', 'POST', `repos/${link.repo}/issues/${link.number}/comments`, '-f', `body=${root ? `> ${root.body.split('\n')[0]!.slice(0, 200)}\n\n` : ''}${text.trim()}`]);
    }
    if (resolve && thread.path && !thread.resolved) await this.graphql(link, 'mutation($id: ID!) { resolveReviewThread(input: { threadId: $id }) { thread { id } } }', { id: thread.id });
  }

  async review(link: Target, event: 'COMMENT' | 'REQUEST_CHANGES' | 'APPROVE', body: string, points: readonly Pick<ReviewPoint, 'path' | 'line' | 'text'>[], headSha: string) {
    const onLines = points.filter((point) => point.path && point.line);
    const rest = points.filter((point) => !point.path || !point.line).map((point) => (point.path ? `${point.path}: ${point.text}` : point.text));
    const words = [body.trim(), ...rest].filter(Boolean).join('\n\n');
    await this.api(link, ['-X', 'POST', `repos/${link.repo}/pulls/${link.number}/reviews`, '-f', `event=${event}`, '-f', `commit_id=${headSha}`, ...(words ? ['-f', `body=${words}`] : []),
      ...onLines.flatMap((point) => ['-f', `comments[][path]=${point.path}`, '-F', `comments[][line]=${point.line}`, '-f', 'comments[][side]=RIGHT', '-f', `comments[][body]=${point.text}`])]);
  }

  /** Merges at the commit the user saw: GitHub refuses if anything was pushed since. */
  async merge(link: Target, method: MergeMethod, headSha: string, words: { title?: string; body?: string } = {}) {
    const written = method === 'rebase' ? [] : [...(words.title ? ['--subject', words.title.trim()] : []), ...(words.body === undefined ? [] : ['--body', words.body.trim()])];
    await this.gh(['pr', 'merge', String(link.number), '-R', this.repo(link), `--${method}`, '--match-head-commit', headSha, ...written]);
  }
  async reopen(link: Target) { await this.gh(['pr', 'reopen', String(link.number), '-R', this.repo(link)]); }
  async ready(link: Target) { await this.gh(['pr', 'ready', String(link.number), '-R', this.repo(link)]); }
  async askReview(link: Target, login: string) { await this.gh(['pr', 'edit', String(link.number), '-R', this.repo(link), '--add-reviewer', login]); }

  /** Opens a pull request from a pushed branch and gives its address. */
  async open(remote: { host: string; repo: string }, options: { base: string; head: string; title: string; body: string; draft: boolean }): Promise<string> {
    const repo = remote.host === 'github.com' ? remote.repo : `${remote.host}/${remote.repo}`;
    const made = await this.gh(['pr', 'create', '-R', repo, '--base', options.base, '--head', options.head, '--title', options.title, '--body', options.body, ...(options.draft ? ['--draft'] : [])]);
    const url = /https?:\/\/\S+\/pull\/\d+/.exec(made.stdout)?.[0];
    if (!url) throw new Error(st.forges.unreadable('gh'));
    return url;
  }

  /** The open pull request of a branch, if it has one. */
  async ofBranch(remote: { host: string; repo: string }, branch: string): Promise<string | null> {
    const repo = remote.host === 'github.com' ? remote.repo : `${remote.host}/${remote.repo}`;
    const result = await this.run('gh', ['pr', 'list', '-R', repo, '--head', branch, '--state', 'open', '--limit', '1', '--json', 'url']);
    return asString(asJson(asArray(parsed(result.stdout))[0]).url) || null;
  }
}

/** gh's own words for what went wrong, its usage left out. */
function ghWords(result: CliResult): string {
  const said = asString(asJson(parsed(result.stdout)).message);
  const rows = result.stderr.split('\n').map((line) => line.trim()).filter((line) => line && !/^(usage|flags?):/i.test(line));
  return (rows[0] ?? said ?? '').replace(/^gh: /, '').slice(0, 400) || `gh: exit ${result.code}`;
}
