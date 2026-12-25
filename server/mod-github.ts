import type { CliResult } from './forges.ts';
import { st } from './i18n/index.ts';
import { asArray, asJson, asNumber, asString, isJson, type Json } from './json.ts';
import { ServiceError, type ServiceOperations } from './mod-services.ts';

export type GhRunner = (args: readonly string[]) => Promise<CliResult>;

const REPO = /^[\w.-]{1,100}\/[\w.-]{1,100}$/;
const OWNER = /^[A-Za-z0-9-]{1,39}$/;
const MAX_PLACES = 30;
const MOST = 50;
const MAX_SAID = 240;
const ROLES: Record<string, string> = { author: 'author:@me', review: 'review-requested:@me', assigned: 'assignee:@me', involved: 'involves:@me', all: '' };
const STATES: Record<string, string> = { open: 'is:open', closed: 'is:closed', merged: 'is:merged' };
const COMMON = 'number title url state createdAt updatedAt repository { nameWithOwner } author { login avatarUrl } labels(first: 10) { nodes { name color } } comments { totalCount }';
const PULLS = `query($search: String!, $first: Int!) { search(query: $search, type: ISSUE, first: $first) { issueCount nodes { ... on PullRequest {
  ${COMMON} isDraft headRefName baseRefName additions deletions changedFiles reviewDecision mergeable
  reviewThreads(first: 100) { nodes { isResolved } }
  commits(last: 1) { nodes { commit { statusCheckRollup { state } } } } } } } }`;
const ISSUES = `query($search: String!, $first: Int!) { search(query: $search, type: ISSUE, first: $first) { issueCount nodes { ... on Issue { ${COMMON} assignees(first: 10) { nodes { login } } } } } }`;

const refused = (argument: string): never => { throw new ServiceError('failed', `GitHub: ${argument}?`); };

function places(args: Json, name: string, pattern: RegExp, word: string): string[] {
  const given = args[name] ?? [];
  if (!Array.isArray(given) || given.length > MAX_PLACES || !given.every((each) => typeof each === 'string' && pattern.test(each))) return refused(name);
  return given.map((each) => `${word}:${each}`);
}

export function searchOf(kind: 'pr' | 'issue', args: Json): string {
  const role = args.role ?? 'author', state = args.state ?? 'open';
  if (typeof role !== 'string' || !Object.hasOwn(ROLES, role) || (kind === 'issue' && role === 'review')) return refused('role');
  if (typeof state !== 'string' || !Object.hasOwn(STATES, state) || (kind === 'issue' && state === 'merged')) return refused('state');
  const where = [...places(args, 'repos', REPO, 'repo'), ...places(args, 'owners', OWNER, 'user')];
  if (role === 'all' && !where.length) return refused('repos');
  return [`is:${kind}`, 'archived:false', STATES[state], ROLES[role], ...where, 'sort:updated-desc'].filter(Boolean).join(' ');
}

const CHECKS: Record<string, string> = { SUCCESS: 'passed', FAILURE: 'failed', ERROR: 'failed', PENDING: 'running', EXPECTED: 'running' };
const REVIEWS: Record<string, string> = { APPROVED: 'approved', CHANGES_REQUESTED: 'changes', REVIEW_REQUIRED: 'waiting' };
const nodesOf = (list: unknown) => asArray(asJson(list).nodes).filter(isJson);

function common(raw: Json) {
  const author = asJson(raw.author);
  return {
    number: asNumber(raw.number), title: asString(raw.title), url: asString(raw.url), repo: asString(asJson(raw.repository).nameWithOwner), state: asString(raw.state).toLowerCase(),
    author: asString(author.login) || null, avatar: asString(author.avatarUrl) || null, createdAt: asString(raw.createdAt), updatedAt: asString(raw.updatedAt),
    labels: nodesOf(raw.labels).map((label) => ({ name: asString(label.name), color: `#${asString(label.color)}` })), comments: asNumber(asJson(raw.comments).totalCount),
  };
}

function pullOf(raw: Json) {
  const commit = asJson(nodesOf(raw.commits)[0]?.commit);
  return {
    ...common(raw), draft: raw.isDraft === true, branch: asString(raw.headRefName), base: asString(raw.baseRefName),
    added: asNumber(raw.additions), removed: asNumber(raw.deletions), files: asNumber(raw.changedFiles), conflicts: raw.mergeable === 'CONFLICTING',
    checks: CHECKS[asString(asJson(commit.statusCheckRollup).state)] ?? null, review: REVIEWS[asString(raw.reviewDecision)] ?? null,
    threads: nodesOf(raw.reviewThreads).filter((thread) => thread.isResolved === false).length,
  };
}

export function githubOperations(gh: GhRunner): ServiceOperations {
  async function ask(args: readonly string[]): Promise<Json> {
    const { code, stdout, stderr, missing } = await gh(['api', ...args]);
    if (missing) throw new ServiceError('failed', st.mods.services.noGh);
    if (code !== 0) throw new ServiceError('failed', st.mods.services.said('GitHub', stderr.replace(/\s+/g, ' ').trim().slice(0, MAX_SAID)));
    try { return asJson(JSON.parse(stdout)); } catch { throw new ServiceError('failed', st.mods.services.unreachable); }
  }

  async function search(query: string, words: string) {
    const answer = asJson(asJson((await ask(['graphql', '-f', `query=${query}`, '-f', `search=${words}`, '-F', `first=${MOST}`])).data).search);
    return { rows: nodesOf(answer).filter((row) => typeof row.number === 'number'), total: asNumber(answer.issueCount) };
  }

  return {
    async me() {
      const user = await ask(['user']), login = asString(user.login);
      return { login, name: asString(user.name) || login, avatar: asString(user.avatar_url) || null };
    },
    async pulls(args) {
      const { rows, total } = await search(PULLS, searchOf('pr', args));
      return { pulls: rows.map(pullOf), total };
    },
    async issues(args) {
      const { rows, total } = await search(ISSUES, searchOf('issue', args));
      return { issues: rows.map((row) => ({ ...common(row), assignees: nodesOf(row.assignees).map((each) => asString(each.login)) })), total };
    },
  };
}
