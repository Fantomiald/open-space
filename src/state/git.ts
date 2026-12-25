import { create } from 'zustand';
import { boardOf, checksState, stageOf, type GitAction, type GitFile, type GitOutcome, type GitRange, type GitRepo, type GitState, type PrAction, type PrDetail, type PrPilot, type PrStage, type PrThread } from '../../shared/git.ts';
import { machineOf } from '../../shared/machines.ts';
import type { ClientMessage, PullRequestLink, ServerMessage } from '../../shared/protocol.ts';

export type GitTab = 'changes' | 'pr';
export type FileSource = { kind: 'work' } | GitRange | { kind: 'pr'; url: string };
/** The file open in the reading view: where it comes from, its repository (empty for a pull request read from GitHub) and its path. */
export interface OpenFile { root: string; path: string; source: FileSource; line?: number }
export interface GitView { tab: GitTab; root: string | null; url: string | null; range: Exclude<FileSource, { kind: 'pr' }> }
export interface PrEntry { detail?: PrDetail; pilot: PrPilot; error?: string; reading?: boolean }

const VIEW: GitView = { tab: 'changes', root: null, url: null, range: { kind: 'work' } };

export const rangeKey = (source: FileSource) => (source.kind === 'pr' ? `pr ${source.url}` : 'sha' in source ? `${source.kind} ${source.sha}` : source.kind);
export const filesKey = (sessionId: string, root: string, source: FileSource) => `${sessionId} ${root} ${rangeKey(source)}`;
export const prKey = (sessionId: string, url: string) => `${sessionId} ${url}`;
export const pathKey = (root: string, path: string) => (root ? `${root}/${path}` : path);

let transport: (message: ClientMessage) => boolean = () => false;
export const setGitTransport = (send: (message: ClientMessage) => boolean) => { transport = send; };
const waiting = new Map<string, { machine: string | null; resolve: (outcome: GitOutcome) => void }>();
let last = 0;

interface GitStore {
  states: Readonly<Record<string, GitState>>;
  views: Readonly<Record<string, GitView>>;
  files: Readonly<Record<string, readonly GitFile[]>>;
  open: Readonly<Record<string, OpenFile>>;
  prs: Readonly<Record<string, PrEntry>>;
  /** files the user ticked or unticked against what is ticked by default */
  ticks: Readonly<Record<string, Readonly<Record<string, boolean>>>>;
  seen: Readonly<Record<string, readonly string[]>>;
  stale: Readonly<Record<string, number>>;
  /** what the user is writing, kept while they look elsewhere */
  drafts: Readonly<Record<string, string>>;
  read: (sessionId: string) => void;
  readFiles: (sessionId: string, root: string, source: FileSource) => void;
  readPr: (sessionId: string, url: string, known?: boolean) => void;
  act: (sessionId: string, action: GitAction) => Promise<GitOutcome>;
  actPr: (sessionId: string, url: string, action: PrAction) => Promise<GitOutcome>;
  show: (sessionId: string, view: Partial<GitView>) => void;
  openFile: (sessionId: string, file: OpenFile | null) => void;
  tick: (sessionId: string, key: string, on: boolean) => void;
  markSeen: (sessionId: string, key: string, on: boolean) => void;
  draft: (key: string, text: string | null) => void;
  receive: (message: ServerMessage) => void;
}

const ask = (sessionId: string, send: (id: string) => ClientMessage, offline: string): Promise<GitOutcome> => new Promise((resolve) => {
  const id = `g${Date.now().toString(36)}-${++last}`;
  waiting.set(id, { machine: machineOf(sessionId), resolve });
  if (transport(send(id))) return;
  waiting.delete(id);
  resolve({ ok: false, why: offline });
});

let offlineText = () => '';
export const setOfflineText = (text: () => string) => { offlineText = text; };

/** A connection lost, to this computer or to one `machine`: what was asked is not known to have been done. */
export function dropWaiting(machine?: string) {
  for (const [id, asked] of waiting) if (machine === undefined || asked.machine === machine) {
    waiting.delete(id);
    asked.resolve({ ok: false, why: offlineText() });
  }
}

