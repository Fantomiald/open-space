// Turns a session's event log into the thread shown in the detail panel. Pure function.
import { isSubagentHandback, subagentName } from '../../shared/activity.ts';
import type { BranchNews, FileDiff, GeneratedPicture, ImageFailure, LoggedEvent, PlanItem, ResultInfo, SentFile, SessionInfo, ToolOutput, UploadedFile, WorkerCli } from '../../shared/protocol.ts';
import { visibleEvents } from '../../shared/cuts.ts';
import { t } from '../i18n/index.ts';
import { fileUrl, machineOf } from './machines.ts';
import { resultVersions } from './result-versions.ts';

export interface DrawnPicture { file: SentFile; generated: GeneratedPicture }
export interface ImageRun { by: WorkerCli; drawing: boolean; failures: ImageFailure[]; pictures: DrawnPicture[] }

/** `agent`: the sub-agent that said or did it (its id), null for the session's own agent; `author` is its name. */
export type FeedItem =
  /** images: the pictures sent with the message, by name under /attachments/ */
  | { id: number; kind: 'user'; at: number; text: string; images: string[]; files: UploadedFile[]; steered?: true }
  | { id: number; kind: 'assistant'; at: number; text: string; author: string | null; agent: string | null; /** said by Codex or Gemini, in a session that runs on it */ provider?: WorkerCli }
  /** `diff`: what an Edit, MultiEdit or Write call changed in its file; `output`: what another call gave back */
  | { id: number; kind: 'tool'; at: number; tool: string; detail: string; author: string | null; agent: string | null; ok: boolean | null; callId: string; diff?: FileDiff; output?: ToolOutput; quiet?: true; asked?: true }
  /** `image`: an external agent drawing a picture (the generate_image tool), shown in its place until the picture comes */
  | { id: number; kind: 'subagent'; at: number; agentId: string; name: string; task: string; prompt: string; status: 'working' | 'done' | 'failed'; report: string; image?: ImageRun }
  /** question: an AskUserQuestion call (allowed = answered) */
  | { id: number; kind: 'permission'; at: number; requestId: string; callId?: string; tool: string; detail: string; author: string | null; agent: string | null; question: boolean; status: 'pending' | 'allowed' | 'denied' | 'cancelled'; reason?: string }
  /** a message from another Claude Code session (`from`: its name) */
  | { id: number; kind: 'peer'; at: number; from: string; text: string; subagent: { agentId: string; name: string } | null }
  /** `startId`: the first item of the turn, which picks its word (see turnWord) */
  | { id: number; kind: 'turn'; at: number; ok: boolean; stopped: boolean; ms: number; startId: number }
  | { id: number; kind: 'notice'; at: number; text: string }
  /** what became of the session's own branch: its base moved on, merged, thrown away, kept, cleaned */
  | { id: number; kind: 'branch'; at: number; what: BranchNews; branch: string; base: string; behind?: number }
  /** files the session (or a sub-agent: `agent`) sent the user, with what it said of them */
  /** `generated`: pictures an agent made with the generate_image tool, shown with who made them and their size */
  | { id: number; kind: 'files'; at: number; author: string | null; agent: string | null; caption: string; files: SentFile[]; generated?: GeneratedPicture; /** a result card, its version among those of the same title, `replaced` by a later one */ result?: ResultInfo; version?: number; replaced?: true }
  | { id: number; kind: 'artifact'; at: number; author: string | null; agent: string | null; title: string; url: string; stored: string | null; bundle: string | null }
  /** a command the user ran with "!": `code` null while it runs (or when stopped after too long), `done` once it ended */
  | { id: number; kind: 'shell'; at: number; shellId: string; command: string; output: string; code: number | null; done: boolean; ms: number; byUser: boolean }
  | { id: number; kind: 'rewound'; at: number; exchanges: number; files?: number }
  | { id: number; kind: 'forked'; at: number; from: string; name: string };

export interface Feed { items: FeedItem[]; plan: PlanItem[] }

