// The pull requests a session's agent links (link_pull_request, server/mcp.ts), read from their forge through its own
// CLI: gh for GitHub, gt for Forgejo / Gitea. With Telegram, the only way Open Space reaches out: never the network
// itself, only these programs, and only for a forge the user turned on in the settings (Preferences.forges). Their
// versions are read whatever the settings (local); who they are signed in as only for a forge that is on, since that
// asks the forge. A watched pull request is read again every minute; what changed that is worth it (its checks
// finished, a review came, it was merged or closed) is written to its session, as a message the user would type, and
// what the user must know (merged, changes requested, checks failed) is told to the bots that follow the session.
import { execFile } from 'node:child_process';
import { FORGES, type CheckRun, type ChecksState, type Forge, type ForgeStatus, type PullRequestLink, type PullRequestState, type ReviewState, type SessionInfo } from '../shared/protocol.ts';
import { initialPilot, parsePilotState, PILOT_ACTIONS, pilotRule, type PilotActions, type PilotPreferences, type PilotState } from '../shared/pilot.ts';
import { parsePullRequestPreReview, type PullRequestPreReview } from '../shared/pre-review.ts';
import { st } from './i18n/index.ts';
import { asArray, asJson, asNumber, asString, isJson, type Json } from './json.ts';
import type { Pilot } from './pilot.ts';

/** The CLI each forge is read through. */
export const CLI: Record<Forge, string> = { github: 'gh', gitea: 'gt' };
/** The pull requests a session keeps, the oldest dropped first. */
export const MAX_PULL_REQUESTS = 20;
/** How often the watched pull requests are read again. */
export const PULL_REQUEST_POLL_MS = 60_000;
/** The longest a pull request whose reads fail waits before the next try. */
const MAX_BACKOFF_MS = 30 * 60_000;
const CLI_TIMEOUT_MS = 20_000;

export interface CliResult { code: number; stdout: string; stderr: string; missing?: true }
/** Runs a program without a shell; never rejects. */
export type Runner = (command: string, args: readonly string[], cwd?: string) => Promise<CliResult>;

export const runCli: Runner = (command, args, cwd) => new Promise((resolve) => {
  execFile(command, [...args], {
    ...(cwd ? { cwd } : {}), timeout: CLI_TIMEOUT_MS, windowsHide: true, maxBuffer: 8 * 1024 * 1024,
    // never a prompt, an update notice nor colours: the answer is read, nobody is there to type
    env: { ...process.env, GH_PROMPT_DISABLED: '1', GH_NO_UPDATE_NOTIFIER: '1', GH_SPINNER_DISABLED: '1', NO_COLOR: '1', GIT_TERMINAL_PROMPT: '0' },
  }, (error, stdout, stderr) => {
    const code = !error ? 0 : typeof error.code === 'number' ? error.code : -1;
    resolve({ code, stdout: String(stdout), stderr: String(stderr), ...(error?.code === 'ENOENT' ? { missing: true as const } : {}) });
  });
});

// ── what the addresses say ──

/** A repository on a forge: `host` is hostname[:port] (an SSH remote's hostname alone), `repo` OWNER/REPO. */
export interface RepoRef { host: string; repo: string }
export interface PullRequestRef extends RepoRef { number: number }

/** an owner's or a repository's name, never . or .. */
const SEGMENT = /^(?!\.{1,2}$)[\w.-]+$/;
const isRepo = (repo: string) => { const parts = repo.split('/'); return parts.length === 2 && parts.every((part) => SEGMENT.test(part)); };

/** OWNER/REPO from the last two segments of a path, without ".git". */
function repoOf(pathname: string): string | null {
  const segments = pathname.replace(/\.git\/?$/, '').split('/').filter(Boolean);
  if (segments.length < 2) return null;
  const [owner, name] = segments.slice(-2) as [string, string];
  return SEGMENT.test(owner) && SEGMENT.test(name) ? `${owner}/${name}` : null;
}

/** The repository of a git remote: https, ssh:// or git:// URLs (ports kept for http), or scp-like `user@host:owner/repo.git`. */
export function parseRemote(remote: string): RepoRef | null {
  const text = remote.trim();
  if (/^[a-z][a-z\d+.-]*:\/\//i.test(text)) {
    let url: URL;
    try { url = new URL(text); } catch { return null; }
    const repo = repoOf(url.pathname);
    if (!repo || !url.hostname) return null;
    // the port of an SSH URL is the SSH server's, not the forge's web one
    return { host: (url.protocol === 'http:' || url.protocol === 'https:' ? url.host : url.hostname).toLowerCase(), repo };
  }
  // scp-like; a one-letter "host" is a Windows drive
  const scp = /^(?:[^@\s/]+@)?([\w.-]{2,}):(?!\/)(\S+)$/.exec(text);
  const repo = scp && repoOf(scp[2]!);
  return scp && repo ? { host: scp[1]!.toLowerCase(), repo } : null;
}

/** A pull request's address: GitHub's …/OWNER/REPO/pull/N, Gitea's …/OWNER/REPO/pulls/N (under a sub-path too). */
export function parsePullRequestUrl(address: string): PullRequestRef | null {
  let url: URL;
  try { url = new URL(address.trim()); } catch { return null; }
  if (url.protocol !== 'https:' && url.protocol !== 'http:') return null;
  const segments = url.pathname.split('/').filter(Boolean);
  const at = segments.findIndex((segment, index) => index >= 2 && (segment === 'pull' || segment === 'pulls') && /^\d{1,9}$/.test(segments[index + 1] ?? ''));
  if (at < 0) return null;
  const [owner, name] = [segments[at - 2]!, segments[at - 1]!];
  const number = Number(segments[at + 1]);
  if (!SEGMENT.test(owner) || !SEGMENT.test(name) || number < 1) return null;
  return { host: url.host.toLowerCase(), repo: `${owner}/${name}`, number };
}