export const useGit = create<GitStore>((set, get) => ({
  states: {}, views: {}, files: {}, open: {}, prs: {}, ticks: {}, seen: {}, stale: {}, drafts: {},
  read: (sessionId) => { transport({ t: 'git', sessionId }); },
  readFiles: (sessionId, root, source) => {
    if (source.kind === 'work') return;
    transport(source.kind === 'pr' ? { t: 'prFiles', sessionId, url: source.url } : { t: 'gitFiles', sessionId, root, range: source });
  },
  readPr: (sessionId, url, known = false) => { transport({ t: 'pr', sessionId, url, ...(known ? { known: true as const } : {}) }); },
  act: (sessionId, action) => ask(sessionId, (id) => ({ t: 'gitAct', sessionId, id, action }), offlineText()),
  actPr: (sessionId, url, action) => ask(sessionId, (id) => ({ t: 'prAct', sessionId, url, id, action }), offlineText()),
  show: (sessionId, view) => set((s) => ({ views: { ...s.views, [sessionId]: { ...VIEW, ...s.views[sessionId], ...view } } })),
  openFile: (sessionId, file) => set((s) => {
    const { [sessionId]: _closed, ...others } = s.open;
    return { open: file ? { ...others, [sessionId]: file } : others };
  }),
  tick: (sessionId, key, on) => set((s) => ({ ticks: { ...s.ticks, [sessionId]: { ...s.ticks[sessionId], [key]: on } } })),
  markSeen: (sessionId, key, on) => set((s) => {
    const others = (s.seen[sessionId] ?? []).filter((each) => each !== key);
    return { seen: { ...s.seen, [sessionId]: on ? [...others, key] : others } };
  }),
  draft: (key, text) => set((s) => {
    const { [key]: _before, ...others } = s.drafts;
    return { drafts: text === null ? others : { ...others, [key]: text } };
  }),
  receive: (message) => {
    switch (message.t) {
      case 'git': set((s) => ({ states: { ...s.states, [message.sessionId]: message.state } })); break;
      case 'gitStale': set((s) => ({ stale: { ...s.stale, [message.sessionId]: (s.stale[message.sessionId] ?? 0) + 1 } })); break;
      case 'gitFiles': set((s) => ({ files: { ...s.files, [filesKey(message.sessionId, message.root, message.range)]: message.files } })); break;
      case 'prFiles': set((s) => ({ files: { ...s.files, [filesKey(message.sessionId, '', { kind: 'pr', url: message.url })]: message.files } })); break;
      case 'pr': {
        const key = prKey(message.sessionId, message.url), before = get().prs[key];
        set((s) => ({ prs: { ...s.prs, [key]: { detail: message.detail ?? before?.detail, pilot: message.pilot, ...(message.error ? { error: message.error } : {}) } } }));
        break;
      }
      case 'gitDone': {
        const asked = waiting.get(message.id);
        // an answer counts from the computer asked only
        if (!asked || asked.machine !== (message.machine ?? null)) break;
        waiting.delete(message.id);
        asked.resolve(message.outcome);
        break;
      }
      default:
    }
  },
}));

export const viewOf = (views: Readonly<Record<string, GitView>>, sessionId: string): GitView => views[sessionId] ?? VIEW;

/** The pull request read of a session whose branch is checked out at `root`. */
export const entryAt = (prs: Readonly<Record<string, PrEntry>>, sessionId: string, root: string): PrEntry | undefined =>
  Object.entries(prs).find(([key, entry]) => key.startsWith(`${sessionId} `) && entry.detail?.root === root && entry.detail.state !== 'merged' && entry.detail.state !== 'closed')?.[1];

export interface GitPlace { key: string; name: string; repo?: GitRepo; link?: PullRequestLink }

export const repoNameOf = ({ name, repo, link }: GitPlace) => (repo?.remote?.repo ?? link?.repo)?.split('/').at(-1) ?? name;

const samePlace = (repo: GitRepo, link: PullRequestLink) => !!repo.remote && link.host === repo.remote.host && link.repo.toLowerCase() === repo.remote.repo.toLowerCase() && link.head === repo.branch;

/** What the panel can show: each repository with its branch's pull request, then the pull requests whose branch is not here. */
export function placesOf(repos: readonly GitRepo[], links: readonly PullRequestLink[]): GitPlace[] {
  const taken = new Set<string>();
  const here = repos.map((repo): GitPlace => {
    const link = links.findLast((each) => samePlace(repo, each));
    if (link) taken.add(link.url);
    return { key: repo.root, name: repo.name, repo, ...(link ? { link } : {}) };
  });
  const elsewhere = links.filter((link) => !taken.has(link.url) && link.state !== 'merged' && link.state !== 'closed').map((link): GitPlace => ({ key: link.url, name: `#${link.number}`, link }));
  return [...here, ...elsewhere];
}

