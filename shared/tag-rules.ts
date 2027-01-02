import { foldTag, hasTag, MAX_TAG, withoutTag, withTags, type TagsByHand } from './tags.ts';
import { sectionName } from './list-sections.ts';
import type { PullRequestState, ReviewState, SessionState } from './protocol.ts';

export const RULE_PR_STATES = ['open', 'draft', 'approved', 'changes', 'merged', 'shipped', 'closed', 'none'] as const;
export type RulePrState = (typeof RULE_PR_STATES)[number];
export const RULE_PR_TARGETS = ['any', 'main', 'staging'] as const;
export type RulePrTarget = string;
export const RULE_RUN_STATES = ['working', 'waiting', 'idle'] as const;
export type RuleRunState = (typeof RULE_RUN_STATES)[number];
export const RULE_TEXT_FIELDS = ['title', 'branch', 'message'] as const;
export type RuleTextField = (typeof RULE_TEXT_FIELDS)[number];
export const RULE_CONDITION_KINDS = ['repo', 'text', 'pr', 'run'] as const;
export type RuleConditionKind = (typeof RULE_CONDITION_KINDS)[number];
export const RULE_ACTION_KINDS = ['add', 'remove', 'section'] as const;
export type RuleActionKind = (typeof RULE_ACTION_KINDS)[number];

export type RuleCondition =
  | { kind: 'repo'; repos: string[] }
  | { kind: 'text'; text: string; fields: RuleTextField[] }
  | { kind: 'pr'; state: RulePrState; target: RulePrTarget }
  | { kind: 'run'; state: RuleRunState };
export interface RuleAction { kind: RuleActionKind; value: string }
export interface TagRule { id: string; on: boolean; when: RuleCondition[]; actions: RuleAction[] }
export interface StatusGroup { on: boolean; repos: string[]; rows: TagRule[] }
export interface TagRules { rules: TagRule[]; status?: StatusGroup }

export interface CodeRepo { root: string; main: string; branch?: string }
export interface RulePullRequest { state: PullRequestState; review: ReviewState; base?: string; head?: string; shipped?: boolean }
export interface RuleSubject {
  name: string;
  title?: string;
  firstMessage?: string;
  repo?: CodeRepo;
  worktree?: { branch: string };
  pullRequests?: readonly RulePullRequest[];
  state: SessionState;
  resting?: boolean;
  manual?: { tags?: true; section?: true } & TagsByHand;
}

export const MAX_RULES = 50;
export const MAX_RULE_CONDITIONS = 8;
export const MAX_RULE_ACTIONS = 8;
export const MAX_RULE_REPOS = 30;
export const MAX_RULE_TEXT = 80;
export const MAX_BRANCH = 200;
const MAX_REPO_PATH = 500;
export const NO_RULES: TagRules = { rules: [] };

const isObject = (value: unknown): value is Record<string, unknown> => !!value && typeof value === 'object' && !Array.isArray(value);
const oneOf = <T extends string>(list: readonly T[], value: unknown, fallback: T): T => (list.includes(value as T) ? (value as T) : fallback);
export const ruleId = () => Math.random().toString(36).slice(2, 10);

function parseCondition(raw: unknown): RuleCondition | null {
  if (!isObject(raw)) return null;
  if (raw.kind === 'repo') {
    const repos = [...new Set((Array.isArray(raw.repos) ? raw.repos : []).filter((each): each is string => typeof each === 'string').map((each) => each.trim()).filter((each) => each && each.length <= MAX_REPO_PATH && !each.includes('\0')))].slice(0, MAX_RULE_REPOS);
    return repos.length ? { kind: 'repo', repos } : null;
  }
  if (raw.kind === 'text') {
    const text = typeof raw.text === 'string' ? raw.text.trim().slice(0, MAX_RULE_TEXT) : '';
    const fields = RULE_TEXT_FIELDS.filter((field) => Array.isArray(raw.fields) && raw.fields.includes(field));
    return text ? { kind: 'text', text, fields: fields.length ? fields : [...RULE_TEXT_FIELDS] } : null;
  }
  if (raw.kind === 'pr') return { kind: 'pr', state: oneOf(RULE_PR_STATES, raw.state, 'open'), target: (typeof raw.target === 'string' && raw.target.trim().slice(0, MAX_BRANCH)) || 'any' };
  if (raw.kind === 'run') return { kind: 'run', state: oneOf(RULE_RUN_STATES, raw.state, 'working') };
  return null;
}

function parseAction(raw: unknown): RuleAction | null {
  if (!isObject(raw) || typeof raw.value !== 'string') return null;
  const kind = RULE_ACTION_KINDS.find((each) => each === raw.kind);
  if (!kind) return null;
  const value = kind === 'section' ? sectionName(raw.value) : raw.value.replace(/,/g, ' ').trim().slice(0, MAX_TAG);
  return value ? { kind, value } : null;
}

