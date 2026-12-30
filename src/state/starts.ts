// What a new session can start from besides the branch of its folder: a branch, a worktree already there, a pull request
// or an issue, as the launcher's menu lists them. The window's copy: native/core/src/state/list/starts.rs.
import type { FolderRepo, SessionOptions, StartItem, StartPoints } from '../../shared/protocol.ts';
import type { Ticket } from '../../shared/tickets.ts';

export type StartFrom =
  | { kind: 'branch'; branch: string }
  | { kind: 'worktree'; folder: string; branch: string }
  | { kind: 'pull'; number: number; title: string }
  | { kind: 'issue'; number: number; title: string; url: string };

export type StartKind = 'branches' | 'worktrees' | 'pulls' | 'issues';
export interface StartRow { id: string; name: string; hint: string; remote?: true; from: StartFrom }
export interface StartGroup { kind: StartKind; rows: StartRow[] }

const SHOWN: Record<StartKind, number> = { branches: 6, worktrees: 4, pulls: 5, issues: 5 };
const FOUND = 20;

/** The number of a pull request typed or pasted: "#12", "12", or its address in this repository. */
export function pullNumber(typed: string, repo: string | undefined): number | null {
  const plain = /^#?(\d{1,8})$/.exec(typed.trim());
  const address = /^https?:\/\/[^/]+\/(.+?)\/(?:pull|-\/merge_requests)\/(\d{1,8})(?:[/?#].*)?$/.exec(typed.trim());
  const number = Number(plain?.[1] ?? (address && repo && address[1].toLowerCase() === repo.toLowerCase() ? address[2] : 0));
  return number > 0 ? number : null;
}

export function startGroups(repo: FolderRepo, points: StartPoints | undefined, query: string): StartGroup[] {
  const wanted = query.trim().toLowerCase();
  const number = points?.repo ? pullNumber(query, points.repo) : null;
  const item = (kind: 'pull' | 'issue') => ({ number: id, title, url, author }: StartItem): StartRow => ({
    id: `${kind}-${id}`, name: `#${id} ${title}`, hint: author, from: kind === 'pull' ? { kind, number: id, title } : { kind, number: id, title, url },
  });
  const pulls = (points?.pulls ?? []).map(item('pull'));
  const isListed = [...(points?.pulls ?? []), ...(points?.issues ?? [])].some((each) => each.number === number);
  if (number && !isListed) pulls.unshift({ id: `pull-${number}`, name: `#${number}`, hint: '', from: { kind: 'pull', number, title: '' } });
  const all: Record<StartKind, StartRow[]> = {
    branches: [
      ...repo.branches.map((branch): StartRow => ({ id: `branch-${branch}`, name: branch, hint: '', from: { kind: 'branch', branch } })),
      ...(points?.remote ?? []).map((branch): StartRow => ({ id: `branch-${branch}`, name: branch, hint: '', remote: true, from: { kind: 'branch', branch } })),
    ],
    worktrees: (points?.worktrees ?? []).map(({ folder, branch }) => ({ id: `worktree-${folder}`, name: branch, hint: folder, from: { kind: 'worktree', folder, branch } })),
    pulls,
    issues: (points?.issues ?? []).map(item('issue')),
  };
  const fits = (row: StartRow) => !wanted || `${row.name} ${row.hint}`.toLowerCase().includes(wanted) || row.id === `pull-${number}` || row.id === `issue-${number}`;
  return (Object.keys(all) as StartKind[])
    .map((kind) => ({ kind, rows: all[kind].filter(fits).slice(0, wanted ? FOUND : SHOWN[kind]) }))
    .filter((group) => group.rows.length > 0);
}

/** The row of what was chosen; `base`: the branch a session starts from when nothing was. */
export function startId(from: StartFrom | null, base: string): string {
  if (from?.kind === 'worktree') return `worktree-${from.folder}`;
  if (from?.kind === 'pull' || from?.kind === 'issue') return `${from.kind}-${from.number}`;
  return `branch-${from?.branch ?? base}`;
}

export const issueTicket = (issue: { number: number; title: string; url: string }): Ticket => ({ key: `#${issue.number}`, title: issue.title, url: issue.url });

/** What the server is asked for, from what was chosen; `branch`: the one a session starts from when nothing was. */
export function isolateOf(from: StartFrom | null, branch: string): NonNullable<SessionOptions['isolate']> {
  if (from?.kind === 'worktree') return { worktree: from.folder };
  if (from?.kind === 'pull') return { pull: from.number };
  return from?.kind === 'branch' && from.branch !== branch ? { base: from.branch } : {};
}