export function buildFeed(events: readonly LoggedEvent[]): Feed {
  const items: FeedItem[] = [];
  const subagents = new Map<string, FeedItem & { kind: 'subagent' }>();
  const tools = new Map<string, FeedItem & { kind: 'tool' }>();
  const permissions = new Map<string, FeedItem & { kind: 'permission' }>();
  /** the calls a permission request waits for or was refused for: their permission line says it, their own line is left out */
  const asking = new Set<string>();
  const shells = new Map<string, FeedItem & { kind: 'shell' }>();
  let plan: PlanItem[] = [];
  /** where the running turn's items start: a message from another session is told at the end of the turn it started */
  let turnStart = 0;
  /** the first event of the running turn */
  let turnFirst = 0;
  const author = (who: string) => (who === 'chef' ? null : subagents.get(who)?.name ?? t.session.feed.subagent);
  const agent = (who: string) => (who === 'chef' ? null : who);

  for (const { seq, at, ev } of visibleEvents(events)) {
    // a command run with "!" is the user's own, outside the turns
    if (!turnFirst && ev.k !== 'state' && ev.k !== 'init' && ev.k !== 'shell' && ev.k !== 'shell_done') turnFirst = seq;
    switch (ev.k) {
      // the thread handed to another provider (server/coding/src/agents/specs/handoff.rs): its note says so, the text is not the user's
      case 'start': if (ev.sender) items.push({ id: seq, kind: 'peer', at, from: ev.sender.name, text: ev.text, subagent: null }); else if (!ev.handoff && !ev.quiet) items.push({ id: seq, kind: 'user', at, text: ev.text, images: ev.images ?? [], files: ev.files ?? [], ...(ev.steered ? { steered: true as const } : {}) }); turnStart = items.length; break;
      // older logs hold the sub-agents' hand-backs as messages from another session: their report is in their tab
      case 'peer': {
        if (isSubagentHandback(ev.text)) break;
        const writer = ev.subagent ? { agentId: ev.subagent, name: subagents.get(ev.subagent)?.name ?? ev.from } : null;
        items.splice(turnStart, 0, { id: seq, kind: 'peer', at, from: ev.from, text: ev.text, subagent: writer });
        break;
      }
      case 'say': {
        items.push({ id: seq, kind: 'assistant', at, text: ev.text, author: author(ev.who), agent: agent(ev.who), ...(ev.provider ? { provider: ev.provider } : {}) });
        const speaker = ev.renamed ? subagents.get(ev.who) : undefined;
        if (speaker && ev.renamed) speaker.name = ev.renamed;
        if (speaker?.image && ev.relay) {
          speaker.image.failures.push(ev.relay.failure);
          speaker.image.by = ev.relay.to;
          speaker.image.drawing = false;
        }
        break;
      }
      case 'plan': plan = ev.items; break;
      case 'hire': {
        const name = subagentName(ev);
        const item = { id: seq, kind: 'subagent' as const, at, agentId: ev.id, name, task: ev.task === name ? '' : ev.task, prompt: ev.prompt ?? '', status: 'working' as const, report: '', ...(ev.worker && ev.type === 'image' ? { image: { by: ev.worker, drawing: false, failures: [], pictures: [] } } : {}) };
        subagents.set(ev.id, item);
        items.push(item);
        break;
      }
      case 'report': {
        const item = subagents.get(ev.who);
        if (item) item.report = ev.text;
        break;
      }
      case 'leave': {
        const item = subagents.get(ev.who);
        if (item) item.status = ev.ok ? 'done' : 'failed';
        if (item?.image && ev.failure) item.image.failures.push(ev.failure);
        break;
      }
      case 'act': {
        const item: FeedItem & { kind: 'tool' } = { id: seq, kind: 'tool' as const, at, tool: ev.tool, detail: ev.detail, author: author(ev.who), agent: agent(ev.who), ok: null, callId: ev.id };
        if (asking.has(ev.id)) item.asked = true;
        const run = subagents.get(ev.who)?.image;
        if (run) run.drawing = true;
        tools.set(ev.id, item);
        items.push(item);
        break;
      }
      case 'act_done': {
        const item = tools.get(ev.id);
        if (item) Object.assign(item, { ok: ev.ok }, ev.output ? { output: ev.output } : {}, ev.quiet ? { quiet: true } : {});
        break;
      }
      case 'diff': {
        const item = tools.get(ev.id);
        if (item) item.diff = ev.diff;
        break;
      }
      case 'ask': {
        const item = { id: seq, kind: 'permission' as const, at, requestId: ev.requestId, ...(ev.callId ? { callId: ev.callId } : {}), tool: ev.tool, detail: ev.detail, author: author(ev.who), agent: agent(ev.who), question: !!ev.questions, status: 'pending' as const };
        permissions.set(ev.requestId, item);
        if (ev.callId && !ev.questions) {
          asking.add(ev.callId);
          const call = tools.get(ev.callId);
          if (call) call.asked = true;
        }
        items.push(item);
        break;
      }
      case 'ask_done': {
        const item = permissions.get(ev.requestId);
        if (item) item.status = ev.cancelled ? 'cancelled' : ev.allow ? 'allowed' : 'denied';
        if (item && ev.reason) item.reason = ev.reason;
        if (item?.callId && ev.allow && !ev.cancelled) {
          asking.delete(item.callId);
          const call = tools.get(item.callId);
          if (call) delete call.asked;
        }
        break;
      }
      case 'end': items.push({ id: seq, kind: 'turn', at, ok: ev.ok, stopped: ev.stopped === true, ms: ev.ms, startId: turnFirst || seq }); turnStart = items.length; turnFirst = 0; break;
      case 'cut': if (ev.why === 'rewind') items.push({ id: seq, kind: 'rewound', at, exchanges: ev.exchanges ?? 0, files: ev.files }); turnStart = items.length; turnFirst = 0; break;
      case 'forked': items.push({ id: seq, kind: 'forked', at, from: ev.from, name: ev.name }); turnStart = items.length; turnFirst = 0; break;
      case 'files': {
        const run = ev.generated?.run ? subagents.get(ev.generated.run)?.image : undefined;
        if (run && ev.generated) for (const file of ev.files) run.pictures.push({ file, generated: ev.generated });
        else items.push({ id: seq, kind: 'files', at, author: author(ev.who), agent: agent(ev.who), caption: ev.caption ?? '', files: ev.files, ...(ev.generated ? { generated: ev.generated } : {}), ...(ev.result ? { result: ev.result } : {}) });
        break;
      }
      case 'artifact': items.push({ id: seq, kind: 'artifact', at, author: author(ev.who), agent: agent(ev.who), title: ev.title, url: ev.url, stored: ev.stored, bundle: ev.bundle ?? null }); break;
      case 'shell': {
        const item = { id: seq, kind: 'shell' as const, at, shellId: ev.id, command: ev.command, output: '', code: null, done: false, ms: 0, byUser: false };
        shells.set(ev.id, item);
        items.push(item);
        break;
      }
      case 'shell_done': {
        const item = shells.get(ev.id);
        if (item) Object.assign(item, { output: ev.output, code: ev.code, done: true, ms: ev.ms, byUser: ev.byUser === true });
        break;
      }
      case 'compact': items.push({ id: seq, kind: 'notice', at, text: t.session.feed.compacted(ev.auto, ev.before, ev.after, ev.idle === true) }); break;
      case 'cleared':
        items.length = 0;
        plan = [];
        turnStart = 0;
        items.push({ id: seq, kind: 'notice', at, text: t.session.feed.cleared });
        break;
      case 'error': items.push({ id: seq, kind: 'notice', at, text: ev.message }); break;
      case 'note': items.push({ id: seq, kind: 'notice', at, text: ev.text }); break;
      case 'branch': items.push({ id: seq, kind: 'branch', at, what: ev.what, branch: ev.branch, base: ev.base, ...(ev.behind ? { behind: ev.behind } : {}) }); break;
      case 'state':
        if (ev.reason && (ev.state === 'closed' || ev.state === 'error' || ev.state === 'done')) items.push({ id: seq, kind: 'notice', at, text: ev.reason });
        break;
    }
  }
  const cards = items.filter((item): item is FeedItem & { kind: 'files' } => item.kind === 'files' && !!item.result);
  for (const [item, version] of resultVersions(cards, (card) => card.result?.title ?? '')) Object.assign(item, version);
  return { items, plan };
}

