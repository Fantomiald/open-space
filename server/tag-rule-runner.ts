import { randomBytes } from 'node:crypto';
import type { SessionInfo } from '../shared/protocol.ts';
import { addSection, NO_SECTIONS, placeSession, type ListSections } from '../shared/list-sections.ts';
import { foldTag } from '../shared/tags.ts';
import { ruleOutcome, runStateOf, sameTags, type TagRules } from '../shared/tag-rules.ts';

export interface TagRuleRunnerDeps {
  rules: () => TagRules | undefined;
  sessions: () => SessionInfo[];
  setTags: (sessionId: string, tags: string[]) => void;
  sections: () => ListSections | undefined;
  saveSections: (sections: ListSections) => Promise<void>;
  relative: (folder: string) => string;
  log: (message: string, error?: unknown) => void;
}

const factsOf = (info: SessionInfo) => JSON.stringify([
  info.repo, info.title, info.name, info.firstMessage, info.worktree?.branch, runStateOf(info), info.manual,
  info.pullRequests?.map((link) => [link.state, link.review, link.base, link.head]),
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
    if (info.team) return;
    const facts = factsOf(info);
    if (this.seen.get(info.id) === facts) return;
    this.seen.set(info.id, facts);
    queueMicrotask(() => this.apply(info.id));
  }

  forget(sessionId: string) { this.seen.delete(sessionId); }

  all() {
    this.seen.clear();
    for (const info of this.deps.sessions()) this.consider(info);
  }

  private apply(sessionId: string) {
    const rules = this.deps.rules();
    const info = this.deps.sessions().find((each) => each.id === sessionId);
    if (!rules || !info || (!rules.rules.length && !rules.status)) return;
    const outcome = ruleOutcome(rules, info, info.tags ?? [], this.deps.relative);
    if (!info.manual?.tags && !sameTags(outcome.tags, info.tags)) this.deps.setTags(info.id, outcome.tags);
    const section = outcome.section;
    if (section && !info.manual?.section) this.file(info.id, section);
  }

  private file(sessionId: string, name: string) {
    this.filing = this.filing.then(async () => {
      const current = this.deps.sections() ?? NO_SECTIONS;
      let target = current.sections.find((section) => foldTag(section.name) === foldTag(name));
      let next = current;
      if (!target) {
        next = addSection(current, randomBytes(4).toString('hex'), name);
        target = next.sections.find((section) => foldTag(section.name) === foldTag(name));
        if (!target) return;
      }
      if (next.placed[sessionId] === target.id && next === current) return;
      await this.deps.saveSections(placeSession(next, sessionId, target.id));
    }).catch((error: unknown) => this.deps.log('cannot file a session by its rules', error));
  }
}