export type Tone = 'bad' | 'warn' | 'good' | 'work' | 'done' | 'idle';
const STAGE_TONES: Record<PrStage, Tone> = { merged: 'done', closed: 'idle', pushing: 'work', fixing: 'work', ready: 'warn', decide: 'warn', broken: 'bad', comments: 'warn', draft: 'idle', checking: 'work', waiting: 'idle', mergeable: 'good' };

/** The colour a pull request shows in, from its detail once read, from its link before. */
export function toneOf(link: PullRequestLink, entry: PrEntry | undefined): Tone {
  if (entry?.detail && !entry.detail.mine && entry.detail.state === 'open') return 'warn';
  if (entry?.detail) return STAGE_TONES[stageOf(entry.detail, entry.pilot)];
  if (link.state === 'merged') return 'done';
  if (link.state === 'closed' || link.state === 'draft') return 'idle';
  if (link.checks === 'failure') return 'bad';
  if (link.review === 'changes_requested') return 'warn';
  return link.checks === 'pending' ? 'work' : link.checks === 'success' && link.review === 'approved' ? 'good' : 'idle';
}

/** Whether a file goes in the commit: the session's own unless unticked, another's only once ticked. */
export const isTicked = (ticks: Readonly<Record<string, boolean>> | undefined, root: string, file: GitFile) => ticks?.[pathKey(root, file.path)] ?? (file.mine && file.status !== 'conflict');

export interface Batch { repo: GitRepo; files: string[] }
/** What the commit button takes, repository by repository. */
export const batchesOf = (repos: readonly GitRepo[], ticks: Readonly<Record<string, boolean>> | undefined): Batch[] =>
  repos.map((repo) => ({ repo, files: repo.files.filter((file) => isTicked(ticks, repo.root, file)).map((file) => file.path) })).filter(({ repo, files }) => files.length > 0 || (!!repo.operation && !repo.files.some((file) => file.status === 'conflict')));

export const countsOf = (files: readonly GitFile[]) => files.reduce((sum, file) => ({ added: sum.added + file.added, removed: sum.removed + file.removed }), { added: 0, removed: 0 });

/** The first sentence of a comment, without its Markdown, for a title. */
export function firstWords(body: string, max = 110): string {
  const bold = /\*\*([^*\n]{8,140})\*\*/.exec(body.replace(/```[\s\S]*?(```|$)/g, ''))?.[1];
  const plain = (bold ?? body).replace(/<!--[\s\S]*?-->/g, '').replace(/<[^>]+>/g, '').replace(/```[\s\S]*?(```|$)/g, '').split('\n')
    .map((line) => line.replace(/^[\s>#*-]+/, '').replace(/[*_`]/g, '').replace(/!?\[([^\]]*)\]\([^)]*\)/g, '$1').trim()).find((line) => /[\p{L}\p{N}]/u.test(line)) ?? '';
  const sentence = /^.{12,}?[.!?](?=\s|$)/.exec(plain)?.[0] ?? plain;
  return sentence.length > max ? `${sentence.slice(0, max).replace(/\s+\S*$/, '')}…` : sentence;
}

export const threadsAt = (threads: readonly PrThread[], path: string, side: 'old' | 'new', line: number) => threads.filter((thread) => thread.path === path && thread.side === side && thread.line === line);

export function checksCount(detail: PrDetail) {
  const counted = detail.checks.filter((check) => check.state !== 'skipped');
  return { state: checksState(detail.checks), total: counted.length, failed: counted.filter((check) => check.state === 'failure').length, passed: counted.filter((check) => check.state === 'success').length };
}

/** The answers ready to leave with a fix: the session's, those of the comments it leaves included, with what the user wrote over them. */
export function repliesOf(detail: PrDetail, pilot: PrPilot, drafts: Readonly<Record<string, string>>): { thread: PrThread; text: string }[] {
  const board = boardOf(detail, pilot);
  return detail.threads.flatMap((thread) => {
    if (thread.resolved || board.done.some((point) => point.id === thread.id)) return [];
    const verdict = pilot.verdicts[thread.id], ready = pilot.fix?.replies[thread.id] ?? (verdict?.verdict === 'leave' ? verdict.reply : undefined);
    const text = drafts[replyKey(detail.url, thread.id)] ?? ready;
    return text === undefined ? [] : [{ thread, text }];
  });
}
export const replyKey = (url: string, id: string) => `reply ${url} ${id}`;