/** The turn under way: when it started and its first item (null when the thread ends on a finished turn). */
/** The "!" commands of a session still running: started, not ended yet (what Escape stops). */
export function runningShells(events: readonly LoggedEvent[]): string[] {
  const running = new Set<string>();
  for (const { ev } of events) {
    if (ev.k === 'shell') running.add(ev.id);
    else if (ev.k === 'shell_done') running.delete(ev.id);
  }
  return [...running];
}

export const runningDrawings = (session: Pick<SessionInfo, 'workers'> | undefined): string[] => (session?.workers ?? []).filter((worker) => worker.kind === 'image').map((worker) => worker.id);

export function currentTurn(items: readonly FeedItem[], busySince?: number): { startId: number; at: number } | null {
  const lastEnd = items.findLastIndex((item) => item.kind === 'turn');
  const first = items.slice(lastEnd + 1).find((item) => item.kind !== 'shell');
  return first ? { startId: first.id, at: Math.max(first.at, busySince ?? 0) } : null;
}

/** What the session's own agent is doing in the turn under way: a tool still running (its name), else thinking. */
export function turnPhase(items: readonly FeedItem[]): { tool: string } | 'thinking' {
  const last = items.findLast((item) => (item.kind === 'tool' || item.kind === 'assistant') && item.agent === null);
  return last?.kind === 'tool' && last.ok === null ? { tool: last.tool } : 'thinking';
}

