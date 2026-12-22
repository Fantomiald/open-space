// What a session's Pull request panel shows (src/command/PullRequestPanel.tsx): where its pull request stands, and its
// pilot (shared/pilot.ts) as the settings and its repository's rule make it. Pure, tested without a DOM.
import { DEFAULT_PILOT_PREFERENCES, initialPilot, pilotLimits, pilotPublishes, pilotRule, type PilotPreferences, type PilotPublish, type PilotRepoRule, type PilotState } from '../../shared/pilot.ts';
import type { PullRequestLink } from '../../shared/protocol.ts';

/** Where a pull request stands, the most pressing first: ended, then what blocks it, then ready to merge. */
export type PullRequestStatus = 'merged' | 'closed' | 'draft' | 'conflicts' | 'failing' | 'changes' | 'running' | 'ready' | 'review';

export function pullRequestStatus(link: Pick<PullRequestLink, 'state' | 'checks' | 'review' | 'conflicts'>): PullRequestStatus {
  if (link.state === 'merged' || link.state === 'closed') return link.state;
  if (link.state === 'draft') return 'draft';
  if (link.conflicts) return 'conflicts';
  if (link.checks === 'failure') return 'failing';
  if (link.review === 'changes_requested') return 'changes';
  if (link.checks === 'pending') return 'running';
  return link.review === 'approved' ? 'ready' : 'review';
}

/** Why the pilot cannot drive a pull request: its repository is set to never, it is not on GitHub, or it is over. */
export type PilotBlock = 'never' | 'forge' | 'ended';

export interface PilotView {
  rule: PilotRepoRule;
  /** the pull request's pilot, or what it would start from */
  state: PilotState;
  block: PilotBlock | null;
  attempts: { used: number; max: number };
  spend: { used: number; max: number };
  beyond: PilotPreferences['beyond'];
  /** whether a woken session pushes and answers by itself on this repository, or asks first */
  publish: PilotPublish;
}

/** The pilot of a pull request as its panel shows it; settings missing (an older server): the defaults. */
export function pilotView(link: PullRequestLink, preferences: PilotPreferences | undefined): PilotView {
  const settings = preferences ?? DEFAULT_PILOT_PREFERENCES;
  const rule = pilotRule(settings, link.repo);
  const state = link.pilot ?? { ...initialPilot(settings, link.repo), on: false };
  const block: PilotBlock | null = link.forge !== 'github' ? 'forge' : rule === 'never' ? 'never' : link.state === 'merged' || link.state === 'closed' ? 'ended' : null;
  const limits = pilotLimits(settings, state);
  return {
    rule, state: block === 'never' ? { ...state, on: false } : state, block,
    attempts: { used: state.attempts, max: limits.attempts }, spend: { used: state.costUsd, max: limits.budget }, beyond: settings.beyond, publish: pilotPublishes(settings, link.repo) ? 'auto' : 'ask',
  };
}

/** The repositories the settings list a rule for: those with one, and those of the linked pull requests. */
export function pilotRepos(preferences: PilotPreferences, linked: readonly Pick<PullRequestLink, 'forge' | 'repo'>[]): string[] {
  const fromLinks = linked.filter((link) => link.forge === 'github').map((link) => link.repo.toLowerCase());
  return [...new Set([...Object.keys(preferences.repos), ...fromLinks])];
}
