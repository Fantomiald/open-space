// The Claude Code conversations already on disk for a folder (those started in a terminal, for instance), to reopen
// one in Open Space with --resume. Claude Code keeps each one as
// ~/.claude/projects/<the folder, every character but letters and digits turned into "-">/<session id>.jsonl.
// That format is Claude Code's own and undocumented: only a few fields are read, from the start of a file (its title
// and first message) and from its end (the last exchanges), and anything unexpected is skipped.
// The sessions of Claude Desktop (and of `claude --worktree`) run in <folder>/.claude/worktrees/<name>, so theirs are
// kept under that worktree's key: they are listed with the folder's, and copied to its key when one is reopened here.
import { createReadStream, existsSync, readFileSync } from 'node:fs';
import { copyFile, cp, mkdir, open, readdir, stat } from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import readline from 'node:readline';
import type { Conversation, SessionCache } from '../shared/protocol.ts';
import { foldQuery, matchesAll, snippetOf } from '../shared/search.ts';
import { isNumberedName } from '../shared/session-names.ts';
import { asArray, asJson, asNumber, asString, isJson } from './json.ts';
import type { AgentLaunch } from './normalizer.ts';
import { followRecord, newTrail } from './usage.ts';

export const CONVERSATION_ID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;
/** Enough of a file's start to find its title and first message, and of its end to find the last exchanges. */
const HEAD_BYTES = 192 * 1024;
const TAIL_BYTES = 768 * 1024;
const LIST_LIMIT = 40;
const TEXT_MAX = 2000;
const SEARCH_BYTES = 1024 * 1024 * 1024;

/** A folder's key in ~/.claude/projects: its path with every character but letters and digits turned into "-". */
export const projectKey = (cwd: string) => cwd.replace(/[^a-zA-Z0-9]/g, '-');

export const projectFolder = (cwd: string, home = os.homedir()) => path.join(home, '.claude', 'projects', projectKey(cwd));

/** The keys of the folder's worktrees in .claude/worktrees (Claude Desktop's sessions, `claude --worktree`'s). */
async function worktreeFolders(cwd: string, home: string): Promise<string[]> {
  const prefix = `${path.basename(projectFolder(path.join(cwd, '.claude', 'worktrees'), home))}-`;
  const projects = path.dirname(projectFolder(cwd, home));
  try {
    return (await readdir(projects, { withFileTypes: true }))
      .filter((entry) => entry.isDirectory() && entry.name.startsWith(prefix))
      .map((entry) => path.join(projects, entry.name));
  } catch {
    return [];
  }
}

/** The key of the folder's worktree holding a conversation the folder's own key does not (one of Claude Desktop's), or null. */
export async function worktreeTranscript(cwd: string, id: string, home = os.homedir()): Promise<string | null> {
  if (!CONVERSATION_ID.test(id) || existsSync(path.join(projectFolder(cwd, home), `${id}.jsonl`))) return null;
  for (const folder of await worktreeFolders(cwd, home)) {
    if (existsSync(path.join(folder, `${id}.jsonl`))) return folder;
  }
  return null;
}

/** A conversation's transcript: under the folder's key, else under one of its worktrees'. */
async function transcriptOf(cwd: string, id: string, home: string) {
  return path.join(await worktreeTranscript(cwd, id, home) ?? projectFolder(cwd, home), `${id}.jsonl`);
}

/** Copies a conversation's transcript and its sub-agents' from one key to another, replacing what is there. */
async function copyTranscripts(from: string, to: string, id: string) {
  await mkdir(to, { recursive: true });
  await copyFile(path.join(from, `${id}.jsonl`), path.join(to, `${id}.jsonl`));
  if (existsSync(path.join(from, id))) await cp(path.join(from, id), path.join(to, id), { recursive: true, force: true });
}

/**
 * Copies a conversation found under one of the folder's worktrees (a Claude Desktop session) to the folder's own key,
 * where `claude --resume` run from the folder looks for it, with its sub-agents. A copy: the session it came from keeps
 * its own. False when the folder already has it, or nothing was found.
 */