/** The word of a turn, picked by its first item so it stays the same while it runs and once it is over. */
export const turnWord = (startId: number, words: readonly { doing: string; done: string }[]) => words[startId % words.length];

/** A run of tool calls in a row, shown as one line that opens on the calls. */
export interface ToolRun { id: number; kind: 'tools'; tools: (FeedItem & { kind: 'tool' })[] }
/** A call shown on its own (Preferences.detailedActions): with its diff when it changed a file, else with what it gave back. */
export interface ActionEntry { id: number; kind: 'diff' | 'action'; call: FeedItem & { kind: 'tool' } }
export interface PictureRuns { id: number; kind: 'pictures'; runs: PictureRun[] }
export type PictureRun = FeedItem & { kind: 'subagent' } & { image: ImageRun };
export type ThreadEntry = Exclude<FeedItem, { kind: 'tool' }> | ToolRun | ActionEntry | PictureRuns;

const isPictureRun = (item: FeedItem): item is PictureRun => item.kind === 'subagent' && !!item.image;

const asksPicture = (item: FeedItem & { kind: 'tool' }) => item.ok !== false && (/^mcp__.+__generate_image$/.test(item.tool) || (item.tool === 'ToolSearch' && item.detail.includes('generate_image')));

const showsResult = (item: FeedItem & { kind: 'tool' }) => /^mcp__.+__show_result$/.test(item.tool) || (item.tool === 'ToolSearch' && item.detail === 'select:mcp__open-space__show_result');

export interface PublishedPage { url: string; title: string; copy: string | null }

/** Where Snowkite serves its own copy of a published page, with its pictures and files when it has them (servePage in server/src/web/http/). */
export function pageCopy(item: { bundle: string | null; stored: string | null }, sessionId = ''): string | null {
  // a machine's page is the single copy it stored: this computer has none of its files under /pages/
  if (item.bundle && !machineOf(sessionId)) return `/pages/${item.bundle.split('.')[0]}/`;
  return item.stored ? fileUrl(sessionId, `/attachments/${item.stored}`) : null;
}

const CLAUDE_PAGE_LINK = /https:\/\/claude\.ai\/(?:code\/)?(?:artifact|public\/artifacts)\/[\w-]{1,100}/g;

/** The claude.ai pages a text links to. */
export const claudePageLinks = (text: string): string[] => [...new Set(text.match(CLAUDE_PAGE_LINK) ?? [])];

/**
 * The pages the session published on claude.ai, and those a message of the conversation links to (untitled), the
 * latest first: a page published again keeps its place at the top with its new title.
 */
