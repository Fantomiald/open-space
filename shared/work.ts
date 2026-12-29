import type { ChecksState, Forge, PullRequestState, ReviewState } from './protocol.ts';

/** The lists of the page: to review, the user's own pull requests, the issues given to them or theirs. */
export const WORK_LISTS = ['review', 'mine', 'issues'] as const;
export type WorkList = (typeof WORK_LISTS)[number];

/** A pull request or an issue that waits for the user on a forge, whatever its repository; `folder`: where that one is on this computer. */
export interface WorkItem {
  forge: Forge;
  host: string;
  repo: string;
  number: number;
  kind: 'pull' | 'issue';
  lists: WorkList[];
  title: string;
  url: string;
  author: string;
  state: PullRequestState;
  branch?: string;
  base?: string;
  added: number;
  removed: number;
  files: number;
  checks: ChecksState;
  review: ReviewState;
  conflicts: boolean;
  comments: number;
  labels: { name: string; color: string }[];
  body: string;
  updatedAt: number;
  folder?: string;
}

export interface WorkFailure { forge: Forge; host: string; why: string }