export async function importConversation(cwd: string, id: string, home = os.homedir()): Promise<boolean> {
  const from = await worktreeTranscript(cwd, id, home);
  if (!from) return false;
  await copyTranscripts(from, projectFolder(cwd, home), id);
  return true;
}

/** The branch a conversation last worked on (Claude Code writes it on its records as gitBranch), or ''. */
export async function lastBranch(folder: string, id: string): Promise<string> {
  if (!CONVERSATION_ID.test(id)) return '';
  try {
    return records(await readSlice(path.join(folder, `${id}.jsonl`), true, TAIL_BYTES)).map((record) => asString(record.gitBranch)).filter(Boolean).at(-1) ?? '';
  } catch {
    return '';
  }
}

/**
 * How a sub-agent of a conversation was launched, from the record Claude Code keeps next to its transcript
 * (<conversation>/subagents/agent-<agentId>.meta.json: { agentType, description, toolUseId, … }, checked with 2.1.303).
 * Read synchronously: the stream waits for it, and the file is a few hundred bytes.
 */
export function agentLaunch(cwd: string, conversationId: string, agentId: string, home = os.homedir()): AgentLaunch | null {
  if (!/^\w+$/.test(agentId)) return null;
  try {
    const meta = asJson(JSON.parse(readFileSync(path.join(projectFolder(cwd, home), conversationId, 'subagents', `agent-${agentId}.meta.json`), 'utf8')));
    const call = asString(meta.toolUseId);
    return call ? { call, type: asString(meta.agentType), description: asString(meta.description) } : null;
  } catch {
    return null;
  }
}

async function readSlice(file: string, fromEnd: boolean, length: number): Promise<string> {
  const handle = await open(file, 'r');
  try {
    const { size } = await handle.stat();
    const start = fromEnd ? Math.max(0, size - length) : 0;
    const buffer = Buffer.alloc(Math.min(length, size));
    await handle.read(buffer, 0, buffer.length, start);
    const lines = buffer.toString('utf8').split('\n');
    // a slice cut in the middle of a record: drop the broken line at the cut
    if (fromEnd && start > 0) lines.shift();
    if (!fromEnd && start + buffer.length < size) lines.pop();
    return lines.join('\n');
  } finally {
    await handle.close();
  }
}

function records(text: string): Record<string, unknown>[] {
  return text.split('\n').flatMap((line) => {
    if (!line.trim()) return [];
    try { const value: unknown = JSON.parse(line); return isJson(value) ? [value] : []; } catch { return []; }
  });
}

/** What the user typed in a record, or null for anything else (tool results, commands, notes Claude Code adds). */
function userText(record: Record<string, unknown>, max = TEXT_MAX): string | null {
  if (record.type !== 'user' || record.isMeta === true || !isJson(record.message)) return null;
  const content = record.message.content;
  const text = typeof content === 'string' ? content
    : asArray(content).flatMap((part) => (isJson(part) && part.type === 'text' ? [asString(part.text)] : [])).join('\n');
  const clean = text.trim();
  return clean && !clean.startsWith('<') ? clean.slice(0, max) : null;
}

function promptText(record: Record<string, unknown>): string | null {
  if (record.type !== 'user' || record.isMeta === true || !isJson(record.message)) return null;
  const content = record.message.content;
  if (typeof content === 'string') return content;
  const parts = asArray(content).filter(isJson);
  if (parts.some((part) => part.type === 'tool_result')) return null;
  const text = parts.flatMap((part) => (part.type === 'text' ? [asString(part.text)] : [])).join('\n');
  return text.startsWith('[Request interrupted') ? null : text;
}

function assistantText(record: Record<string, unknown>, max = TEXT_MAX): string | null {
  if (record.type !== 'assistant' || !isJson(record.message)) return null;
  const text = asArray(record.message.content).flatMap((part) => (isJson(part) && part.type === 'text' ? [asString(part.text)] : [])).join('\n').trim();
  return text ? text.slice(0, max) : null;
}