export function publishedPages(items: readonly FeedItem[], sessionId = ''): PublishedPage[] {
  const pages = new Map<string, PublishedPage>();
  for (const item of items) {
    if (item.kind === 'artifact') {
      const before = pages.get(item.url);
      pages.delete(item.url);
      pages.set(item.url, { url: item.url, title: item.title || before?.title || '', copy: pageCopy(item, sessionId) ?? before?.copy ?? null });
    } else if (item.kind === 'user' || item.kind === 'assistant') {
      for (const url of claudePageLinks(item.text)) if (!pages.has(url)) pages.set(url, { url, title: '', copy: null });
    }
  }
  return [...pages.values()].reverse();
}

/** The last claude.ai page the session published or the user linked to in a message, with that item's id. */
export function lastNewPage(items: readonly FeedItem[]): { id: number; url: string } | null {
  for (let index = items.length - 1; index >= 0; index--) {
    const item = items[index];
    if (item.kind === 'artifact') return { id: item.id, url: item.url };
    const url = item.kind === 'user' ? claudePageLinks(item.text).at(-1) : undefined;
    if (url) return { id: item.id, url };
  }
  return null;
}

/**
 * What one tab of the thread shows. The conversation (`agent` null): the user, the session's own agent, the
 * questions and permissions of everyone, one card per sub-agent, the turns. A sub-agent's tab: only what it said and
 * did. In both, consecutive tool calls are gathered into one run; with `detailed`, each call stands on its own, as in
 * Claude Code: with its diff when it changed a file, else with what it gave back. A call waiting for the user's go, or
 * refused, is left out: its permission line says so.
 */
export function threadOf(items: readonly FeedItem[], agent: string | null, detailed = false): ThreadEntry[] {
  const entries: ThreadEntry[] = [];
  for (const item of items) {
    const owner = 'agent' in item ? item.agent : null;
    const shown = agent === null
      ? item.kind === 'permission' || owner === null
      : (item.kind === 'assistant' || item.kind === 'tool' || item.kind === 'permission' || item.kind === 'files' || item.kind === 'artifact') && owner === agent;
    if (!shown) continue;
    const last = entries.at(-1);
    if (isPictureRun(item)) {
      if (last?.kind === 'pictures') last.runs.push(item);
      else entries.push({ id: item.id, kind: 'pictures', runs: [item] });
      continue;
    }
    if (item.kind !== 'tool') { entries.push(item); continue; }
    if (item.asked || (agent === null && (asksPicture(item) || showsResult(item)))) continue;
    if (detailed) { entries.push({ id: item.id, kind: item.diff ? 'diff' : 'action', call: item }); continue; }
    if (last?.kind === 'tools') last.tools.push(item);
    else entries.push({ id: item.id, kind: 'tools', tools: [item] });
  }
  return entries;
}

/** A tool's name as Claude Code writes it: "Bash", and an MCP server's tool as "claude-in-chrome - navigate (MCP)". */
export function actionName(tool: string): string {
  const mcp = /^mcp__(.+?)__(.+)$/.exec(tool);
  return mcp ? `${mcp[1]} - ${mcp[2]} (MCP)` : tool;
}

/** The session's own answer `n` from the end (1: the last), for /copy; null when there is none that far back. */
export function answerFromEnd(items: readonly FeedItem[], n: number): string | null {
  const answers = items.filter((item): item is FeedItem & { kind: 'assistant' } => item.kind === 'assistant' && item.agent === null);
  return answers.at(-Math.max(1, n))?.text ?? null;
}

/** The conversation as Markdown, for /export: the user's messages and the session's answers, each with its time. */
export function conversationMarkdown(items: readonly FeedItem[], heading: { name: string; folder: string; you: string; clock: (at: number) => string }): string {
  const parts = [`# ${heading.name}`, heading.folder];
  for (const item of items) {
    if (item.kind === 'user') parts.push(`**${heading.you}** · ${heading.clock(item.at)}\n\n${item.text}`);
    else if (item.kind === 'assistant' && item.agent === null) parts.push(`**${heading.name}** · ${heading.clock(item.at)}\n\n${item.text}`);
  }
  return `${parts.join('\n\n')}\n`;
}