export function parseRule(raw: unknown, taken: Set<string> = new Set()): TagRule | null {
  if (!isObject(raw)) return null;
  const when = (Array.isArray(raw.when) ? raw.when : []).map(parseCondition).filter((each): each is RuleCondition => !!each).slice(0, MAX_RULE_CONDITIONS);
  const actions = (Array.isArray(raw.actions) ? raw.actions : []).map(parseAction).filter((each): each is RuleAction => !!each).slice(0, MAX_RULE_ACTIONS);
  if (!when.length || !actions.length) return null;
  const given = typeof raw.id === 'string' && /^[\w-]{1,40}$/.test(raw.id) && !taken.has(raw.id) ? raw.id : ruleId();
  taken.add(given);
  return { id: given, on: raw.on !== false, when, actions };
}

const parseRules = (raw: unknown, taken: Set<string>) => (Array.isArray(raw) ? raw : []).map((each) => parseRule(each, taken)).filter((each): each is TagRule => !!each).slice(0, MAX_RULES);

export function parseTagRules(raw: unknown): TagRules | undefined {
  if (!isObject(raw)) return undefined;
  const taken = new Set<string>();
  const rules = parseRules(raw.rules, taken);
  const status = isObject(raw.status) ? parseRules(raw.status.rows, taken) : [];
  const repos = isObject(raw.status) ? parseCondition({ kind: 'repo', repos: raw.status.repos }) : null;
  return {
    rules,
    ...(status.length && isObject(raw.status) ? { status: { on: raw.status.on !== false, repos: repos?.kind === 'repo' ? repos.repos : [], rows: status } } : {}),
  };
}

export const STATUS_TAGS = { main: 'To MEP', staging: 'To staging', shipped: 'Done', none: 'In progress' } as const;

export function statusRows(withSections: boolean): TagRule[] {
  const row = (condition: RuleCondition, name: string): TagRule => ({
    id: ruleId(), on: true, when: [condition], actions: [{ kind: 'add', value: name }, ...(withSections ? [{ kind: 'section' as const, value: name }] : [])],
  });
  return [
    row({ kind: 'pr', state: 'open', target: 'main' }, STATUS_TAGS.main),
    row({ kind: 'pr', state: 'open', target: 'staging' }, STATUS_TAGS.staging),
    row({ kind: 'pr', state: 'shipped', target: 'any' }, STATUS_TAGS.shipped),
    row({ kind: 'pr', state: 'none', target: 'any' }, STATUS_TAGS.none),
  ];
}

export const homeRelativePath = (home: string) => (folder: string) => (home && (folder === home || folder.startsWith(`${home}/`)) ? `~${folder.slice(home.length)}` : folder);

const escaped = (text: string) => text.replace(/[.+?^${}()|[\]\\]/g, '\\$&');

export function repoMatches(entry: string, repo: CodeRepo | undefined, relative: (folder: string) => string = (folder) => folder): boolean {
  if (!repo) return false;
  const paths = [repo.root, repo.main].flatMap((folder) => [folder, relative(folder)]);
  const clean = entry.trim().replace(/\/+$/, '');
  if (!clean) return false;
  if (clean.includes('*')) {
    const pattern = new RegExp(`^${escaped(clean).replace(/\*/g, '[^/]*')}(?:/.*)?$`);
    return paths.some((folder) => pattern.test(folder));
  }
  return paths.some((folder) => folder === clean || folder.startsWith(`${clean}/`));
}

export const branchOf = (subject: RuleSubject) => subject.repo?.branch || subject.pullRequests?.at(-1)?.head || subject.worktree?.branch || '';

export function runStateOf(subject: RuleSubject): RuleRunState {
  if (subject.resting) return 'idle';
  if (subject.state === 'starting' || subject.state === 'work') return 'working';
  return subject.state === 'perm' || subject.state === 'wait' ? 'waiting' : 'idle';
}

const isProduction = (branch: string) => branch === 'main' || branch === 'master';
const isShipped = (request: RulePullRequest) => request.state === 'merged' && (!!request.shipped || !request.base || isProduction(request.base));

const progressOf = (request: RulePullRequest) => (request.state === 'closed' ? 3 : isShipped(request) ? 2 : request.state === 'merged' ? 1 : 0);

const decidingOf = (requests: readonly RulePullRequest[] = []) =>
  requests.reduce<RulePullRequest | undefined>((found, each) => (found && progressOf(found) < progressOf(each) ? found : each), undefined);

function prMatches(condition: Extract<RuleCondition, { kind: 'pr' }>, subject: RuleSubject): boolean {
  const latest = decidingOf(subject.pullRequests);
  if (condition.state === 'none') return !!subject.repo && !latest;
  if (!latest) return false;
  if (condition.state === 'shipped') return isShipped(latest);
  const base = latest.base ?? '';
  if (condition.target !== 'any' && !(condition.target === 'main' ? isProduction(base) : base === condition.target)) return false;
  const open = latest.state === 'open' || latest.state === 'draft';
  if (condition.state === 'open') return open;
  if (condition.state === 'approved') return open && latest.review === 'approved';
  if (condition.state === 'changes') return open && latest.review === 'changes_requested';
  return latest.state === condition.state;
}

function textOf(subject: RuleSubject, field: RuleTextField): string {
  if (field === 'title') return `${subject.title ?? ''} ${subject.name}`;
  if (field === 'message') return subject.firstMessage ?? '';
  return branchOf(subject);
}