/**
 * The folder's conversation files, and those of its worktrees (`worktree`), most recent first, without those already
 * open here (`exclude`). A conversation in both (one reopened here already) is the folder's.
 */
async function conversationFiles(cwd: string, exclude: ReadonlySet<string>, home: string) {
  const own = projectFolder(cwd, home);
  const seen = new Set(exclude);
  const found: { id: string; file: string; worktree: boolean }[] = [];
  for (const folder of [own, ...await worktreeFolders(cwd, home)]) {
    let names: string[];
    try { names = await readdir(folder); } catch { continue; }
    for (const name of names) {
      const id = name.slice(0, -6);
      if (!name.endsWith('.jsonl') || !CONVERSATION_ID.test(id) || seen.has(id)) continue;
      seen.add(id);
      found.push({ id, file: path.join(folder, name), worktree: folder !== own });
    }
  }
  const files = await Promise.all(found.map(async (entry) => ({ ...entry, updatedAt: (await stat(entry.file)).mtimeMs })));
  return files.sort((a, b) => b.updatedAt - a.updatedAt);
}

/**
 * A conversation's title and first message, from the start of its file; null for an empty one. One of a worktree
 * (Claude Desktop's) has its session's title as custom title, not a name of Open Space's.
 */
async function describe(id: string, file: string, updatedAt: number, worktree = false): Promise<Conversation | null> {
  let aiTitle = '', customTitle = '', preview = '';
  for (const record of records(await readSlice(file, false, HEAD_BYTES))) {
    if (record.type === 'ai-title') aiTitle = asString(record.aiTitle);
    if (record.type === 'custom-title') customTitle = asString(record.customTitle);
    preview ||= userText(record) ?? '';
  }
  if (!preview && !aiTitle && !customTitle) return null;
  if (worktree) return { id, title: customTitle || aiTitle || preview.slice(0, 80), preview: preview.slice(0, 200), updatedAt };
  // a session of Open Space has its name as custom title (claude --name) and, run with -p, no title of Claude's:
  // "Margot · what it was asked"
  const about = aiTitle || preview.slice(0, 80);
  const name = about && isNumberedName(customTitle) ? '' : customTitle;
  return { id, title: name && about ? `${name} · ${about}` : name || about, preview: preview.slice(0, 200), updatedAt, ...(name ? { name } : {}) };
}

/** The folder's conversations, most recent first, without those already open here (`exclude`) and without empty ones. */
export async function listConversations(cwd: string, exclude: ReadonlySet<string>, home = os.homedir()): Promise<Conversation[]> {
  const conversations: Conversation[] = [];
  for (const { id, file, updatedAt, worktree } of (await conversationFiles(cwd, exclude, home)).slice(0, LIST_LIMIT)) {
    try {
      const conversation = await describe(id, file, updatedAt, worktree);
      if (conversation) conversations.push(conversation);
    } catch { /* unreadable: skipped */ }
  }
  return conversations;
}

const ACCENTED: Record<string, string> = { a: 'àâäáãå', c: 'ç', e: 'éèêë', i: 'îïíì', n: 'ñ', o: 'ôöóòõ', u: 'ùûüú' };
const asBytes = (text: string) => Buffer.from(text, 'utf8').toString('latin1').replace(/[.*+?^${}()|[\]\\/]/g, '\\$&');

/**
 * A regular expression for each word of the query, to run on a file read as latin1: three times faster than decoding
 * it as UTF-8, so a character beyond ASCII is matched by its UTF-8 bytes. Any case, and a plain letter also matches its
 * accented forms ("deploiement" finds "Déploiement"). It can match a little more than the words: what it finds is checked again.
 */