/** The forge of a host, and the host as its CLI names it: "github.com", or a gt account's base URL. */
export interface ForgeTarget { forge: Forge; host: string }

/** github.com is GitHub; another host is the forge one of whose accounts it is (GitHub Enterprise through gh, Gitea through gt). */
export function forgeFor(host: string, statuses: readonly ForgeStatus[]): ForgeTarget | null {
  const wanted = host.toLowerCase();
  if (wanted === 'github.com' || wanted === 'www.github.com') return { forge: 'github', host: 'github.com' };
  for (const status of statuses) {
    for (const account of status.accounts) {
      if (status.forge === 'github' && account.host.toLowerCase() === wanted) return { forge: 'github', host: account.host };
      if (status.forge !== 'gitea') continue;
      let url: URL;
      try { url = new URL(account.host); } catch { continue; }
      if (url.host.toLowerCase() === wanted || url.hostname.toLowerCase() === wanted) return { forge: 'gitea', host: account.host };
    }
  }
  return null;
}

/** A remote of a folder, by its name and the repository of its address. */
export interface RemoteRef extends RepoRef { name: string }

/** The remotes `git remote -v` lists, a fetch and a push address each; those that are no repository's address left out. */
export function parseRemotes(listed: string): RemoteRef[] {
  return listed.split('\n').flatMap((line) => {
    const found = /^(\S+)\t(\S+)/.exec(line);
    const ref = found && parseRemote(found[2]!);
    return found && ref ? [{ name: found[1]!, ...ref }] : [];
  });
}

/** Whether a remote is that repository: the same OWNER/REPO on the same host, or on an alias of ~/.ssh/config (no dot in it). */
const isRemoteOf = (remote: RepoRef, { host, repo }: RepoRef) => remote.repo.toLowerCase() === repo.toLowerCase()
  && (remote.host === host.toLowerCase() || remote.host === `ssh.${host.toLowerCase()}` || !remote.host.includes('.'));

// ── what the CLIs answer ──

/** What is read of a pull request each time. */
export type PullRequestRead = Pick<PullRequestLink, 'number' | 'title' | 'url' | 'state' | 'checks' | 'review' | 'base' | 'head' | 'headSha' | 'changesAt' | 'checkRuns' | 'checksRunning' | 'conflicts' | 'crossRepository' | 'headRepo'>;

export const GH_FIELDS = 'number,title,url,state,isDraft,reviewDecision,latestReviews,statusCheckRollup,baseRefName,headRefName,headRefOid,mergeable,isCrossRepository,headRepository,headRepositoryOwner';
/** The checks of a head commit kept on its pull request, at most. */
export const MAX_CHECK_RUNS = 30;
export const GT_FIELDS = 'number,title,url,state,draft,merged,review_decision,reviews';

const FAILED = new Set(['failure', 'error', 'timed_out', 'cancelled', 'action_required', 'startup_failure']);
const PASSED = new Set(['success', 'skipped', 'neutral', 'stale', 'warning']);

/** The checks of a head commit taken together: one failed, else one still running (or unknown), else all passed; none reported. */
export function checksOf(states: readonly string[]): ChecksState {
  if (!states.length) return 'none';
  const known = states.map((state) => state.toLowerCase());
  if (known.some((state) => FAILED.has(state))) return 'failure';
  return known.every((state) => PASSED.has(state)) ? 'success' : 'pending';
}

/**
 * The review: the forge's decision when it has one, else the latest review of each reviewer (changes asked over an
 * approval over a comment); `reviews` in the order they were given.
 */
function reviewOf(decision: string, reviews: readonly { author: string; state: string }[]): ReviewState {
  const decided = decision.toLowerCase();
  if (decided === 'approved' || decided === 'changes_requested') return decided;
  const latest = new Map<string, string>();
  for (const { author, state } of reviews) {
    const kind = state.toLowerCase();
    if (kind === 'pending' || kind === 'request_review' || kind === 'dismissed') continue;
    latest.set(author, kind);
  }
  const kinds = new Set(latest.values());
  if (kinds.has('changes_requested') || kinds.has('request_changes')) return 'changes_requested';
  if (kinds.has('approved')) return 'approved';
  return kinds.has('commented') || kinds.has('comment') ? 'commented' : 'none';
}