export function conditionMatches(condition: RuleCondition, subject: RuleSubject, relative?: (folder: string) => string): boolean {
  if (condition.kind === 'repo') return condition.repos.some((entry) => repoMatches(entry, subject.repo, relative));
  if (condition.kind === 'text') {
    const wanted = condition.text.toLocaleLowerCase();
    return !!wanted && condition.fields.some((field) => textOf(subject, field).toLocaleLowerCase().includes(wanted));
  }
  if (condition.kind === 'pr') return prMatches(condition, subject);
  return runStateOf(subject) === condition.state;
}

export const ruleMatches = (rule: Pick<TagRule, 'when'>, subject: RuleSubject, relative?: (folder: string) => string) =>
  rule.when.length > 0 && rule.when.every((condition) => conditionMatches(condition, subject, relative));

export function statusRowOf(group: StatusGroup | undefined, subject: RuleSubject, relative?: (folder: string) => string): TagRule | undefined {
  if (!group?.on) return undefined;
  if (group.repos.length && !group.repos.some((entry) => repoMatches(entry, subject.repo, relative))) return undefined;
  return group.rows.find((row) => row.on && ruleMatches(row, subject, relative));
}

const heldByHand = (action: RuleAction, subject: RuleSubject) =>
  (action.kind === 'add' && hasTag(subject.manual?.removed, action.value)) || (action.kind === 'remove' && hasTag(subject.manual?.added, action.value));

export interface RuleOutcome { tags: string[]; section?: string }

export function ruleOutcome(rules: TagRules, subject: RuleSubject, tags: readonly string[], relative?: (folder: string) => string): RuleOutcome {
  let next = [...tags];
  let section: string | undefined;
  const apply = (actions: readonly RuleAction[]) => {
    for (const action of actions) {
      if (heldByHand(action, subject)) continue;
      if (action.kind === 'add') next = withTags(next, action.value);
      else if (action.kind === 'remove') next = withoutTag(next, action.value);
      else section ??= action.value;
    }
  };
  const row = statusRowOf(rules.status, subject, relative);
  if (row && rules.status) {
    const kept = new Set(row.actions.filter((action) => action.kind === 'add').map((action) => foldTag(action.value)));
    for (const other of rules.status.rows) {
      for (const action of other.actions) if (action.kind === 'add' && !kept.has(foldTag(action.value)) && !hasTag(subject.manual?.added, action.value)) next = withoutTag(next, action.value);
    }
    apply(row.actions);
  }
  for (const rule of rules.rules) if (rule.on && ruleMatches(rule, subject, relative)) apply(rule.actions);
  return { tags: next, ...(section ? { section } : {}) };
}

export const sameTags = (a: readonly string[] = [], b: readonly string[] = []) => a.length === b.length && a.every((tag, index) => tag === b[index]);

const givesSection = (rule: Pick<TagRule, 'actions'>) => rule.actions.some((action) => action.kind === 'section');

export function ruleReach(rules: TagRules, rule: Pick<TagRule, 'when' | 'actions'> & { id?: string }, subject: RuleSubject, relative?: (folder: string) => string): 'yes' | 'manual' | 'above' | 'no' {
  if (!ruleMatches(rule, subject, relative)) return 'no';
  if (rule.actions.some((action) => action.kind !== 'section' && !heldByHand(action, subject))) return 'yes';
  if (!givesSection(rule) || subject.manual?.section) return 'manual';
  const at = rules.rules.findIndex((each) => each.id === rule.id);
  const higher = rules.rules.slice(0, at < 0 ? rules.rules.length : at);
  const status = statusRowOf(rules.status, subject, relative);
  const taken = (status && givesSection(status)) || higher.some((each) => each.on && givesSection(each) && ruleMatches(each, subject, relative));
  return taken ? 'above' : 'yes';
}

export interface SeenRepo { main: string; count: number; copies: number }
export interface SeenFolder { folder: string; count: number; repos: SeenRepo[] }

const parentOf = (folder: string) => folder.slice(0, Math.max(folder.lastIndexOf('/'), 0)) || '/';

export function seenRepos(subjects: readonly Pick<RuleSubject, 'repo'>[]): SeenFolder[] {
  const repos = new Map<string, { count: number; roots: Set<string> }>();
  for (const { repo } of subjects) {
    if (!repo) continue;
    const found = repos.get(repo.main) ?? { count: 0, roots: new Set<string>() };
    found.count += 1;
    if (repo.root !== repo.main) found.roots.add(repo.root);
    repos.set(repo.main, found);
  }
  const folders = new Map<string, SeenRepo[]>();
  for (const [main, { count, roots }] of repos) folders.set(parentOf(main), [...(folders.get(parentOf(main)) ?? []), { main, count, copies: roots.size }]);
  return [...folders].map(([folder, list]) => ({ folder, count: list.reduce((sum, repo) => sum + repo.count, 0), repos: list.sort((a, b) => a.main.localeCompare(b.main)) }))
    .sort((a, b) => a.folder.localeCompare(b.folder));
}