function bytePatterns(query: string): RegExp[] {
  return foldQuery(query).split(/\s+/).filter(Boolean).map((word) => new RegExp([...word].map((character) => {
    const accented = ACCENTED[character];
    if (!accented) return asBytes(character);
    // every accented form is two bytes starting with 0xC3: one class for the second byte, faster than an alternation
    const seconds = [...accented, ...accented.toUpperCase()].map((form) => Buffer.from(form, 'utf8').toString('latin1')[1]).join('');
    return `(?:${character}|\xC3[${seconds}])`;
  }).join(''), 'i'));
}

interface SearchLimits { signal?: AbortSignal; bytesLeft: number }

/**
 * The last message (the user's or Claude's) of a file that holds every word of `query`, read in pieces: a file can be
 * larger than the longest string Node allows (550 MB seen), and a piece without the first word is passed over without
 * being split. Only the last match is kept: a common word matches most of a file.
 */
async function lastMatchingMessage(file: string, patterns: RegExp[], query: string, search: SearchLimits): Promise<string> {
  let found = '';
  const check = (line: string) => {
    if (!patterns.every((pattern) => pattern.test(line))) return;
    for (const record of records(Buffer.from(line, 'latin1').toString('utf8'))) {
      const said = userText(record, Infinity) ?? assistantText(record, Infinity);
      if (said && matchesAll(said, query)) found = said;
    }
  };
  let rest = '';
  for await (const piece of createReadStream(file, { encoding: 'latin1', highWaterMark: 16 * 1024 * 1024 })) {
    if (search.signal?.aborted || search.bytesLeft <= 0) return found;
    search.bytesLeft -= piece.length;
    const text = rest + piece;
    const cut = text.lastIndexOf('\n');
    rest = text.slice(cut + 1);
    const whole = text.slice(0, cut + 1);
    if (patterns[0].test(whole)) for (const line of whole.split('\n')) check(line);
  }
  check(rest);
  return found;
}

/**
 * The folder's conversations with a message (the user's or Claude's) that holds every word of `query`, most recent
 * first, each with its latest such message; before them, those whose `tags` (kept when their session left) hold them all.
 */
export async function searchConversations(cwd: string, query: string, exclude: ReadonlySet<string>, home = os.homedir(), tags: ReadonlyMap<string, readonly string[]> = new Map(), { signal, bytes = SEARCH_BYTES }: { signal?: AbortSignal; bytes?: number } = {}): Promise<Conversation[]> {
  const patterns = bytePatterns(query);
  if (!patterns.length) return [];
  const search: SearchLimits = { signal, bytesLeft: bytes };
  const tagged: Conversation[] = [];
  const conversations: Conversation[] = [];
  for (const { id, file, updatedAt, worktree } of await conversationFiles(cwd, exclude, home)) {
    signal?.throwIfAborted();
    if (tagged.length + conversations.length >= LIST_LIMIT) break;
    try {
      if (matchesAll((tags.get(id) ?? []).join(' '), query)) {
        const conversation = await describe(id, file, updatedAt, worktree);
        if (conversation) tagged.push(conversation);
        continue;
      }
      if (search.bytesLeft <= 0) continue;
      const found = await lastMatchingMessage(file, patterns, query, search);
      const match = found && snippetOf(found, query);
      const conversation = match && await describe(id, file, updatedAt, worktree);
      if (conversation) conversations.push({ ...conversation, match });
    } catch { /* unreadable: skipped */ }
  }
  signal?.throwIfAborted();
  return [...tagged, ...conversations];
}

/** The last exchanges of a conversation (what the user said, what Claude answered), oldest first. */
export async function lastExchanges(cwd: string, id: string, max = 8, home = os.homedir()): Promise<{ who: 'user' | 'assistant'; text: string }[]> {
  if (!CONVERSATION_ID.test(id)) return [];
  try {
    type Exchange = { who: 'user' | 'assistant'; text: string };
    const exchanges = records(await readSlice(await transcriptOf(cwd, id, home), true, TAIL_BYTES)).flatMap((record): Exchange[] => {
      const user = userText(record);
      if (user) return [{ who: 'user', text: user }];
      const assistant = assistantText(record);
      return assistant ? [{ who: 'assistant', text: assistant }] : [];
    });
    return exchanges.slice(-max);
  } catch {
    return [];
  }
}