/** Each check by its name, its state and where to read it (an https address only); none: left out. */
function checkRunsOf(checks: readonly { name: string; state: string; url: string }[]): Pick<PullRequestRead, 'checkRuns'> {
  const runs = checks.filter((check) => check.name).slice(0, MAX_CHECK_RUNS).map((check): CheckRun => {
    const state = checksOf([check.state]) as CheckRun['state'];
    return { name: check.name.slice(0, 200), state, ...(/^https:\/\//.test(check.url) && check.url.length <= 2000 ? { url: check.url } : {}) };
  });
  return runs.length ? { checkRuns: runs } : {};
}

/** A branch name git takes as one, never as an option nor a way out of refs/heads. */
const isBranchName = (name: string) => /^[\w][\w./-]{0,199}$/.test(name) && !name.includes('..') && !name.endsWith('/') && !name.endsWith('.lock');

const branchesOf = (base: string, head: string) => ({ ...(base ? { base: base.slice(0, 200) } : {}), ...(head ? { head: head.slice(0, 200) } : {}) });

const CHANGES_ASKED = new Set(['changes_requested', 'request_changes']);

/** When the latest review asking for changes was given (its time as the forge writes it), and the head commit, when known. */
function newsMarks(headSha: string, reviews: readonly { state: string; at: string }[]): Pick<PullRequestLink, 'headSha' | 'changesAt'> {
  const changesAt = reviews.filter((review) => CHANGES_ASKED.has(review.state.toLowerCase()) && review.at).map((review) => review.at).sort().at(-1);
  return { ...(headSha ? { headSha: headSha.slice(0, 100) } : {}), ...(changesAt ? { changesAt: changesAt.slice(0, 100) } : {}) };
}

const authorOf = (review: Json) => asString(review.author) || asString(asJson(review.author).login);

/** The fork a pull request comes from, as `gh pr view` says it; nothing for one of the repository's own branches. */
function forkOf(raw: Json): Pick<PullRequestLink, 'crossRepository' | 'headRepo'> {
  if (raw.isCrossRepository !== true) return {};
  const repo = `${asString(asJson(raw.headRepositoryOwner).login)}/${asString(asJson(raw.headRepository).name)}`;
  return { crossRepository: true, ...(isRepo(repo) ? { headRepo: repo } : {}) };
}

/** What `gh pr view --json GH_FIELDS` says; null when it is not a pull request. */
export function fromGh(raw: unknown): PullRequestRead | null {
  if (!isJson(raw)) return null;
  const number = asNumber(raw.number);
  const url = asString(raw.url);
  if (!Number.isInteger(number) || number < 1 || !url) return null;
  const state = asString(raw.state).toUpperCase();
  // a CheckRun is pending until COMPLETED, then its conclusion; a StatusContext has a state
  const rollup = asArray(raw.statusCheckRollup).filter(isJson).map((check) => ({
    name: asString(check.name) || asString(check.context), url: asString(check.detailsUrl) || asString(check.targetUrl),
    state: asString(check.state) || (asString(check.status).toUpperCase() === 'COMPLETED' ? asString(check.conclusion) : asString(check.status)) || 'pending',
  }));
  const checks = rollup.map((check) => check.state);
  const reviews = asArray(raw.latestReviews).filter(isJson).map((review) => ({ author: authorOf(review), state: asString(review.state), at: asString(review.submittedAt) }));
  return {
    number, url, title: asString(raw.title),
    state: state === 'MERGED' ? 'merged' : state === 'CLOSED' ? 'closed' : raw.isDraft === true ? 'draft' : 'open',
    checks: checksOf(checks), review: reviewOf(asString(raw.reviewDecision), reviews),
    ...branchesOf(asString(raw.baseRefName), asString(raw.headRefName)),
    ...newsMarks(asString(raw.headRefOid), reviews),
    ...checkRunsOf(rollup),
    ...(checks.some((check) => checksOf([check]) === 'pending') ? { checksRunning: true as const } : {}),
    ...forkOf(raw),
    ...(asString(raw.mergeable).toUpperCase() === 'CONFLICTING' ? { conflicts: true as const } : {}),
  };
}

/** What `gt pr view --json GT_FIELDS` and `gt pr checks --json name,state` say; null when it is not a pull request. */
export function fromGt(raw: unknown, checks: unknown): PullRequestRead | null {
  if (!isJson(raw)) return null;
  const number = asNumber(raw.number);
  const url = asString(raw.url);
  if (!Number.isInteger(number) || number < 1 || !url) return null;
  const state = asString(raw.state).toLowerCase();
  const reviews = asArray(raw.reviews).filter(isJson).filter((review) => review.dismissed !== true)
    .sort((a, b) => asString(a.submitted_at).localeCompare(asString(b.submitted_at)))
    .map((review) => ({ author: authorOf(review), state: asString(review.state), at: asString(review.submitted_at) }));
  return {
    number, url, title: asString(raw.title),
    state: raw.merged === true || state === 'merged' ? 'merged' : state === 'closed' ? 'closed' : raw.draft === true ? 'draft' : 'open',
    checks: checksOf(asArray(checks).filter(isJson).map((check) => asString(check.state) || 'pending')),
    review: reviewOf(asString(raw.review_decision), reviews),
    ...newsMarks('', reviews),
    ...checkRunsOf(asArray(checks).filter(isJson).map((check) => ({ name: asString(check.name), state: asString(check.state) || 'pending', url: asString(check.link) }))),
  };
}

/** The accounts of `gh auth status --json hosts` that work, and why the others do not. */
export function ghAccounts(raw: unknown): { accounts: ForgeStatus['accounts']; error?: string } {
  const accounts: ForgeStatus['accounts'] = [];
  const problems: string[] = [];
  for (const [host, entries] of Object.entries(asJson(asJson(raw).hosts))) {
    for (const entry of asArray(entries).filter(isJson)) {
      const user = asString(entry.login);
      if (entry.state === 'success' && user) accounts.push({ host: asString(entry.host) || host, user });
      else problems.push(`${host}: ${asString(entry.error) || asString(entry.state) || 'error'}`);
    }
  }
  return { accounts, ...(problems.length ? { error: problems.join('; ') } : {}) };
}

/** The accounts of `gt auth status --json active,host,user`, each instance once. */
export function gtAccounts(raw: unknown): ForgeStatus['accounts'] {
  const accounts = new Map<string, string>();
  for (const entry of asArray(raw).filter(isJson)) {
    const host = asString(entry.host).replace(/\/+$/, '');
    const user = asString(entry.user);
    if (host && user && (!accounts.has(host) || entry.active === true)) accounts.set(host, user);
  }
  return [...accounts].map(([host, user]) => ({ host, user }));
}

/** The line of a CLI's error output that says what went wrong. */
function whyFailed(result: CliResult): string {
  const lines = `${result.stderr}\n${result.stdout}`.split('\n').map((line) => line.trim()).filter(Boolean);
  return (lines.find((line) => /error|could not|not found|failed|denied|authenticat/i.test(line)) ?? lines.at(-1) ?? `exit ${result.code}`).slice(0, 300);
}

const parsed = (text: string): unknown => { try { return JSON.parse(text); } catch { return undefined; } };

// ── the forges ──

export interface ForgesDeps {
  /** the forges turned on in the settings */
  enabled: () => Partial<Record<Forge, boolean>>;
  run?: Runner;
}

/** The forges' CLIs: what was found of them, and the reads of pull requests through them. */
export class Forges {
  private readonly deps: ForgesDeps;
  private readonly run: Runner;
  private found: ForgeStatus[] = FORGES.map((forge) => ({ forge, cli: CLI[forge], accounts: [] }));
  /** the detections one after the other: the last one asked for has the last word */
  private detections: Promise<unknown> = Promise.resolve();
  private detected = false;

  constructor(deps: ForgesDeps) {
    this.deps = deps;
    this.run = deps.run ?? runCli;
  }

  /** none before the first detection ends: the page says it is checking rather than "not installed" */
  get status(): ForgeStatus[] { return this.detected ? this.found : []; }
  isOn(forge: Forge) { return this.deps.enabled()[forge] === true; }

  /** Reads the CLIs again: their versions, and the accounts of the forges that are on. */
  detect(): Promise<ForgeStatus[]> {
    const detection = this.detections.then(() => Promise.all(FORGES.map((forge) => this.detectOne(forge)))).then((found) => {
      this.found = found;
      this.detected = true;
      return found;
    });
    this.detections = detection.catch(() => undefined);
    return detection;
  }

  private async detectOne(forge: Forge): Promise<ForgeStatus> {
    const cli = CLI[forge];
    const version = await this.run(cli, ['--version']);
    if (version.missing || version.code !== 0) return { forge, cli, accounts: [] };
    const status: ForgeStatus = { forge, cli, version: version.stdout.split('\n')[0]!.trim().replace(/^\S+ version /, ''), accounts: [] };
    if (!this.isOn(forge)) return status;
    const auth = forge === 'github' ? await this.run(cli, ['auth', 'status', '--json', 'hosts']) : await this.run(cli, ['auth', 'status', '--json', 'active,host,user', '--no-input']);
    const answer = parsed(auth.stdout);
    if (answer === undefined) return { ...status, error: whyFailed(auth) };
    if (forge === 'gitea') return { ...status, accounts: gtAccounts(answer) };
    return { ...status, ...ghAccounts(answer) };
  }

  /** The forge and repository of a pull request's address, or of the number of one in the folder's `origin`; throws why not. */
  async locate(asked: { url: string } | { number: number; cwd: string }): Promise<{ target: ForgeTarget; repo: string; number: number }> {
    let ref: PullRequestRef;
    if ('url' in asked) {
      const found = parsePullRequestUrl(asked.url);
      if (!found) throw new Error(st.forges.notAPullRequest);
      ref = found;
    } else {
      const origin = await this.run('git', ['remote', 'get-url', 'origin'], asked.cwd);
      const remote = origin.code === 0 ? parseRemote(origin.stdout) : null;
      if (!remote) throw new Error(origin.code === 0 ? st.forges.unknownRemote(origin.stdout.trim()) : st.forges.noOrigin);
      ref = { ...remote, number: asked.number };
    }
    if (this.detected) await this.detections; else await this.detect();
    const target = forgeFor(ref.host, this.found);
    if (!target) throw new Error(this.isOn('gitea') ? st.forges.unknownHost(ref.host) : st.forges.off(ref.host === 'github.com' ? 'github' : 'gitea'));
    this.usable(target);
    return { target, repo: ref.repo, number: ref.number };
  }

  /** Throws why the forge cannot be read: off in the settings, its CLI missing, or signed in nowhere. */
  private usable(target: ForgeTarget) {
    if (!this.isOn(target.forge)) throw new Error(st.forges.off(target.forge));
    const status = this.found.find((each) => each.forge === target.forge);
    if (!status?.version) throw new Error(st.forges.missing(CLI[target.forge]));
    const host = target.host.toLowerCase();
    // an error names the host it is about (gh): only that host is unknown, the accounts that did parse stay good
    const unknown = status.error !== undefined && (!status.accounts.length || status.error.toLowerCase().includes(`${host}:`));
    if (!unknown && !status.accounts.some((account) => account.host.toLowerCase() === host)) throw new Error(st.forges.signedOut(CLI[target.forge], target.host));
  }

  /** The branch checked out in a folder (`git branch --show-current`); '' when there is none or it cannot be read. */
  async currentBranch(cwd: string): Promise<string> {
    const result = await this.run('git', ['branch', '--show-current'], cwd);
    return result.code === 0 ? result.stdout.trim() : '';
  }

  /** The name of the folder's remote that is a repository; null when none is, or git cannot say. */
  async remoteOf(cwd: string, wanted: RepoRef): Promise<string | null> {
    const listed = await this.run('git', ['remote', '-v'], cwd);
    return parseRemotes(listed.code === 0 ? listed.stdout : '').find((remote) => isBranchName(remote.name) && isRemoteOf(remote, wanted))?.name ?? null;
  }

  /** The default branch of a GitHub repository; '' when it cannot be read. */
  async defaultBranch(host: string, repo: string): Promise<string> {
    const view = await this.run(CLI.github, ['repo', 'view', host === 'github.com' ? repo : `${host}/${repo}`, '--json', 'defaultBranchRef']);
    return view.code === 0 ? asString(asJson(asJson(parsed(view.stdout)).defaultBranchRef).name) : '';
  }

  /**
   * The diff of a pull request, as git computes it in the session's folder: from the merge base of `<remote>/<base>`
   * and HEAD to HEAD, the remote being the one that is the pull request's repository (never the user's fork, whose base
   * may be late), `<remote>/<base>` fetched first only when it is missing, and only when HEAD is the pull request's head
   * commit (when the forge gives it). Else what `gh pr diff` says, for GitHub. Null when neither works.
   */
  async pullRequestDiff(cwd: string, link: Pick<PullRequestLink, 'forge' | 'host' | 'repo' | 'number' | 'base' | 'headSha'>): Promise<string | null> {
    const local = await this.localDiff(cwd, link);
    if (local !== null) return local;
    if (link.forge !== 'github' || !this.isOn('github')) return null;
    const remote = await this.run(CLI.github, ['pr', 'diff', String(link.number), '-R', link.host === 'github.com' ? link.repo : `${link.host}/${link.repo}`, '--color', 'never']);
    return remote.code === 0 ? remote.stdout : null;
  }

  private async localDiff(cwd: string, { host, repo, base, headSha }: Pick<PullRequestLink, 'host' | 'repo' | 'base' | 'headSha'>): Promise<string | null> {
    if (!base || !isBranchName(base)) return null;
    const head = await this.run('git', ['rev-parse', 'HEAD'], cwd);
    if (head.code !== 0 || (headSha && head.stdout.trim() !== headSha)) return null;
    const remote = await this.remoteOf(cwd, { host, repo });
    if (!remote) return null;
    const ref = `refs/remotes/${remote}/${base}`;
    const known = async () => (await this.run('git', ['rev-parse', '--verify', '--quiet', ref], cwd)).code === 0;
    if (!await known()) {
      await this.run('git', ['fetch', '--no-tags', remote, `refs/heads/${base}:${ref}`], cwd);
      if (!await known()) return null;
    }
    const mergeBase = await this.run('git', ['merge-base', ref, 'HEAD'], cwd);
    const from = mergeBase.stdout.trim();
    if (mergeBase.code !== 0 || !/^[0-9a-f]{7,64}$/i.test(from)) return null;
    const diff = await this.run('git', ['diff', '--no-color', '--no-ext-diff', `${from}..HEAD`], cwd);
    return diff.code === 0 ? diff.stdout : null;
  }

  /** Reads a pull request from its forge; throws why it could not. */
  async read(target: ForgeTarget, repo: string, number: number): Promise<PullRequestRead> {
    this.usable(target);
    const cli = CLI[target.forge];
    if (target.forge === 'github') {
      const view = await this.run(cli, ['pr', 'view', String(number), '-R', target.host === 'github.com' ? repo : `${target.host}/${repo}`, '--json', GH_FIELDS]);
      if (view.code !== 0) throw new Error(st.forges.failed(cli, whyFailed(view)));
      return fromGh(parsed(view.stdout)) ?? fail(cli);
    }
    const where = ['--host', target.host, '-R', repo, '--no-input'];
    const view = await this.run(cli, ['pr', 'view', String(number), ...where, '--json', GT_FIELDS]);
    if (view.code !== 0) throw new Error(st.forges.failed(cli, whyFailed(view)));
    // gt exits 8 while checks are pending and 1 when one failed, its JSON printed all the same
    const checks = await this.run(cli, ['pr', 'checks', String(number), ...where, '--json', 'name,state']);
    const listed = parsed(checks.stdout);
    if (!Array.isArray(listed)) throw new Error(st.forges.failed(cli, whyFailed(checks)));
    return fromGt(parsed(view.stdout), listed) ?? fail(cli);
  }
}

function fail(cli: string): never { throw new Error(st.forges.unreadable(cli)); }

// ── what changed ──

export type PullRequestNews = 'checksPassed' | 'checksFailed' | 'approved' | 'changesRequested' | 'commented' | 'merged' | 'closed';
type Watched = Pick<PullRequestLink, 'state' | 'checks' | 'review' | 'headSha' | 'changesAt'>;

const ended = (state: PullRequestState) => state === 'merged' || state === 'closed';
const REVIEW_NEWS: Partial<Record<ReviewState, PullRequestNews>> = { approved: 'approved', changes_requested: 'changesRequested', commented: 'commented' };

/**
 * What is worth waking its session for between two reads: merged or closed (alone: nothing else matters then), its
 * checks finished (passed or failed, from any other state, or failed again on a new head commit), a new review state
 * (or changes asked again in a new review).
 */
export function pullRequestNews(before: Watched, after: Watched): PullRequestNews[] {
  if (ended(after.state)) return after.state === before.state ? [] : [after.state === 'merged' ? 'merged' : 'closed'];
  const news: PullRequestNews[] = [];
  const newHead = !!before.headSha && !!after.headSha && before.headSha !== after.headSha;
  if ((after.checks !== before.checks || newHead) && (after.checks === 'success' || after.checks === 'failure')) news.push(after.checks === 'success' ? 'checksPassed' : 'checksFailed');
  const askedAgain = after.review === 'changes_requested' && !!after.changesAt && after.changesAt !== before.changesAt;
  const review = after.review !== before.review || askedAgain ? REVIEW_NEWS[after.review] : undefined;
  if (review) news.push(review);
  return news;
}

/** The news that wakes the session: what it has to act on. Checks that pass, an approval or a merge only update its pull request, without a turn to pay for. */
const WAKES: ReadonlySet<PullRequestNews> = new Set(['checksFailed', 'changesRequested']);

/** The news the user is told on the chat too: what waits for them. */
const FOR_THE_USER: ReadonlySet<PullRequestNews> = new Set(['merged', 'changesRequested', 'checksFailed']);

// ── a session's pull requests ──

/** Two addresses of the same pull request (case and the address's form aside). */
function samePullRequest(link: PullRequestLink, url: string): boolean {
  const [a, b] = [parsePullRequestUrl(link.url), parsePullRequestUrl(url)];
  if (!a || !b) return link.url === url;
  return a.host === b.host && a.repo.toLowerCase() === b.repo.toLowerCase() && a.number === b.number;
}

export interface PullRequestsDeps {
  forges: Forges;
  sessions: () => SessionInfo[];
  /** replaces the session's pull requests (published when something else than checkedAt changed) */
  setLinks: (sessionId: string, links: PullRequestLink[]) => void;
  /** writes to the session as the user would (SessionManager.send: queued during a turn, wakes it from rest) */
  wake: (sessionId: string, text: string) => void;
  /** tells the bots that follow the session */
  notify: (sessionId: string, text: string) => void;
  log: (message: string, error?: unknown) => void;
  now?: () => number;
  followsAll?: () => boolean;
  /** the pull request pilot (server/pilot.ts) and its settings; absent: no pilot */
  pilot?: Pilot;
  pilotPreferences?: () => PilotPreferences;
  /** a pull request was just linked, or linked again (the pre-review, server/pre-review.ts) */
  onLinked?: (sessionId: string, link: PullRequestLink) => void;
}

/**
 * The pilot of a pull request once a step ends: its counters as the step left them (`stepped`), what the user changed
 * meanwhile (`now`, against `started`) kept: on or off, the actions, and a go past the guards.
 */
export function mergedPilot(stepped: PilotState, started: PilotState | undefined, now: PilotState | undefined): PilotState {
  if (!now) return stepped;
  const resumed = (now.granted ?? 0) !== (started?.granted ?? 0);
  const { stopped, ...rest } = stepped;
  return { ...rest, on: now.on, actions: now.actions, ...(now.granted ? { granted: now.granted } : {}), ...(now.finishing ? { finishing: true as const } : {}), ...(stopped && !resumed ? { stopped } : {}) };
}

/** What the page changes of a pull request's pilot: on or off, some of its actions, or going on past its guards. */
export interface PilotChange { on?: boolean; actions?: Partial<PilotActions>; resume?: true }

/** The pull requests linked to the sessions: linking, watching, and the reads of the watched ones. */
export class PullRequests {
  private readonly deps: PullRequestsDeps;
  /** the reads that failed in a row, by address, and until when the next one waits */
  private readonly failures = new Map<string, { count: number; until: number }>();
  private polling = false;
  /** the pull requests whose pilot is at work on a read, by session and address: a second read meanwhile leaves it alone */
  private readonly stepping = new Set<string>();

  constructor(deps: PullRequestsDeps) {
    this.deps = deps;
  }

  private now() { return (this.deps.now ?? Date.now)(); }
  private session(id: string) { return this.deps.sessions().find((each) => each.id === id); }

  /** Reads a pull request from its forge and links it to the session, or updates it when linked already; throws why not. */
  async link(sessionId: string, asked: { url: string } | { number: number }, watch: boolean): Promise<PullRequestLink> {
    const session = this.session(sessionId);
    if (!session) throw new Error(st.triggers.mcp.noSession(sessionId));
    const { target, repo, number } = await this.deps.forges.locate('url' in asked ? asked : { number: asked.number, cwd: session.cwd });
    const fresh = await this.deps.forges.read(target, repo, number);
    // OWNER/REPO as the forge writes it, whatever the case it was asked in
    const fullRepo = parsePullRequestUrl(fresh.url)?.repo ?? repo;
    const linked = () => (this.session(sessionId)?.pullRequests ?? []).find((each) => samePullRequest(each, fresh.url));
    const first = !linked()?.pilot && this.deps.pilotPreferences && target.forge === 'github' ? await this.firstPilot(session, target.host, fresh, this.deps.pilotPreferences(), fullRepo) : undefined;
    const links = this.session(sessionId)?.pullRequests ?? [];
    const before = linked();
    const started = before?.pilot ?? (first && { ...first, on: first.on && !this.pilotedElsewhere(sessionId, fresh.url) });
    const pilot = started && { ...started, on: started.on && watch };
    const link: PullRequestLink = {
      forge: target.forge, host: target.host, repo: fullRepo, ...fresh, watched: watch && !ended(fresh.state), checkedAt: this.now(), ...(pilot ? { pilot } : {}),
      ...(before?.preReview ? { preReview: before.preReview } : {}),
    };
    this.deps.setLinks(sessionId, before ? links.map((each) => (each === before ? link : each)) : [...links, link].slice(-MAX_PULL_REQUESTS));
    this.deps.onLinked?.(sessionId, link);
    return link;
  }

  /** Writes what a pull request's pre-review came to on its link; nothing when it is no longer linked. */
  setPreReview(sessionId: string, url: string, preReview: PullRequestPreReview) {
    const links = this.session(sessionId)?.pullRequests ?? [];
    const before = links.find((each) => samePullRequest(each, url));
    if (before) this.deps.setLinks(sessionId, links.map((each) => (each === before ? { ...before, preReview } : each)));
  }

  /**
   * The pilot of a pull request just linked: from its repository's rule and the settings, but on only when the pull
   * request is the session's own work (isOwn). Another one starts off, whatever its repository's rule, for the user to
   * turn on in its panel.
   */
  private async firstPilot(session: SessionInfo, host: string, fresh: PullRequestRead, preferences: PilotPreferences, repo: string): Promise<PilotState> {
    const pilot = initialPilot(preferences, repo);
    return pilot.on && !await this.isOwn(session, host, fresh, repo) ? { ...pilot, on: false } : pilot;
  }

  /**
   * Whether a pull request is of the session's own branch: its head is the branch of the session's worktree, else the
   * one checked out in its folder; never the base nor the default branch of the repository it is in, which a wake would
   * have the session push to; and from a fork, only one that is a remote of the folder (a stranger's branch may well
   * have the same name).
   */
  private async isOwn(session: SessionInfo, host: string, { head, base, crossRepository, headRepo }: PullRequestRead, repo: string): Promise<boolean> {
    if (!head || head === base) return false;
    if (head !== (session.worktree?.branch || await this.deps.forges.currentBranch(session.cwd))) return false;
    if (crossRepository && (!headRepo || !await this.deps.forges.remoteOf(session.cwd, { host, repo: headRepo }))) return false;
    const main = await this.deps.forges.defaultBranch(host, headRepo ?? repo);
    return !!main && head !== main;
  }

  /** Whether the pilot of another session not closed already drives a pull request: two would push over each other. */
  private pilotedElsewhere(sessionId: string, url: string): boolean {
    return this.deps.sessions().some((session) => session.id !== sessionId && session.state !== 'closed' && session.pullRequests?.some((link) => link.pilot?.on && link.watched && samePullRequest(link, url)));
  }

  /** Watches a linked pull request or stops, its pilot off then too (`unlink`: takes it off the session); null when the session has no such one. */
  setWatched(sessionId: string, url: string, watched: boolean, unlink = false): PullRequestLink | null {
    const links = this.session(sessionId)?.pullRequests ?? [];
    const before = links.find((each) => samePullRequest(each, url));
    if (!before) return null;
    const link: PullRequestLink = { ...before, watched: watched && !ended(before.state), ...(!watched && before.pilot ? { pilot: { ...before.pilot, on: false } } : {}) };
    this.deps.setLinks(sessionId, unlink ? links.filter((each) => each !== before) : links.map((each) => (each === before ? link : each)));
    return link;
  }

  /**
   * Changes a pull request's pilot from its panel; throws why not (not linked, not on GitHub, its repository set to
   * never). Turned on, it is watched too.
   */
  setPilot(sessionId: string, url: string, change: PilotChange): PullRequestLink {
    const links = this.session(sessionId)?.pullRequests ?? [];
    const before = links.find((each) => samePullRequest(each, url));
    const preferences = this.deps.pilotPreferences?.();
    if (!before || !preferences) throw new Error(st.forges.notLinked);
    if (before.forge !== 'github') throw new Error(st.pilot.githubOnly);
    if (pilotRule(preferences, before.repo) === 'never' && (change.on || change.resume || Object.values(change.actions ?? {}).some(Boolean))) throw new Error(st.pilot.never);
    const current = before.pilot ?? { ...initialPilot(preferences, before.repo), on: false };
    const actions = Object.fromEntries(PILOT_ACTIONS.map((action) => [action, change.actions?.[action] ?? current.actions[action]])) as PilotActions;
    const { stopped: _stopped, ...rest } = current;
    const pilot = change.resume ? { ...rest, granted: (current.granted ?? 0) + 1 } : current;
    const link: PullRequestLink = { ...before, pilot: { ...pilot, on: change.on ?? current.on, actions }, watched: before.watched || (change.on === true && !ended(before.state)) };
    this.deps.setLinks(sessionId, links.map((each) => (each === before ? link : each)));
    return link;
  }

  /** Merges a session's pull request now (the user's click: whatever its repository's rule), with its repository's merge method, then reads it again; throws why not. */
  async mergeNow(sessionId: string, url: string): Promise<void> {
    const link = (this.session(sessionId)?.pullRequests ?? []).find((each) => samePullRequest(each, url));
    if (!link || !this.deps.pilot) throw new Error(st.forges.notLinked);
    await this.deps.pilot.merge(link, false);
    await this.pollOne(sessionId, link, true);
  }

  /** Reads each watched pull request of an open session again, one after the other, and tells its session what changed. */
  async poll() {
    if (this.polling) return;
    this.polling = true;
    try {
      const due = this.deps.sessions().filter((session) => session.state !== 'closed').flatMap((session) => (session.pullRequests ?? [])
        .filter((link) => (link.watched || this.deps.followsAll?.()) && !ended(link.state) && this.deps.forges.isOn(link.forge)).map((link) => ({ sessionId: session.id, link })));
      for (const { sessionId, link } of due) await this.pollOne(sessionId, link);
      await this.finishMerged();
    } finally {
      this.polling = false;
    }
  }

  /** Tidies the sessions that were at work when their pull request was merged, those that no longer are. */
  private async finishMerged() {
    const left = this.deps.sessions().filter((session) => session.state !== 'closed').flatMap((session) => (session.pullRequests ?? []).filter((link) => link.pilot?.finishing).map((link) => ({ sessionId: session.id, link })));
    for (const { sessionId, link } of left) {
      if (!await this.deps.pilot?.finishLater(sessionId, link)) continue;
      const links = this.session(sessionId)?.pullRequests ?? [];
      this.deps.setLinks(sessionId, links.map((each) => (each.url === link.url && each.pilot ? { ...each, pilot: { ...each.pilot, finishing: undefined } } : each)));
    }
  }

  /** `now`: read whatever its last failures, and unwatched too (it was just merged from the page). */
  private async pollOne(sessionId: string, link: PullRequestLink, now = false) {
    const failed = this.failures.get(link.url);
    if (!now && failed && failed.until > this.now()) return;
    let fresh: PullRequestRead;
    try {
      fresh = await this.deps.forges.read({ forge: link.forge, host: link.host }, link.repo, link.number);
      this.failures.delete(link.url);
    } catch (error) {
      // the last state stays; the next tries come later and later
      const count = (failed?.count ?? 0) + 1;
      this.failures.set(link.url, { count, until: this.now() + Math.min(PULL_REQUEST_POLL_MS * 2 ** count, MAX_BACKOFF_MS) });
      this.deps.log(`pull request ${link.url}: cannot read it`, error);
      return;
    }
    // unwatched or unlinked while it was read
    const links = this.session(sessionId)?.pullRequests ?? [];
    const before = links.find((each) => each.url === link.url);
    if (!before || ended(before.state) || (!now && !before.watched && !this.deps.followsAll?.())) return;
    const { checkRuns: _checkRuns, checksRunning: _checksRunning, conflicts: _conflicts, ...kept } = before;
    const after: PullRequestLink = { ...kept, ...fresh, url: before.url, watched: before.watched && !ended(fresh.state), checkedAt: this.now() };
    this.deps.setLinks(sessionId, links.map((each) => (each === before ? after : each)));
    if (!before.watched) return;
    const news = pullRequestNews(before, after);
    const piloted = !!this.deps.pilot?.drives(after);
    if (piloted) await this.pilotStep(sessionId, after);
    if (!news.length) return;
    const summary = st.forges.summary(after.number, after.repo, news.map((each) => st.forges.news[each]), after.url);
    if (!piloted && news.some((each) => WAKES.has(each))) {
      try {
        this.deps.wake(sessionId, st.forges.wake(summary));
      } catch (error) {
        this.deps.log(`pull request ${link.url}: cannot tell its session`, error);
      }
    }
    if (news.some((each) => FOR_THE_USER.has(each))) this.deps.notify(sessionId, st.forges.told(this.session(sessionId)?.name ?? '', summary));
  }

  /** What the pilot does after a read; its state is written back on the pull request as it is then. */
  private async pilotStep(sessionId: string, after: PullRequestLink) {
    const key = `${sessionId} ${after.url}`;
    if (this.stepping.has(key) && !ended(after.state)) return;
    this.stepping.add(key);
    let pilot: PullRequestLink['pilot'];
    try {
      pilot = await this.deps.pilot!.step(sessionId, this.session(sessionId)?.name ?? '', after);
    } catch (error) {
      this.deps.log(`pull request ${after.url}: the pilot failed`, error);
      return;
    } finally {
      this.stepping.delete(key);
    }
    const links = this.session(sessionId)?.pullRequests ?? [];
    const now = links.find((each) => each.url === after.url);
    if (!now || !pilot || JSON.stringify(now.pilot) === JSON.stringify(pilot)) return;
    this.deps.setLinks(sessionId, links.map((each) => (each === now ? { ...now, pilot: mergedPilot(pilot, after.pilot, now.pilot) } : each)));
  }
}

// ── sessions.json ──

const PULL_REQUEST_STATES: ReadonlySet<string> = new Set<PullRequestState>(['open', 'draft', 'merged', 'closed']);
const CHECKS_STATES: ReadonlySet<string> = new Set<ChecksState>(['none', 'pending', 'success', 'failure']);
const REVIEW_STATES: ReadonlySet<string> = new Set<ReviewState>(['approved', 'changes_requested', 'commented', 'none']);

/** The pull requests of a saved session, each checked; undefined when none is valid. */
export function parsePullRequestLinks(raw: unknown): PullRequestLink[] | undefined {
  const links = asArray(raw).filter(isJson).flatMap((item): PullRequestLink[] => {
    const forge = FORGES.find((each) => each === item.forge);
    const [host, repo, url, title, state, checks, review, base, head, headSha, changesAt] = [item.host, item.repo, item.url, item.title, item.state, item.checks, item.review, item.base, item.head, item.headSha, item.changesAt].map((value) => asString(value));
    const number = asNumber(item.number);
    if (!forge || !host || host.length > 300 || !isRepo(repo) || !Number.isInteger(number) || number < 1) return [];
    if (!parsePullRequestUrl(url) || url.length > 2000 || !PULL_REQUEST_STATES.has(state) || !CHECKS_STATES.has(checks) || !REVIEW_STATES.has(review)) return [];
    const pilot = parsePilotState(item.pilot);
    const preReview = parsePullRequestPreReview(item.preReview);
    return [{
      forge, host, repo, number, url, title: title.slice(0, 300), state: state as PullRequestState, ...branchesOf(base, head), checks: checks as ChecksState, review: review as ReviewState,
      ...(headSha ? { headSha: headSha.slice(0, 100) } : {}), ...(changesAt ? { changesAt: changesAt.slice(0, 100) } : {}),
      watched: item.watched === true, checkedAt: Math.max(0, asNumber(item.checkedAt)),
      ...checkRunsOf(asArray(item.checkRuns).filter(isJson).map((check) => ({ name: asString(check.name), state: asString(check.state), url: asString(check.url) }))),
      ...(item.conflicts === true ? { conflicts: true as const } : {}), ...(item.checksRunning === true ? { checksRunning: true as const } : {}),
      ...(item.crossRepository === true ? { crossRepository: true as const, ...(isRepo(asString(item.headRepo)) ? { headRepo: asString(item.headRepo) } : {}) } : {}),
      ...(pilot ? { pilot } : {}),
      ...(preReview ? { preReview } : {}),
    }];
  }).slice(-MAX_PULL_REQUESTS);
  return links.length ? links : undefined;
}
