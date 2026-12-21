import { randomBytes } from 'node:crypto';
import type { SessionInfo } from '../shared/protocol.ts';
import { addSection, NO_SECTIONS, placeRun, placeSession, runKey, type ListSections } from '../shared/list-sections.ts';
import { foldTag } from '../shared/tags.ts';
import { ruleOutcome, runStateOf, sameTags, type RuleSubject, type TagRules } from '../shared/tag-rules.ts';
import type { TeamRun } from '../shared/teams.ts';

export interface TagRuleRunnerDeps {
  rules: () => TagRules | undefined;
  sessions: () => SessionInfo[];
  setTags: (sessionId: string, tags: string[]) => void;
  runs?: () => readonly TeamRun[];
  setRunTags?: (runId: string, tags: string[]) => void;
  sections: () => ListSections | undefined;
  saveSections: (sections: ListSections) => Promise<void>;
  relative: (folder: string) => string;
  log: (message: string, error?: unknown) => void;
}

const factsOf = (info: SessionInfo) => JSON.stringify([
  info.repo, info.title, info.name, info.firstMessage, info.worktree?.branch, runStateOf(info), info.manual,
  info.pullRequests?.map((link) => [link.state, link.review, link.base, link.head]),
]);

const RUN_STATES: SessionInfo['state'][] = ['work', 'starting', 'perm', 'wait'];

export function runSubject(run: TeamRun, sessions: readonly SessionInfo[]): RuleSubject {
  const members = sessions.filter((each) => each.team?.runId === run.id && each.state !== 'closed');
  const coded = members.find((each) => each.repo) ?? members.find((each) => each.worktree);
  const state = RUN_STATES.find((wanted) => members.some((each) => each.state === wanted && !each.resting)) ?? 'done';
  return {
    name: run.teamName, title: run.teamName, firstMessage: run.task, state, resting: !!run.ended || state === 'done',
    ...(coded?.repo ? { repo: coded.repo } : {}), ...(coded?.worktree ? { worktree: coded.worktree } : {}),
    pullRequests: members.flatMap((each) => each.pullRequests ?? []), ...(run.manual ? { manual: run.manual } : {}),
  };
}

const runFactsOf = (run: TeamRun, subject: RuleSubject) => JSON.stringify([
  subject.repo, run.teamName, run.task, subject.worktree?.branch, runStateOf(subject), run.manual,
  subject.pullRequests?.map((link) => [link.state, link.review, link.base, link.head]),
]);

export const usesPullRequests = (rules: TagRules | undefined) =>
  !!rules && ((rules.status?.on ?? false) || rules.rules.some((rule) => rule.on && rule.when.some((condition) => condition.kind === 'pr')));

export class TagRuleRunner {
  private readonly deps: TagRuleRunnerDeps;
  private readonly seen = new Map<string, string>();
  private filing: Promise<void> = Promise.resolve();

  constructor(deps: TagRuleRunnerDeps) {
    this.deps = deps;
  }

  consider(info: SessionInfo) {
    if (info.team) { this.considerRun(info.team.runId); return; }
    const facts = factsOf(info);
    if (this.seen.get(info.id) === facts) return;
    this.seen.set(info.id, facts);
    queueMicrotask(() => this.apply(info.id));
  }

  considerRun(runId: string) {
    const run = this.deps.runs?.().find((each) => each.id === runId);
    if (!run) return;
    const facts = runFactsOf(run, runSubject(run, this.deps.sessions()));
    if (this.seen.get(runKey(runId)) === facts) return;
    this.seen.set(runKey(runId), facts);
    queueMicrotask(() => this.applyRun(runId));
  }

  forget(sessionId: string) { this.seen.delete(sessionId); }

  all() {
    this.seen.clear();
    for (const info of this.deps.sessions()) this.consider(info);
    for (const run of this.deps.runs?.() ?? []) this.considerRun(run.id);
  }

  private applyRun(runId: string) {
    const rules = this.deps.rules();
    const run = this.deps.runs?.().find((each) => each.id === runId);
    if (!rules || !run || run.ended || (!rules.rules.length && !rules.status)) return;
    const sessions = this.deps.sessions();
    const outcome = ruleOutcome(rules, runSubject(run, sessions), run.tags ?? [], this.deps.relative);
    if (!sameTags(outcome.tags, run.tags)) this.deps.setRunTags?.(run.id, outcome.tags);
    const members = sessions.filter((each) => each.team?.runId === run.id).map((each) => each.id);
    if (outcome.section && !run.manual?.section) this.file(runKey(run.id), outcome.section, (current, section) => placeRun(current, run.id, members, section));
  }

  private apply(sessionId: string) {
    const rules = this.deps.rules();
    const info = this.deps.sessions().find((each) => each.id === sessionId);
    if (!rules || !info || (!rules.rules.length && !rules.status)) return;
    const outcome = ruleOutcome(rules, info, info.tags ?? [], this.deps.relative);
    if (!sameTags(outcome.tags, info.tags)) this.deps.setTags(info.id, outcome.tags);
    const section = outcome.section;
    if (section && !info.manual?.section) this.file(info.id, section, (current, target) => placeSession(current, sessionId, target));
  }

  private file(key: string, name: string, place: (current: ListSections, section: string) => ListSections) {
    this.filing = this.filing.then(async () => {
      const current = this.deps.sections() ?? NO_SECTIONS;
      let target = current.sections.find((section) => foldTag(section.name) === foldTag(name));
      let next = current;
      if (!target) {
        next = addSection(current, randomBytes(4).toString('hex'), name);
        target = next.sections.find((section) => foldTag(section.name) === foldTag(name));
        if (!target) return;
      }
      if (next.placed[key] === target.id && next === current) return;
      await this.deps.saveSections(place(next, target.id));
    }).catch((error: unknown) => this.deps.log('cannot file a session by its rules', error));
  }
}