/**
 * The message a conversation is resumed at to go back before `asks[index]`, the messages its thread shows in order (matched
 * from the last one: Atrium adds notes around their text): the answer before it, null when nothing came before, undefined
 * when that message is not found. `until`: the conversation is read up to that message only.
 */
export async function messageBefore(cwd: string, id: string, asks: readonly string[], index: number, until?: string, home = os.homedir()): Promise<string | null | undefined> {
  if (!CONVERSATION_ID.test(id)) return undefined;
  const prompts: { text: string; before: string | null }[] = [];
  let answer: string | null = null;
  try {
    const lines = readline.createInterface({ input: createReadStream(await transcriptOf(cwd, id, home), { encoding: 'utf8' }), crlfDelay: Infinity });
    for await (const line of lines) {
      const [record] = records(line);
      if (!record || record.isSidechain === true) continue;
      const text = promptText(record);
      if (text !== null) prompts.push({ text, before: answer });
      if (record.type === 'assistant') answer = asString(record.uuid) || answer;
      if (until && record.uuid === until) break;
    }
  } catch {
    return undefined;
  }
  let last = prompts.length;
  for (let ask = asks.length - 1; ask >= index; ask--) {
    const wanted = asks[ask].trim();
    const found = prompts.findLastIndex((prompt, at) => at < last && (wanted ? prompt.text.includes(wanted) : true));
    if (found === -1) { if (ask === index) return undefined; continue; }
    last = found;
  }
  return prompts[last]?.before;
}

/** The name a session of Open Space last gave the conversation (its custom title, claude --name), or null. */
export async function lastName(cwd: string, id: string, home = os.homedir()): Promise<string | null> {
  if (!CONVERSATION_ID.test(id)) return null;
  const file = await transcriptOf(cwd, id, home);
  try {
    for (const fromEnd of [true, false]) {
      const titles = records(await readSlice(file, fromEnd, fromEnd ? TAIL_BYTES : HEAD_BYTES)).flatMap((record) => (record.type === 'custom-title' && asString(record.customTitle) ? [asString(record.customTitle)] : []));
      if (titles.length) return titles.at(-1) ?? null;
    }
    return null;
  } catch {
    return null;
  }
}

/** What the end of a conversation on disk says of its context and of its prompt cache (see lastUse). */
export interface LastUse { context: { used: number; model: string } | null; cache?: SessionCache }

/**
 * How full a conversation's context was when it stopped: its last answer's usage (all it read, cached or not, and what
 * it wrote), or what a compaction after it left. With the answer's model, to find the window's size elsewhere. And its
 * prompt cache, from the answers at the end of its file (`totals` count only those).
 */
export async function lastUse(cwd: string, id: string, home = os.homedir()): Promise<LastUse> {
  if (!CONVERSATION_ID.test(id)) return { context: null };
  try {
    let last: { used: number; model: string } | null = null;
    const trail = newTrail();
    for (const record of records(await readSlice(await transcriptOf(cwd, id, home), true, TAIL_BYTES))) {
      followRecord(trail, record);
      if (record.isSidechain === true) continue;
      if (record.type === 'assistant' && isJson(record.message) && isJson(record.message.usage)) {
        const usage = record.message.usage;
        const used = asNumber(usage.input_tokens) + asNumber(usage.cache_creation_input_tokens) + asNumber(usage.cache_read_input_tokens) + asNumber(usage.output_tokens);
        if (used > 0) last = { used, model: asString(record.message.model) };
      }
      const after = asNumber(asJson(record.compactMetadata).postTokens);
      if (record.type === 'system' && record.subtype === 'compact_boundary' && last && after > 0) last = { ...last, used: after };
    }
    return { context: last, ...(trail.cache ? { cache: trail.cache } : {}) };
  } catch {
    return { context: null };
  }
}
