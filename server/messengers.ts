// The messengers (shared/messengers.ts): the user's Telegram bots, kept in OFFICE_DIR/messengers.json (readable by the
// user's account only: it holds their tokens, never sent to the page nor readable by a session's file tools).
//
// Each linked bot is told, every couple of seconds, about the sessions it follows (a trigger's runs that name it, the
// sessions it started or passed a reply or an answer to, or every session when `allSessions`; not one of those it
// started or answered while Remote Control is on, since the Claude app already shows it, unless /follow asks for it,
// and never one /unfollow dropped): what they wait for, with buttons to answer (a permission, a question), when they
// finish or stop on an error, and the files they send. An answer given in Open Space removes the buttons.
// Keys are given by replying to their request with the values: the reply is deleted from the chat at once and its
// text only goes to the session's key store, like the box in Open Space (never to its conversation, the agent nor
// the log). Any other reply to one of these messages goes to its session, files included;
// commands start, stop and list sessions and triggers; plain words go to a small agent driving Open Space through its
// MCP server (server/messenger-agent.ts), which never answers a permission.
import { randomBytes } from 'node:crypto';
import path from 'node:path';
import { type FollowMode, MAX_MESSENGERS, MESSENGER_ID, type Messenger, type MessengerInput, type MessengerProblem } from '../shared/messengers.ts';
import { withoutFormats } from '../shared/plain-formats.ts';
import type { LimitChoice, LimitQuestion, LoggedEvent, PermissionDecision, PermissionPrompt, SessionInfo } from '../shared/protocol.ts';
import type { SecretEntry } from '../shared/secrets.ts';
import { displayName } from '../shared/session-names.ts';
import { CONNECT_TOOL_TOOL, KEEP_SIGNED_IN_TOOL, SWITCH_BROWSER_TOOL, USE_MAC_APPS_TOOL, WITH_APPROVAL_TOOL, type Trigger, type TriggerRun } from '../shared/triggers.ts';
import type { WholeRequest } from './diffs.ts';
import { st } from './i18n/index.ts';
import { readStoredJson, writeWhole } from './stored-file.ts';
import * as telegram from './telegram.ts';
import { createTranscriber, type Transcriber, VoiceUnavailable } from './voice.ts';
import type { Button, TelegramCallback, TelegramMessage, TelegramUpdate } from './telegram.ts';

/** How often the sessions are looked at. */
const TICK_MS = 2000;
/** The messages kept to route a reply to its session. */
const KEPT_REPLIES = 500;
const TYPING_MS = 4000;
/** Past this many messages, a text goes as a file. */
const MAX_PARTS = 8;
/** A text this long is a file wherever it is cut. Cutting all of a huge one to count its pieces blocks the server for seconds. */
const surelyInFile = (text: string) => text.length > MAX_PARTS * telegram.PIECE;
/** What a button's label is cut to; a question with a longer option lists them all in its text. */
const MAX_LABEL = 60;
const TICK = '✓ ';
const IDLE_RESET_MS = 2 * 60 * 60 * 1000;
/** How long a link code holds: past it, a new one is shown in the page. */
const LINK_CODE_MS = 15 * 60 * 1000;
/** Wrong codes sent to a bot not linked yet before its code is replaced. */
const MAX_LINK_TRIES = 5;
const MAX_CONTEXT_FOLDERS = 80;
const MAX_QUOTE = 1500;
/** A series whose chat is no longer to be written to: it stops there. */
const SERIES_ENDED = new Error('series ended');


interface Stored {
  id: string;
  kind: 'telegram';
  name: string;
  token: string;
  chatId: number | null;
  username: string | null;
  linkCode: string | null;
  /** when the link code was made (ms); absent in a file from before: the code is stale, and replaced */
  linkCodeAt?: number;
  allSessions: boolean;
  markRelayed?: boolean;
  model: string;
  /** the agent's conversation, resumed from one message to the next */
  conversation: string | null;
  /** the messages that asked for keys, kept on disk: a reply after a restart is deleted, never passed to the agent */
  keyRequests?: number[];
  lastAsked?: number;
}

export interface MessengersDeps {
  file: string;
  sessions: () => SessionInfo[];
  events: (sessionId: string, after: number) => LoggedEvent[];
  lastWords: (sessionId: string) => string;
  /** the run said its turn has nothing for the user (finish_run with quiet): its end is not told, its files and an error still are */
  quiet?: (sessionId: string) => boolean;
  triggers: () => Trigger[];
  /** the user's name, as the agents of a pipeline mention them (@Name): such a message goes to the linked chats */
  user?: () => string;
  /** a permission still waiting, with all of its input (sessions.wholeRequest); null or absent: its detail is all there is */
  wholeRequest?: (sessionId: string, requestId: string) => WholeRequest | null;
  answer: (sessionId: string, requestId: string, decision: PermissionDecision) => void;
  reply: (sessionId: string, requestId: string, answers: Record<string, string>) => void;
  send: (sessionId: string, text: string, files: string[]) => void;
  interrupt: (sessionId: string) => void;
  remote: (sessionId: string, enabled: boolean) => void;
  fire: (triggerId: string, payload: string | null) => Promise<TriggerRun>;
  startSession: (cwd: string, prompt: string) => Promise<SessionInfo>;
  /** the project folders a session can start in */
  folders: () => string[];
  /** keeps a file sent to the bot, as an upload a session can open; its id */
  saveUpload: (name: string, bytes: Buffer) => string;
  /** where a file a session sent is kept */
  attachment: (stored: string) => string | null;
  /** answers plain words; `conversation`: to resume, null for a new one; gives back the conversation to resume next */
  agent: (bot: { id: string; model: string }, text: string, conversation: string | null) => Promise<{ text: string; conversation: string | null }>;
  /** keeps the keys replied to a request for them (`requestId`, its wait), as the box in Open Space does: the names kept; throws when none is */
  giveSecrets: (sessionId: string, requestId: string, entries: readonly SecretEntry[]) => string[];
  /** the user's go (or no) for a pipeline member that waits for it, with their words; false when it no longer waits */
  teamGo?: (runId: string, memberId: string, go: boolean, words: string) => Promise<boolean>;
  /** the questions Claude's usage limit asks now, one for all the sessions it stopped (server/limit-question.ts) */
  limitQuestions?: () => LimitQuestion[];
  /** what a limit question offers now, as buttons */
  limitWords?: (question: LimitQuestion) => { title: string; body: string };
  limitOptions?: (question: LimitQuestion) => { text: string; choice: LimitChoice }[];
  /** the answer to a limit question; false when it is no longer open */
  limitAnswer?: (questionId: string, choice: LimitChoice) => boolean;
  onChange: () => void;
  log: (message: string, error?: unknown) => void;
  api?: typeof telegram;
  now?: () => number;
  transcribe?: Transcriber;
  timeZone?: () => string;
}

/** What a wait or a go says and the buttons under it; `raw`: sent as written, as a Markdown link would hide its address. */
interface Draft { text: string; buttons: Button[][]; raw?: boolean }
/**
 * A request shown in a chat: all its messages (`ids`, each told to `received`), and the last one, with the buttons
 * (`messageId`, 0 until all are there) and its text.
 */
interface Shown { chatId: number; messageId: number; text: string; ids: number[]; raw?: boolean; received?: (messageId: number) => void }
/** A wait sent to a chat. `arriving` settles once all its messages are there, or never will be. */
interface Sent extends Shown { arriving?: Promise<unknown> }
/** What a button stands for. `offered`: the data of a permission's buttons, the only presses it takes. */
interface Choice { botId: string; sessionId: string; requestId: string; questions?: PermissionPrompt['questions']; answers: Record<string, string>; picked: string[]; offered?: string[] }
/** The keys a wait asks for (`os-secret ask`), in the order their values are replied. */
interface KeyWait { sessionId: string; requestId: string; names: string[] }
/** A pipeline member's go asked in a chat (askGo): the words replied to one of its messages go with the answer. */
interface GoAsk extends Shown { botId: string; runId: string; memberId: string; words: string }
/** What a reply to a request for keys ends with: its wait settled with this outcome, or this said in the chat. */
type KeysOutcome = { settle: string } | { say: string };
type Question = NonNullable<PermissionPrompt['questions']>[number];
/** Sends one message to the chat of the series under way, after the pause Telegram asks for. */
type Send = <T>(message: (chatId: number) => Promise<T>) => Promise<T>;

/** A code linking a chat: 192 random bits, in the characters a t.me/<bot>?start= link carries. */
const linkCode = () => randomBytes(24).toString('base64url');
const choiceId = () => randomBytes(9).toString('base64url');
const busy = (session: SessionInfo) => session.state === 'work' || session.state === 'starting';
/** A run whose session, if one comes, is not there yet: its script runs, or it waits for a place. */
const notStartedYet = (run: TriggerRun) => run.outcome === 'script' || run.outcome === 'seat';

/** `@name` in a text, any case, not inside a longer name (`@Sam` but not `@Samuel` nor `me@sam.dev`). */
export function mentions(text: string, name: string): boolean {
  if (!name.trim()) return false;
  const escaped = name.trim().replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  return new RegExp(`(^|[^\\p{L}\\p{N}_.@-])@${escaped}(?![\\p{L}\\p{N}_-])`, 'iu').test(text);
}
/** Lowercase without accents, to match what is typed on a phone. */
const plain = (text: string) => text.normalize('NFD').replace(/\p{Diacritic}/gu, '').toLowerCase().trim();

/** The item whose name `text` starts with (the longest), and what follows it; else the only one starting with its first word. */
export function matchByName<T>(items: readonly T[], name: (item: T) => string, text: string): { item: T; rest: string } | null {
  const typed = plain(text);
  const whole = items
    .filter((item) => { const known = plain(name(item)); return known && (typed === known || typed.startsWith(`${known} `)); })
    .sort((a, b) => name(b).length - name(a).length)[0];
  if (whole) return { item: whole, rest: text.trim().slice(name(whole).trim().length).trim() };
  const [first = '', ...others] = text.trim().split(/\s+/);
  const word = plain(first);
  const starting = word ? items.filter((item) => plain(name(item)).startsWith(word)) : [];
  return starting.length === 1 ? { item: starting[0]!, rest: others.join(' ') } : null;
}

/** A text as Telegram takes it; `raw`: as written. */
const body = (text: string, raw?: boolean) => (raw ? { text } : telegram.formatted(text));

/** A button cannot hold one of the labels, its tick included: the options are listed in the text, numbered like the buttons. */
const listed = (question: Question) => question.options.some((option) => (question.multiSelect ? TICK + option.label : option.label).length > MAX_LABEL);

/** A question's buttons: one per option, ticked when picked if several can be, then a button to send them. `at`: which question of the wait it is. */
export function questionKeyboard(choice: string, question: Question, picked: readonly string[] = [], at = 0): Button[][] {
  const numbered = listed(question);
  const rows = question.options.map((option, index) => {
    const tick = question.multiSelect && picked.includes(option.label) ? TICK : '';
    const number = numbered ? `${index + 1}. ` : '';
    return [{ text: `${tick}${number}${option.label}`.slice(0, MAX_LABEL), callback_data: `${question.multiSelect ? 'm' : 'q'}:${choice}:${index}:${at}` }];
  });
  return question.multiSelect ? [...rows, [{ text: st.messengers.send, callback_data: `v:${choice}::${at}` }]] : rows;
}

/** A question as its message says it: `head`, the options whole when their buttons cannot, and that words answer it too. */
function questionText(head: string, question: Question): string {
  const options = listed(question) ? [question.options.map((option, index) => `${index + 1}. ${option.label}`).join('\n')] : [];
  return [head, ...options, st.messengers.orReply].join('\n\n');
}

/** What a permission asks about, in words where the tool's name says little. */
function toolWords(tool = ''): string {
  const words = st.messengers;
  return new Map([[SWITCH_BROWSER_TOOL, words.switchBrowser], [KEEP_SIGNED_IN_TOOL, words.keepSignedIn], [WITH_APPROVAL_TOOL, words.withApproval], [USE_MAC_APPS_TOOL, words.useMacApps], [CONNECT_TOOL_TOOL, words.connectTool]]).get(tool) ?? tool;
}

/**
 * What a session waits for, as a message and its buttons (`choice`: the random id the buttons carry). `whole`: a
 * permission with all of its input (sessions.wholeRequest); `at`: which of its questions it is at.
 */
export function waitMessage(session: SessionInfo, wait: PermissionPrompt, choice: string, whole?: WholeRequest | null, at = 0): Draft {
  const words = st.messengers;
  const who = session.trigger ? `${displayName(session)} (${session.trigger.name})` : displayName(session);
  // no buttons: the values come as a reply to this message (Messengers.takeKeys); keys of the vault are handed over in the page only
  if (wait.secrets?.length) return { text: words.keys(who, wait.secrets, wait.detail ?? ''), buttons: [] };
  if (wait.secrets) return { text: words.keysInPage(who, (wait.keys?.stored ?? []).map((each) => each.name)), buttons: [] };
  const question = wait.questions?.[at];
  if (question) return { text: questionText(words.question(who, question.question), question), buttons: questionKeyboard(choice, question, [], at) };
  const asked = whole ?? { text: wait.detail ?? '', whole: true };
  const button = (decision: PermissionDecision, text: string): Button => ({ text, callback_data: `p:${choice}:${decision}` });
  const deny = button('deny', words.deny);
  // no button approves what is not shown
  const buttons = asked.whole ? [button('allow', words.allow), deny, ...(wait.canAlways ? [button('always', words.always)] : [])] : [deny];
  const detail = [asked.text, wait.cause, asked.whole ? '' : words.changeNotGiven].filter(Boolean).join('\n\n');
  return { text: words.permission(who, toolWords(wait.tool), detail), buttons: [buttons], raw: true };
}

export class Messengers {
  private readonly deps: MessengersDeps;
  private readonly api: typeof telegram;
  private readonly transcribe: Transcriber;
  private bots: Stored[] = [];
  /** by pipeline session, the last turn whose mention of the user was looked at (tellMentions) */
  private mentioned = new Map<string, number>();
  /** when the bots started: a session there before has its earlier mentions not sent again */
  private since = Date.now();
  private readonly problems = new Map<string, MessengerProblem>();
  private readonly polling = new Map<string, AbortController>();
  private readonly sent = new Map<string, Sent>();
  private readonly choices = new Map<string, Choice>();
  /** the choices of each limit question sent, by its key (`bot|limit|question`), in the order of its buttons */
  private readonly limitChoices = new Map<string, LimitChoice[]>();
  private readonly goes = new Map<string, GoAsk>();
  /** which session a message is about, by `bot|message`, for replies */
  private readonly about = new Map<string, string>();
  /** the keys a wait asks for, by its `bot|session|request` key like `sent`, until it is settled */
  private readonly keyWaits = new Map<string, KeyWait>();
  /** the messages that asked for keys, by `bot|message`, with their wait's key: kept once it is settled, so a late reply is deleted too */
  private readonly keyMessages = new Map<string, string>();
  /** what was last seen of each session, by `bot|session` */
  private readonly seen = new Map<string, { seq: number; busy: boolean; state: SessionInfo['state'] }>();
  /** the sessions a bot started (by `/new` or its agent): it hears of them */
  private readonly started = new Set<string>();
  /** the runs a bot said had started before they had: it follows the session that comes, or says why none did */
  private readonly scripted = new Map<TriggerRun, { botId: string; name: string }>();
  /** the sessions a bot passed a reply or an answer to a question: it hears of them like those it started, their next answer included */
  private readonly replied = new Set<string>();
  /** the sessions a bot was told to follow (`/follow`) or to leave alone (`/unfollow`), whatever else says: never both for one session */
  private readonly forced = new Map<string, FollowMode>();
  private readonly awaited = new Map<string, { after: number; started: boolean }>();
  private timer: NodeJS.Timeout | null = null;
  private stopped = false;
  /** the series of each bot, sent one after the other so that their messages never mix */
  private readonly outbox = new Map<string, Promise<unknown>>();
  /** when the last message went to each chat, by `bot|chat` */
  private readonly lastSent = new Map<string, number>();
  private ticking = false;
  /** the plain words of each bot, answered one after the other (they resume the same conversation) */
  private readonly asking = new Map<string, Promise<unknown>>();
  /** the messages of each bot, handled one after the other while its buttons are answered at once */
  private readonly inbox = new Map<string, Promise<unknown>>();
  /** the user's last plain words to each bot: what its agent passes on unchanged reaches a session as theirs */
  private readonly heard = new Map<string, string>();
  /** the wrong link codes each bot not linked yet was sent since its code was made */
  private readonly linkTries = new Map<string, number>();

  constructor(deps: MessengersDeps) {
    this.deps = deps;
    this.api = deps.api ?? telegram;
    this.transcribe = deps.transcribe ?? createTranscriber();
    const raw = readStoredJson(deps.file, Array.isArray, (message) => deps.log(`messengers: ${message}`));
    if (Array.isArray(raw)) this.bots = raw.filter((bot): bot is Stored => !!bot && typeof bot === 'object' && MESSENGER_ID.test(bot.id) && typeof bot.token === 'string').slice(0, MAX_MESSENGERS);
  }

  /** The bots as the page sees them. */
  list(): Messenger[] {
    return this.bots.map((bot) => ({
      id: bot.id, kind: bot.kind, name: bot.name, username: bot.username, linked: bot.chatId !== null,
      linkCode: bot.chatId === null ? bot.linkCode : null, allSessions: bot.allSessions, markRelayed: bot.markRelayed === true, model: bot.model, problem: this.problems.get(bot.id) ?? null,
    }));
  }

  has(id: string) { return this.bots.some((bot) => bot.id === id); }

  /** The bots' tokens, for nothing but masking them in Settings > Logs (server/server-log.ts). */
  tokens(): string[] { return this.bots.map((bot) => bot.token); }

  start() {
    this.stopped = false;
    for (const bot of this.bots) this.listen(bot);
    this.timer ??= setInterval(() => { this.tick().catch((error: unknown) => this.deps.log('messengers: cannot tell the bots', error)); }, TICK_MS);
    this.timer.unref?.();
  }

  stop() {
    this.stopped = true;
    if (this.timer) clearInterval(this.timer);
    this.timer = null;
    for (const controller of this.polling.values()) controller.abort();
    this.polling.clear();
  }

  /** Adds a bot (no `id`) or changes one; false when there are too many, or the bot is unknown. */
  save(id: string | undefined, input: MessengerInput): boolean {
    const before = id ? this.bots.find((bot) => bot.id === id) : undefined;
    if (id && !before) return false;
    if (!before && (this.bots.length >= MAX_MESSENGERS || !input.token)) return false;
    const tokenChanged = !!input.token && input.token !== before?.token;
    const bot: Stored = {
      id: before?.id ?? randomBytes(8).toString('hex'), kind: 'telegram', name: input.name, token: input.token ?? before!.token,
      // a new token is another bot: its chat is linked again
      chatId: tokenChanged ? null : before?.chatId ?? null, username: tokenChanged ? null : before?.username ?? null,
      linkCode: before?.linkCode ?? null, ...(before?.linkCodeAt !== undefined ? { linkCodeAt: before.linkCodeAt } : {}), allSessions: input.allSessions, markRelayed: input.markRelayed === true, model: input.model,
      conversation: tokenChanged ? null : before?.conversation ?? null,
      ...(!tokenChanged && before?.keyRequests ? { keyRequests: before.keyRequests } : {}),
    };
    if (tokenChanged || !before) this.newLinkCode(bot);
    const kept = before ? this.update(before, bot) : bot;
    if (!before) this.bots = [...this.bots, bot];
    this.write();
    if (tokenChanged || !before) { this.problems.delete(kept.id); this.listen(kept); }
    this.deps.onChange();
    return true;
  }

  /** A bot changed in place: its poll loop and a turn under way hold this very object, and keep writing to it. */
  private update(bot: Stored, changed: Stored): Stored {
    if (!changed.keyRequests) delete bot.keyRequests;
    return Object.assign(bot, changed);
  }

  remove(id: string) {
    if (!this.has(id)) return;
    this.polling.get(id)?.abort();
    this.polling.delete(id);
    this.problems.delete(id);
    this.bots = this.bots.filter((bot) => bot.id !== id);
    for (const kept of [this.sent, this.keyWaits, this.keyMessages]) {
      for (const key of [...kept.keys()]) if (key.startsWith(`${id}|`)) kept.delete(key);
    }
    this.write();
    this.deps.onChange();
  }

  /** A message to check the bot reaches the phone. */
  async test(id: string) {
    const bot = this.bots.find((each) => each.id === id);
    if (bot?.chatId) await this.say(bot, st.messengers.test);
  }

  /** Forgets the linked chat: a new code links another one (another phone, another account). */
  relink(id: string) {
    const bot = this.bots.find((each) => each.id === id);
    if (!bot) return;
    bot.chatId = null;
    this.newLinkCode(bot);
    bot.conversation = null;
    if (this.problems.get(id) === 'chat') this.problems.delete(id);
    this.write();
    this.deps.onChange();
  }

  private now() { return this.deps.now?.() ?? Date.now(); }

  /** A new link code for a bot not linked yet, its wrong tries forgotten. */
  private newLinkCode(bot: Stored) {
    bot.linkCode = linkCode();
    bot.linkCodeAt = this.now();
    this.linkTries.delete(bot.id);
  }

  private linkCodeFresh(bot: Stored): boolean {
    return bot.linkCode !== null && bot.linkCodeAt !== undefined && this.now() - bot.linkCodeAt < LINK_CODE_MS;
  }

  /** The codes past LINK_CODE_MS (or from a file of before) replaced, so that the page shows one that links. */
  private renewLinkCodes() {
    const stale = this.bots.filter((bot) => bot.chatId === null && !this.linkCodeFresh(bot));
    if (!stale.length) return;
    for (const bot of stale) this.newLinkCode(bot);
    this.write();
    this.deps.onChange();
  }

  /**
   * `/start <code>` from a chat while the bot is not linked: the code shown in the page, still fresh, links that chat.
   * Anything else counts as a wrong try, and the code is replaced after MAX_LINK_TRIES of them or once stale; the chat is
   * told nothing either way.
   */
  private async tryLink(bot: Stored, code: string, chatId: number) {
    if (this.linkCodeFresh(bot) && code === bot.linkCode) {
      bot.chatId = chatId;
      bot.linkCode = null;
      delete bot.linkCodeAt;
      this.linkTries.delete(bot.id);
      this.write();
      this.deps.onChange();
      await this.say(bot, st.messengers.linked(bot.name));
      return;
    }
    const tries = (this.linkTries.get(bot.id) ?? 0) + 1;
    this.linkTries.set(bot.id, tries);
    if (tries < MAX_LINK_TRIES && this.linkCodeFresh(bot)) return;
    this.newLinkCode(bot);
    this.write();
    this.deps.onChange();
  }

  /** Its agent's model from its next message on (set_model): changed in place, so that a turn under way keeps its conversation. */
  setModel(botId: string, model: string) {
    const bot = this.bots.find((each) => each.id === botId);
    if (!bot || bot.model === model) return;
    bot.model = model;
    this.write();
    this.deps.onChange();
  }

  setFollow(botId: string, sessionId: string, mode: FollowMode) {
    const key = `${botId}|${sessionId}`;
    this.forced.set(key, mode);
    if (mode === 'unfollow') this.awaited.delete(key);
  }

  /** A session's text leads with its name and a reply to it goes back to that session; with no session (the external program) the text is plain and nothing is remembered, so no reply reaches a session. */
  async notify(botId: string, sessionId: string | null, text: string) {
    const bot = this.bots.find((each) => each.id === botId);
    const session = sessionId === null ? null : this.deps.sessions().find((each) => each.id === sessionId);
    if (!bot?.chatId) throw new Error(st.messengers.notLinked);
    if (sessionId !== null && !session) throw new Error(st.messengers.sessionGone);
    const sent = await this.say(bot, session ? `${displayName(session)} : ${text}` : text);
    if (!sent.length) throw new Error(st.messengers.notSent);
    if (session) for (const message of sent) this.remember(bot, message.message_id, session.id);
  }

  async broadcast(text: string, sessionId?: string) {
    const failed = sessionId ? this.deps.sessions().find((each) => each.id === sessionId && each.state === 'error') : undefined;
    const triggers = this.deps.triggers();
    for (const bot of this.bots) {
      if (bot.chatId === null || (failed && this.follows(bot, failed, triggers))) continue;
      const sent = await this.say(bot, text);
      if (sessionId) for (const message of sent) this.remember(bot, message.message_id, sessionId);
    }
  }

  /** Asks every linked chat for a pipeline member's go: Go and No buttons, and the words replied to the ask go with the answer. */
  async askGo(runId: string, memberId: string, text: string) {
    if (!this.deps.teamGo) return;
    const words = st.messengers.go;
    for (const bot of this.bots) {
      if (bot.chatId === null) continue;
      const id = choiceId();
      const buttons = [[{ text: words.yes, callback_data: `g:${id}:go` }, { text: words.no, callback_data: `g:${id}:no` }]];
      // kept before sending: words replied to its first messages are taken while the others are on their way
      const ask: GoAsk = { botId: bot.id, runId, memberId, chatId: bot.chatId, messageId: 0, text: '', ids: [], words: '' };
      this.goes.set(id, ask);
      if (this.goes.size > KEPT_REPLIES) this.goes.delete(this.goes.keys().next().value!);
      const forget = () => { this.goes.delete(id); };
      try {
        if (!await this.sendRequest(bot, { text: `${text}\n\n${words.orReply}`, buttons }, ask, forget)) forget();
      } catch (error) {
        forget();
        this.deps.log('messengers: cannot ask for a go', error);
      }
    }
  }

  /** A go asked in a chat, by one of its messages. */
  private goAt(bot: Stored, messageId: number): GoAsk | undefined {
    for (const ask of this.goes.values()) if (ask.botId === bot.id && ask.ids.includes(messageId)) return ask;
    return undefined;
  }

  /** Gives the go (or the no) a button stands for, with the words replied before; what the button's toast says. */
  private async answerGo(bot: Stored, button: TelegramCallback, id: string, go: boolean): Promise<string | undefined> {
    const ask = this.goes.get(id);
    if (!ask || ask.botId !== bot.id || button.message?.chat.id !== bot.chatId || button.message?.message_id !== ask.messageId) return st.messengers.expired;
    this.goes.delete(id);
    const taken = await this.deps.teamGo!(ask.runId, ask.memberId, go, ask.words).catch((error: unknown) => { this.deps.log('messengers: cannot give the go', error); return false; });
    const words = st.messengers.go;
    const outcome = !taken ? st.messengers.expired : go ? words.given(ask.words) : words.refused(ask.words);
    await this.close(bot, ask, outcome);
    return taken ? undefined : st.messengers.expired;
  }

  /** Sends a file to a bot's chat (its agent's send_file). */
  async sendFile(botId: string, file: string, caption: string) {
    const bot = this.bots.find((each) => each.id === botId);
    if (!bot?.chatId) throw new Error(st.messengers.notLinked);
    await this.inTurn(bot, (send) => this.captioned(bot, send, file, caption, []));
  }

  private write() {
    writeWhole(this.deps.file, `${JSON.stringify(this.bots, null, 2)}\n`);
  }

  private setProblem(bot: Stored, problem: MessengerProblem | null) {
    if ((this.problems.get(bot.id) ?? null) === problem) return;
    if (problem) this.problems.set(bot.id, problem);
    else this.problems.delete(bot.id);
    this.deps.onChange();
  }

  /** Reads the bot's messages for as long as it is kept. */
  private listen(bot: Stored) {
    this.polling.get(bot.id)?.abort();
    const controller = new AbortController();
    this.polling.set(bot.id, controller);
    void (async () => {
      let offset = 0;
      try {
        const me = await this.api.call<{ username?: string }>(bot.token, 'getMe', {}, controller.signal);
        if (me.username && me.username !== bot.username) { bot.username = me.username; this.write(); this.deps.onChange(); }
        await this.api.call(bot.token, 'setMyCommands', { commands: COMMANDS.map((command) => ({ command, description: st.messengers.commands[command] })) }, controller.signal);
      } catch { /* told by getUpdates below */ }
      while (!controller.signal.aborted) {
        try {
          const updates = await this.api.call<TelegramUpdate[]>(bot.token, 'getUpdates', { offset, timeout: telegram.POLL_SECONDS, allowed_updates: ['message', 'callback_query'] }, controller.signal);
          if (this.problems.get(bot.id) !== 'chat') this.setProblem(bot, null);
          for (const update of updates) {
            offset = update.update_id + 1;
            if (update.callback_query) await this.handle(bot, update).catch((error: unknown) => this.deps.log('messengers: cannot handle a message', error));
            else this.enqueue(bot, update);
          }
        } catch (error) {
          if (controller.signal.aborted) return;
          const code = error instanceof telegram.TelegramError ? error.code : 0;
          this.setProblem(bot, code === 401 ? 'token' : code === 409 ? 'elsewhere' : 'network');
          await new Promise((resolve) => setTimeout(resolve, code === 401 ? 60_000 : 5000));
        }
      }
    })();
  }

  /**
   * A message handled after the bot's earlier ones, without holding up the poll loop: a voice message being transcribed
   * or a file being downloaded never keeps a button from being answered.
   */
  private enqueue(bot: Stored, update: TelegramUpdate) {
    const previous = this.inbox.get(bot.id) ?? Promise.resolve();
    this.inbox.set(bot.id, previous.then(() => this.handle(bot, update)).catch((error: unknown) => this.deps.log('messengers: cannot handle a message', error)));
  }

  private async handle(bot: Stored, update: TelegramUpdate) {
    if (update.callback_query) return this.onButton(bot, update.callback_query);
    const message = update.message;
    if (!message) return;
    const command = telegram.parseCommand(message.text ?? '');
    // a chat is linked by the code shown in Open Space; any other chat is ignored
    if (bot.chatId === null) {
      if (command?.[0] === 'start') await this.tryLink(bot, command[1], message.chat.id);
      return;
    }
    if (message.chat.id !== bot.chatId) return;
    // a reply to a request for keys holds their values: taken before anything reads or keeps the message (one of the
    // bot's commands stays a command; any other text, "/" first included, is values)
    const keyRequest = message.reply_to_message && !(command && isBotCommand(command[0])) ? this.keyRequestAt(bot, message.reply_to_message.message_id) : undefined;
    if (keyRequest !== undefined) return this.takeKeys(bot, message, keyRequest);
    const heard = message.voice ? await this.hear(bot, message) : null;
    if (message.voice && heard === null) return;
    const files = heard === null ? await this.received(bot, message) : [];
    const replyTo = message.reply_to_message && this.about.get(`${bot.id}|${message.reply_to_message.message_id}`);
    const text = heard ?? (message.text ?? message.caption ?? '').trim();
    const go = message.reply_to_message && !command && text ? this.goAt(bot, message.reply_to_message.message_id) : undefined;
    if (go) {
      go.words = text;
      return void await this.say(bot, st.messengers.go.noted, message.message_id);
    }
    const question = message.reply_to_message && !command && text ? this.questionAt(bot, message.reply_to_message.message_id) : null;
    if (question) {
      // what becomes of its message depends on all of it being there
      await question.sent.arriving;
      // gone when Telegram did not take the whole question: the words go to its session
      if (this.choices.get(question.number) === question.choice) {
        await this.answerQuestion(bot, question.number, question.choice, text);
        return;
      }
    }
    if (replyTo && !command) {
      const session = this.deps.sessions().find((each) => each.id === replyTo);
      if (!session) return void await this.say(bot, st.messengers.sessionGone);
      this.awaitReply(bot.id, session.id);
      this.deps.send(session.id, text, files);
      this.replied.add(`${bot.id}|${session.id}`);
      return void await this.say(bot, st.messengers.passed(displayName(session)), message.message_id);
    }
    if (command) return this.onCommand(bot, command[0], command[1], message);
    if (!text && !files.length) return;
    const previous = this.asking.get(bot.id) ?? Promise.resolve();
    const quote = message.reply_to_message ? (message.reply_to_message.text ?? message.reply_to_message.caption ?? '') : '';
    const turn = previous.then(() => this.ask(bot, text, files, message.message_id, quote));
    this.asking.set(bot.id, turn.catch((error: unknown) => this.deps.log('messengers: cannot answer plain words', error)));
  }

  relay(botId: string, words: string): string {
    const flat = (value: string) => value.replace(/\s+/g, ' ').trim().toLowerCase();
    const said = flat(words);
    const heard = flat(this.heard.get(botId) ?? '');
    const marked = this.bots.find((bot) => bot.id === botId)?.markRelayed === true;
    return !marked || (said && heard.includes(said)) ? words : `${words}\n\n${st.messengers.relayed}`;
  }

  awaitReply(botId: string, sessionId: string) {
    const key = `${botId}|${sessionId}`;
    if (this.forced.get(key) === 'unfollow') return;
    this.awaited.set(key, { after: this.deps.events(sessionId, 0).at(-1)?.seq ?? 0, started: false });
  }

  private async ask(bot: Stored, text: string, files: readonly string[], messageId: number, quote = '') {
    const typing = () => { void this.api.call(bot.token, 'sendChatAction', { chat_id: bot.chatId, action: 'typing' }).catch(() => undefined); };
    typing();
    const typingTimer = setInterval(typing, TYPING_MS);
    typingTimer.unref?.();
    try {
      const before = new Set(this.deps.sessions().map((session) => session.id));
      const now = this.deps.now?.() ?? Date.now();
      if (bot.conversation && now - (bot.lastAsked ?? now) > IDLE_RESET_MS) bot.conversation = null;
      bot.lastAsked = now;
      this.heard.set(bot.id, text);
      this.write();
      const words = files.length ? `${text}\n\n${st.messengers.filesSent(files)}` : text;
      const asked = `${this.context(now, quote)}\n\n${words}`;
      const { text: answer, conversation } = await this.deps.agent({ id: bot.id, model: bot.model }, asked, bot.conversation);
      if (conversation !== bot.conversation) { bot.conversation = conversation; this.write(); }
      // the sessions its agent started are followed like those of /new
      for (const session of this.deps.sessions()) if (!before.has(session.id)) this.started.add(`${bot.id}|${session.id}`);
      clearInterval(typingTimer);
      await this.say(bot, answer || st.messengers.agentSilent, messageId);
    } finally {
      clearInterval(typingTimer);
    }
  }

  private context(now: number, quote = ''): string {
    const words = st.messengers.context;
    const timeZone = this.deps.timeZone?.() ?? Intl.DateTimeFormat().resolvedOptions().timeZone;
    const time = new Intl.DateTimeFormat(words.locale, { timeZone, weekday: 'long', day: 'numeric', month: 'long', year: 'numeric', hour: '2-digit', minute: '2-digit' }).format(now);
    const clean = (value: string) => value.replace(/[<>]/g, ' ').trim();
    const sessions = this.deps.sessions().filter((session) => session.state !== 'closed').map((session) => {
      const state = st.messengers.states[session.state] ?? session.state;
      return `- ${clean(displayName(session))} · ${clean(session.cwd)} · ${state}${session.remoteSession ? ' · RC' : ''}${session.trigger ? ` · ${clean(session.trigger.name)}` : ''}`;
    });
    const folders = this.deps.folders().slice(0, MAX_CONTEXT_FOLDERS).map((folder) => `- ${clean(folder)}`);
    return [
      '<context>',
      `${words.time} : ${time} (${timeZone})`,
      `${words.sessions} :`, ...(sessions.length ? sessions : [`- ${words.none}`]),
      `${words.folders} :`, ...(folders.length ? folders : [`- ${words.none}`]),
      ...(quote.trim() ? [`${words.quote} :`, clean(quote).slice(0, MAX_QUOTE)] : []),
      '</context>',
    ].join('\n');
  }

  /**
   * A reply to a request for keys (`waitKey`: its wait): its lines are their values, in the order asked. The message is
   * deleted whatever happens, and its text goes nowhere but the session's key store: not to the session, the agent, the
   * log, nor any message of the bot, which never answers the reply itself (Telegram would quote it) but the request.
   */
  private async takeKeys(bot: Stored, message: TelegramMessage, waitKey: string) {
    const request = message.reply_to_message!.message_id;
    // asked first, whatever happens next
    const deleted = this.api.call(bot.token, 'deleteMessage', { chat_id: bot.chatId, message_id: message.message_id }).then(() => true, (error: unknown) => {
      this.deps.log('messengers: cannot delete a reply holding keys', error);
      return false;
    });
    try {
      const outcome = this.giveKeys(waitKey, message);
      // settled before anything is awaited: a tick meanwhile would say it was answered in Open Space
      await ('settle' in outcome ? this.settle(bot, waitKey, outcome.settle) : this.say(bot, outcome.say, request));
    } finally {
      if (!(await deleted)) await this.say(bot, st.messengers.keyNotDeleted, request);
    }
  }

  /** Gives the keys of a reply to their wait, if it still waits for them (synchronous: it cannot end between the check and the giving). */
  private giveKeys(waitKey: string, message: TelegramMessage): KeysOutcome {
    const words = st.messengers;
    const wait = this.keyWaits.get(waitKey);
    // given in Open Space or the turn over, even when the bot has not looked again yet
    const waiting = !!wait && this.deps.sessions().some((session) => session.id === wait.sessionId && session.permissions.some((each) => each.requestId === wait.requestId));
    if (!wait || !waiting) return { say: words.keyGone };
    if (telegram.attachedFile(message) || !message.text) return { say: words.keyAsText };
    const values = message.text.split('\n').map((line) => line.trim()).filter(Boolean);
    if (values.length !== wait.names.length) return { say: words.keyCount(wait.names.length) };
    let kept: string[];
    try {
      kept = this.deps.giveSecrets(wait.sessionId, wait.requestId, wait.names.map((name, index) => ({ name, value: values[index]! })));
    } catch {
      // nothing kept (a value too long, too many keys): said without the error, nor the values
      kept = [];
    }
    if (!kept.length) return { say: words.keyRefused };
    return { settle: words.keysGiven(kept, wait.names.filter((name) => !kept.includes(name))) };
  }

  /** The question a message of the bot asks, while it waits. */
  private questionAt(bot: Stored, messageId: number): { number: string; choice: Choice; sent: Sent } | null {
    for (const [number, choice] of this.choices) {
      const sent = this.sent.get(`${bot.id}|${choice.sessionId}|${choice.requestId}`);
      if (choice.botId === bot.id && choice.questions && sent?.ids.includes(messageId)) return { number, choice, sent };
    }
    return null;
  }

  private async hear(bot: Stored, message: TelegramMessage): Promise<string | null> {
    const words = st.messengers;
    try {
      const bytes = await this.api.download(bot.token, message.voice!.file_id);
      const text = await this.transcribe(bytes, words.context.locale);
      if (!text) {
        await this.say(bot, words.voiceEmpty, message.message_id);
        return null;
      }
      await this.say(bot, words.heard(text), message.message_id);
      return text;
    } catch (error) {
      if (error instanceof VoiceUnavailable) {
        await this.say(bot, words.voiceUnavailable(error.missing), message.message_id);
      } else {
        this.deps.log('messengers: cannot hear a voice message', error);
        await this.say(bot, words.voiceFailed, message.message_id);
      }
      return null;
    }
  }

  /** The files of a message, kept as uploads a session opens. */
  private async received(bot: Stored, message: TelegramMessage): Promise<string[]> {
    const file = telegram.attachedFile(message);
    if (!file) return [];
    try {
      return [this.deps.saveUpload(file.name, await this.api.download(bot.token, file.file_id))];
    } catch {
      await this.say(bot, st.messengers.fileTooLarge);
      return [];
    }
  }

  private async onCommand(bot: Stored, command: string, rest: string, message: TelegramMessage) {
    const words = st.messengers;
    const sessions = this.deps.sessions().filter((session) => session.state !== 'closed');
    const nameOf = (session: SessionInfo) => (sessions.some((other) => other.id !== session.id && displayName(other) === displayName(session)) ? session.name : displayName(session));
    const reply = (text: string) => this.say(bot, text, message.message_id);
    switch (command) {
      case 'start': case 'help': return reply(words.help);
      case 'sessions': {
        if (!sessions.length) return reply(words.noSessions);
        return reply(sessions.map((session) => `${nameOf(session)} · ${words.states[session.state] ?? session.state} · ${path.basename(session.cwd)}${session.trigger ? ` · ${session.trigger.name}` : ''}${session.remoteSession ? ' · RC' : ''}`).join('\n'));
      }
      case 'run': {
        const found = matchByName(this.deps.triggers(), (trigger) => trigger.name, rest);
        if (!found) return reply(words.whichTrigger(this.deps.triggers().map((trigger) => trigger.name)));
        const run = await this.deps.fire(found.item.id, found.rest || null);
        if (run.sessionId) this.started.add(`${bot.id}|${run.sessionId}`);
        else if (notStartedYet(run)) this.scripted.set(run, { botId: bot.id, name: found.item.name });
        if (run.outcome === 'started' || notStartedYet(run)) return reply(words.runStarted(found.item.name));
        return reply(run.outcome === 'queued' ? words.runQueued(found.item.name) : words.runFailed(found.item.name, run.error ?? run.outcome));
      }
      case 'new': {
        const found = matchByName(this.deps.folders(), (folder) => path.basename(folder), rest);
        if (!found?.rest) return reply(words.whichFolder(this.deps.folders().map((folder) => path.basename(folder))));
        try {
          const session = await this.deps.startSession(found.item, found.rest);
          this.started.add(`${bot.id}|${session.id}`);
          return reply(words.sessionStarted(displayName(session), path.basename(found.item)));
        } catch (error) {
          return reply(error instanceof Error ? error.message : String(error));
        }
      }
      case 'stop': case 'remote': {
        const found = matchByName(sessions, nameOf, rest);
        if (!found) return reply(words.whichSession(sessions.map(nameOf)));
        if (command === 'stop') this.deps.interrupt(found.item.id);
        else this.deps.remote(found.item.id, true);
        return reply(command === 'stop' ? words.stopped(nameOf(found.item)) : words.remoteOn(nameOf(found.item)));
      }
      case 'follow': case 'unfollow': case 'mute': {
        const found = matchByName(sessions, nameOf, rest);
        if (!found) return reply(words.whichSession(sessions.map(nameOf)));
        this.setFollow(bot.id, found.item.id, command);
        return reply(command === 'follow' ? words.following(nameOf(found.item)) : command === 'mute' ? words.muted(nameOf(found.item)) : words.unfollowed(nameOf(found.item)));
      }
      case 'reset':
        bot.conversation = null;
        this.write();
        return reply(words.reset);
      default: return reply(words.help);
    }
  }

  private async onButton(bot: Stored, button: TelegramCallback) {
    const [kind, number = '', value, at] = (button.data ?? '').split(':');
    const choice = this.choices.get(number);
    const done = (text?: string) => this.api.call(bot.token, 'answerCallbackQuery', { callback_query_id: button.id, ...(text ? { text } : {}) })
      .catch((error: unknown) => this.deps.log('messengers: cannot answer a button', error));
    if (kind === 'g') return done(await this.answerGo(bot, button, number, value === 'go'));
    if (kind === 'l') return done(await this.answerLimit(bot, button, number, value ?? ''));
    if (!choice || choice.botId !== bot.id || button.message?.chat.id !== bot.chatId) return done(st.messengers.expired);
    // Telegram does not check a press against the message's buttons: without an Allow shown, none is taken
    if (choice.offered && !choice.offered.includes(button.data!)) return done(st.messengers.expired);
    const key = `${bot.id}|${choice.sessionId}|${choice.requestId}`;
    const sent = this.sent.get(key);
    const waiting = this.deps.sessions().some((session) => session.id === choice.sessionId && session.permissions.some((each) => each.requestId === choice.requestId));
    if (!waiting || sent?.messageId !== button.message?.message_id) {
      // under an older message of a wait still there, the buttons of its last one stay good
      if (!waiting) {
        this.choices.delete(number);
        await this.settle(bot, key, st.messengers.expired);
      }
      return done(st.messengers.expired);
    }
    try {
      if (kind === 'p' && (value === 'allow' || value === 'deny' || value === 'always')) {
        this.deps.answer(choice.sessionId, choice.requestId, value);
        await this.settle(bot, key, st.messengers.decided[value]);
      } else if (choice.questions && (kind === 'q' || kind === 'm' || kind === 'v')) {
        const current = Object.keys(choice.answers).length;
        const question = choice.questions[current];
        // a button of a question already answered says nothing of the one asked now
        if (!question || Number(at) !== current) return done(st.messengers.expired);
        const label = question.options[Number(value)]?.label;
        if (kind === 'm' && label) {
          // several can be picked: ticked or unticked, sent with the last button
          choice.picked = choice.picked.includes(label) ? choice.picked.filter((each) => each !== label) : [...choice.picked, label];
          if (sent) await this.api.call(bot.token, 'editMessageReplyMarkup', { chat_id: bot.chatId, message_id: sent.messageId, reply_markup: { inline_keyboard: questionKeyboard(number, question, choice.picked, current) } });
          return done();
        }
        const answer = kind === 'v' ? choice.picked.join(', ') : label;
        if (!answer) return done(st.messengers.pickOne);
        const finished = await this.answerQuestion(bot, number, choice, answer);
        if (!finished) return done();
      } else return done(st.messengers.expired);
      this.choices.delete(number);
      return done();
    } catch (error) {
      return done(error instanceof Error ? error.message.slice(0, 190) : st.messengers.expired);
    }
  }

  /**
   * Answers the question a wait is at (a button, the ticked ones, or words replied to it). The next one takes the same
   * message when that was the only one and the new text fits, else it comes as a request of its own. True once every
   * question is answered and the session told.
   */
  private async answerQuestion(bot: Stored, number: string, choice: Choice, answer: string): Promise<boolean> {
    const questions = choice.questions ?? [];
    const asked = Object.keys(choice.answers).length;
    const question = questions[asked];
    if (!question) return false;
    choice.answers[question.question] = answer;
    choice.picked = [];
    const key = `${bot.id}|${choice.sessionId}|${choice.requestId}`;
    const next = questions[asked + 1];
    if (!next) {
      this.deps.reply(choice.sessionId, choice.requestId, choice.answers);
      this.replied.add(`${bot.id}|${choice.sessionId}`);
      this.choices.delete(number);
      await this.settle(bot, key, st.messengers.answered(Object.values(choice.answers).join(' · ')));
      return true;
    }
    const sent = this.sent.get(key);
    if (!sent) return false;
    const text = questionText(`${st.messengers.answered(answer)}\n\n${next.question}`, next);
    if (sent.ids.length > 1 || text.length > telegram.MAX_TEXT) {
      await this.askNext(bot, number, choice, sent, answer);
      return false;
    }
    try {
      await this.api.call(bot.token, 'editMessageText', { chat_id: sent.chatId, message_id: sent.messageId, ...telegram.formatted(text), reply_markup: { inline_keyboard: questionKeyboard(number, next, [], asked + 1) } });
    } catch (error) {
      // the message still asks the question before: its buttons keep answering that one
      delete choice.answers[question.question];
      throw error;
    }
    sent.text = text;
    return false;
  }

  /** The next question as a request of its own, the message of the one before closed with its answer. */
  private async askNext(bot: Stored, number: string, choice: Choice, before: Sent, answer: string) {
    const session = this.deps.sessions().find((each) => each.id === choice.sessionId);
    const wait = session?.permissions.find((each) => each.requestId === choice.requestId);
    // answered meanwhile: the next tick says so
    if (!session || !wait) return;
    await this.close(bot, before, st.messengers.answered(answer));
    const draft = waitMessage(session, wait, number, null, Object.keys(choice.answers).length);
    // not waited for: a button is answered while the question is still on its way
    this.deliver(bot, `${bot.id}|${session.id}|${wait.requestId}`, number, draft, (messageId) => this.remember(bot, messageId, session.id))
      .catch((error: unknown) => this.deps.log('messengers: cannot send the next question', error));
  }

  /** The buttons of a wait taken off, and how it was answered added. */
  private async settle(bot: Stored, key: string, outcome: string) {
    const sent = this.sent.get(key);
    this.sent.delete(key);
    this.keyWaits.delete(key);
    for (const [id, choice] of this.choices) if (`${choice.botId}|${choice.sessionId}|${choice.requestId}` === key) this.choices.delete(id);
    if (!sent) return;
    // still on its way: closed once it is all there
    await sent.arriving;
    if (sent.messageId) await this.close(bot, sent, outcome);
  }

  /** A request closed: its buttons off and `outcome` said, on its last message while it fits there, else in a reply to it. */
  private async close(bot: Stored, shown: Shown, outcome: string) {
    const failed = (error: unknown) => this.deps.log('messengers: cannot update a request', error);
    const last = { chat_id: shown.chatId, message_id: shown.messageId };
    const text = `${shown.text}\n\n${outcome}`;
    if (text.length <= telegram.MAX_TEXT) {
      await this.api.call(bot.token, 'editMessageText', { ...last, ...body(text, shown.raw) }).catch(failed);
      return;
    }
    await this.api.call(bot.token, 'editMessageReplyMarkup', { ...last, reply_markup: { inline_keyboard: [] } }).catch(failed);
    // in its turn and not waited for: a button is never kept waiting behind another series
    if (bot.chatId === shown.chatId) void this.say(bot, outcome, shown.messageId).then((under) => { for (const message of under) shown.received?.(message.message_id); });
  }

  /** Whether a linked bot follows the session: someone can answer it from a chat (its keys too). */
  followedSession(sessionId: string): boolean {
    const session = this.deps.sessions().find((each) => each.id === sessionId);
    const triggers = this.deps.triggers();
    return !!session && this.bots.some((bot) => bot.chatId !== null && this.follows(bot, session, triggers));
  }

  /** Tells the linked bots that follow the session (those told what it waits for) something about it: news of its pull requests (server/forges.ts). */
  async tellFollowers(sessionId: string, text: string) {
    const session = this.deps.sessions().find((each) => each.id === sessionId);
    if (!session) return;
    const triggers = this.deps.triggers();
    for (const bot of this.bots) if (bot.chatId !== null && this.follows(bot, session, triggers)) await this.tell(bot, session, text);
  }

  private follows(bot: Stored, session: SessionInfo, triggers: readonly Trigger[]): { done: boolean; muted?: boolean } | null {
    const key = `${bot.id}|${session.id}`;
    if (this.forced.get(key) === 'unfollow') return null;
    return this.rule(bot, session, triggers) ?? (this.awaited.has(key) ? { done: false } : null);
  }

  private rule(bot: Stored, session: SessionInfo, triggers: readonly Trigger[]): { done: boolean; muted?: boolean } | null {
    const key = `${bot.id}|${session.id}`;
    const forced = this.forced.get(key);
    if (forced === 'unfollow') return null;
    if (forced === 'mute') return { done: false, muted: true };
    if (forced === 'follow' || bot.allSessions) return { done: true };
    // with Remote Control on, the user already follows a session it started or answered in the Claude app
    const remoteOn = session.remote ? session.remote.state !== 'failed' : !!session.remoteSession;
    // one it started, or wrote to from the chat: its end is told, whatever its trigger's notifyDone says
    if ((this.started.has(key) || this.replied.has(key)) && !remoteOn) return { done: true };
    const trigger = session.trigger && triggers.find((each) => each.id === session.trigger!.id);
    return trigger?.messengers.includes(bot.id) ? { done: trigger.notifyDone } : null;
  }

  /** Tells each linked bot what changed in the sessions it follows. */
  async tick() {
    this.renewLinkCodes();
    if (this.ticking || !this.bots.some((bot) => bot.chatId !== null)) return;
    this.ticking = true;
    try {
      await this.tellBots();
    } finally {
      this.ticking = false;
    }
  }

  /** What became of the runs said to have started before they had. */
  private async tellScripted() {
    for (const [run, { botId, name }] of this.scripted) {
      if (notStartedYet(run)) continue;
      this.scripted.delete(run);
      if (run.sessionId) this.started.add(`${botId}|${run.sessionId}`);
      const bot = this.bots.find((each) => each.id === botId);
      if (bot && run.outcome === 'failed') await this.say(bot, st.messengers.runFailed(name, run.error ?? run.outcome));
    }
  }

  private async tellBots() {
    const sessions = this.deps.sessions();
    const triggers = this.deps.triggers();
    for (const key of [...this.awaited.keys()]) {
      const session = sessions.find((each) => key.endsWith(`|${each.id}`));
      if (!session || session.state === 'closed') this.awaited.delete(key);
    }
    await this.tellScripted();
    const ids = new Set(sessions.map((session) => session.id));
    const gone = (key: string) => !ids.has(key.slice(key.indexOf('|') + 1));
    for (const kept of [this.seen, this.forced]) for (const key of [...kept.keys()]) if (gone(key)) kept.delete(key);
    for (const kept of [this.started, this.replied]) for (const key of [...kept]) if (gone(key)) kept.delete(key);
    for (const bot of this.bots) {
      if (bot.chatId === null) continue;
      try {
        await this.tellBot(bot, sessions, triggers);
        if (this.problems.get(bot.id) === 'chat') this.setProblem(bot, null);
      } catch (error) {
        if (error instanceof telegram.TelegramError && error.code === 403) this.setProblem(bot, 'chat');
        else this.deps.log('messengers: cannot tell a bot', error);
      }
    }
    await this.tellMentions(sessions, triggers);
  }

  /** What one linked bot is told on a tick: a failure stops this bot only, the others are still told. */
  private async tellBot(bot: Stored, sessions: readonly SessionInfo[], triggers: readonly Trigger[]) {
    const pending = new Set<string>();
    for (const session of sessions) {
      const follow = this.follows(bot, session, triggers);
      if (!follow) continue;
      for (const wait of session.permissions) {
        const key = `${bot.id}|${session.id}|${wait.requestId}`;
        pending.add(key);
        if (!this.sent.has(key)) await this.sendWait(bot, session, wait, key);
      }
      await this.news(bot, session, follow.done, !follow.muted);
    }
    for (const question of this.deps.limitQuestions?.() ?? []) {
      const key = `${bot.id}|limit|${question.id}`;
      pending.add(key);
      if (!this.sent.has(key)) await this.sendLimit(bot, question, key);
    }
    for (const key of [...this.sent.keys()]) {
      if (key.startsWith(`${bot.id}|`) && !pending.has(key)) await this.settle(bot, key, st.messengers.answeredElsewhere);
    }
  }

  /**
   * A pipeline's agent or lead that ends a turn naming the user (`@Name`) wants them: its message goes to every linked
   * chat, as a pipeline's KO does, and a reply to it goes back to that agent. Nobody follows a pipeline's sessions
   * otherwise. A chat that follows the session already has the end of the turn; a turn is sent once.
   */
  private async tellMentions(sessions: readonly SessionInfo[], triggers: readonly Trigger[]) {
    const user = this.deps.user?.().trim() ?? '';
    if (!user) return;
    for (const session of sessions) {
      if (!session.team || session.state !== 'wait') continue;
      const told = this.mentioned.get(session.id);
      // there before the bots started: what it said then is not news
      if (told === undefined && session.createdAt < this.since) { this.mentioned.set(session.id, session.lastSeq); continue; }
      if (told !== undefined && told >= session.lastSeq) continue;
      this.mentioned.set(session.id, session.lastSeq);
      // the start and the end of its last text: a mention is at the one or the other
      const words = this.deps.lastWords(session.id);
      if (!mentions([session.lastMessage, words].filter(Boolean).join('\n'), user)) continue;
      // sent once: the start is in the end already, unless there is no end
      const said = words || session.lastMessage!;
      for (const bot of this.bots) {
        if (bot.chatId === null || this.follows(bot, session, triggers)?.done) continue;
        await this.tell(bot, session, st.messengers.mentioned(session.team.name, displayName(session), said));
      }
    }
    for (const id of [...this.mentioned.keys()]) if (!sessions.some((session) => session.id === id)) this.mentioned.delete(id);
  }

  /** A usage limit's question, once per bot: one button per choice, answered for all its sessions (onButton, kind 'l'). */
  private async sendLimit(bot: Stored, question: LimitQuestion, key: string) {
    const options = this.deps.limitOptions?.(question) ?? [];
    const words = this.deps.limitWords?.(question);
    // only waiting left: nothing to ask
    if (!words || !options.some((option) => option.choice !== 'wait')) return;
    this.limitChoices.set(key, options.map((option) => option.choice));
    const text = `${words.title}. ${words.body}`;
    const buttons = options.map((option, index) => [{ text: option.text.slice(0, MAX_LABEL), callback_data: `l:${question.id}:${index}` }]);
    this.sent.set(key, { chatId: bot.chatId!, messageId: 0, text, ids: [] });
    try {
      const message = await this.sendOne(bot, { ...telegram.formatted(text), reply_markup: { inline_keyboard: buttons } });
      // not sent: asked again on a next tick
      if (!message) {
        this.sent.delete(key);
        this.limitChoices.delete(key);
        return;
      }
      this.sent.set(key, { chatId: message.chat.id, messageId: message.message_id, text, ids: [message.message_id] });
    } catch (error) {
      this.sent.delete(key);
      this.limitChoices.delete(key);
      throw error;
    }
  }

  private async answerLimit(bot: Stored, button: TelegramCallback, questionId: string, index: string): Promise<string | undefined> {
    const key = `${bot.id}|limit|${questionId}`;
    const choice = this.limitChoices.get(key)?.[Number(index)];
    if (!choice || button.message?.chat.id !== bot.chatId || this.sent.get(key)?.messageId !== button.message?.message_id) return st.messengers.expired;
    if (!this.deps.limitAnswer?.(questionId, choice)) return st.messengers.expired;
    this.limitChoices.delete(key);
    await this.settle(bot, key, st.messengers.limitDone);
    return undefined;
  }

  private async sendWait(bot: Stored, session: SessionInfo, wait: PermissionPrompt, key: string) {
    const choice = choiceId();
    const draft = waitMessage(session, wait, choice, this.deps.wholeRequest?.(session.id, wait.requestId));
    const offered = draft.raw ? { offered: draft.buttons.flat().map((each) => each.callback_data) } : {};
    if (draft.buttons.length) this.choices.set(choice, { botId: bot.id, sessionId: session.id, requestId: wait.requestId, ...(wait.questions ? { questions: wait.questions } : {}), answers: {}, picked: [], ...offered });
    if (wait.secrets?.length) this.keyWaits.set(key, { sessionId: session.id, requestId: wait.requestId, names: wait.secrets });
    // a reply to a request for keys is never routed to the session (takeKeys)
    await this.deliver(bot, key, choice, draft, (messageId) => (wait.secrets?.length ? this.rememberKeys(bot, messageId, key) : this.remember(bot, messageId, session.id)));
  }

  /** A wait's request sent and kept under `key`, so that it is sent once; forgotten when nothing was shown, to be sent again. */
  private async deliver(bot: Stored, key: string, choice: string, draft: Draft, received: (messageId: number) => void) {
    // kept before sending: the next tick does not send it twice while this one waits for Telegram
    const sent: Sent = { chatId: bot.chatId!, messageId: 0, text: '', ids: [], raw: draft.raw, received };
    this.sent.set(key, sent);
    const forget = () => {
      // settled meanwhile: all of it is forgotten already
      if (this.sent.get(key) !== sent) return;
      this.sent.delete(key);
      this.keyWaits.delete(key);
      this.choices.delete(choice);
    };
    const sending = this.sendRequest(bot, draft, sent, () => { this.choices.delete(choice); });
    sent.arriving = sending.catch(() => undefined);
    try {
      // null: the series ended, the bot removed, relinked or stopped
      if (!await sending) forget();
    } catch (error) {
      forget();
      throw error;
    }
  }

  /**
   * A request, in one turn of the bot's queue: its text whole, in numbered messages with the buttons under the last, each
   * sent once the one before is there; past MAX_PARTS, a file and the buttons under a message after it. `shown` is filled
   * as they arrive. One refused after the first, or the file: no more of it goes, `refused` takes the buttons back and a
   * last message says to answer in Atrium. Throws when nothing was shown; null when the series ended (inTurn).
   */
  private sendRequest(bot: Stored, draft: Draft, shown: Shown, refused: () => void): Promise<boolean | null> {
    return this.inTurn(bot, async (send) => {
      const arrived = (message: TelegramMessage, text: string) => {
        Object.assign(shown, { chatId: message.chat.id, text });
        shown.ids.push(message.message_id);
        shown.received?.(message.message_id);
      };
      const say = async (text: string, buttons: Button[][] = []) => {
        const keyboard = buttons.length ? { reply_markup: { inline_keyboard: buttons } } : {};
        arrived(await send((chatId) => this.api.call<TelegramMessage>(bot.token, 'sendMessage', { chat_id: chatId, ...body(text, draft.raw), ...keyboard })), text);
      };
      const title = draft.text.split('\n', 1)[0]!;
      const parts = surelyInFile(draft.text) ? [] : telegram.pieces(draft.text);
      const inFile = !parts.length || parts.length > MAX_PARTS;
      try {
        if (inFile) {
          arrived(await send((chatId) => this.api.sendText(bot.token, chatId, 'request.txt', draft.text)), '');
          await say(`${title}\n\n${st.messengers.inFileAbove}`, draft.buttons);
        } else {
          for (const [index, part] of parts.entries()) await say(part, index === parts.length - 1 ? draft.buttons : []);
        }
      } catch (error) {
        // the first message refused, nothing is shown: as any message, it is sent again later
        if (error === SERIES_ENDED || (!inFile && !shown.ids.length)) throw error;
        this.deps.log('messengers: cannot send a whole request', error);
        // no button approves what was not received whole
        refused();
        await say(`${title}\n\n${st.messengers.notWhole}`);
      }
      shown.messageId = shown.ids.at(-1)!;
      return true;
    });
  }

  /** The files a session sent since last time, and whether it finished or stopped on an error. */
  private async news(bot: Stored, session: SessionInfo, tellDone: boolean, tellFiles: boolean) {
    const key = `${bot.id}|${session.id}`;
    const before = this.seen.get(key);
    const events = this.deps.events(session.id, before?.seq ?? 0);
    const seq = events.at(-1)?.seq ?? before?.seq ?? 0;
    this.seen.set(key, { seq, busy: busy(session), state: session.state });
    const answered = this.answered(key, session.id);
    if (answered) this.seen.set(key, { seq, busy: false, state: session.state });
    if (!before) {
      if (answered) await this.tell(bot, session, st.messengers.done(displayName(session), this.deps.lastWords(session.id)));
      return;
    }
    for (const { ev } of events) {
      if (ev.k !== 'files' || !tellFiles) continue;
      for (const file of ev.files) {
        const stored = file.stored && this.deps.attachment(file.stored);
        if (!stored) continue;
        const sent: TelegramMessage[] = [];
        await this.inTurn(bot, (send) => this.captioned(bot, send, stored, `${displayName(session)} : ${ev.caption ?? file.title}`, sent))
          .catch((error: unknown) => this.deps.log('messengers: cannot send a file', error));
        for (const message of sent) this.remember(bot, message.message_id, session.id);
      }
    }
    if (session.state === 'error' && before.state !== 'error') {
      this.awaited.delete(key);
      await this.tell(bot, session, st.messengers.failed(displayName(session)));
    } else if (answered || (tellDone && before.busy && session.state === 'wait' && !this.deps.quiet?.(session.id))) {
      await this.tell(bot, session, st.messengers.done(displayName(session), this.deps.lastWords(session.id)));
    }
  }

  private answered(key: string, sessionId: string): boolean {
    const awaited = this.awaited.get(key);
    if (!awaited) return false;
    const events = this.deps.events(sessionId, awaited.after);
    for (const { ev } of events) {
      if (ev.k === 'start') awaited.started = true;
      else if (ev.k === 'end' && awaited.started) {
        this.awaited.delete(key);
        return true;
      }
    }
    awaited.after = events.at(-1)?.seq ?? awaited.after;
    return false;
  }

  private async tell(bot: Stored, session: SessionInfo, text: string) {
    for (const message of await this.say(bot, text)) this.remember(bot, message.message_id, session.id);
  }

  private async say(bot: Stored, source: string, replyTo?: number): Promise<TelegramMessage[]> {
    if (bot.chatId === null) return [];
    const sent: TelegramMessage[] = [];
    try {
      await this.inTurn(bot, (send) => this.sendWhole(bot, send, source, sent, replyTo));
    } catch (error) {
      this.deps.log('messengers: cannot send', error);
    }
    return sent;
  }

  /**
   * Runs `job` after the bot's earlier ones, so that the messages of two series never mix. Null when the series ended on
   * the way: the bot removed, linked to another chat, or the bots stopped. A job never calls inTurn: it would wait for
   * itself.
   */
  private inTurn<T>(bot: Stored, job: (send: Send) => Promise<T>): Promise<T | null> {
    const chatId = bot.chatId;
    const key = `${bot.id}|${chatId}`;
    // a group takes 20 messages a minute
    const gap = this.api.GAP_MS * ((chatId ?? 0) < 0 ? 3 : 1);
    const send: Send = async (message) => {
      const due = (this.lastSent.get(key) ?? -Infinity) + gap;
      // a timer may fire a little early
      while (performance.now() < due) await new Promise((resolve) => setTimeout(resolve, Math.ceil(due - performance.now())).unref());
      if (this.stopped || chatId === null || bot.chatId !== chatId || !this.bots.includes(bot)) throw SERIES_ENDED;
      try {
        return await message(chatId);
      } finally {
        this.lastSent.set(key, performance.now());
      }
    };
    const turn = (this.outbox.get(bot.id) ?? Promise.resolve()).then(() => job(send)).catch((error: unknown) => {
      if (error === SERIES_ENDED) return null;
      throw error;
    });
    this.outbox.set(bot.id, turn.catch(() => undefined));
    return turn;
  }

  /** One message, in its turn. */
  private sendOne(bot: Stored, body: Record<string, unknown>): Promise<TelegramMessage | null> {
    return this.inTurn(bot, (send) => send((chatId) => this.api.call<TelegramMessage>(bot.token, 'sendMessage', { chat_id: chatId, ...body })));
  }

  /** A text, whole, within a turn: numbered messages when it is long, a file past MAX_PARTS of them. What went is added to `sent`. */
  private async sendWhole(bot: Stored, send: Send, source: string, sent: TelegramMessage[], replyTo?: number) {
    const text = withoutFormats(source);
    const parts = surelyInFile(text) ? [] : telegram.pieces(text);
    const message = async (part: string, first: boolean) => {
      const reply = first && replyTo ? { reply_parameters: { message_id: replyTo, allow_sending_without_reply: true } } : {};
      sent.push(await send((chatId) => this.api.call<TelegramMessage>(bot.token, 'sendMessage', { chat_id: chatId, ...telegram.formatted(part), ...reply })));
    };
    if (!parts.length || parts.length > MAX_PARTS) {
      // what the first piece would hold, without its number, then all of it in the file
      const [start] = telegram.split(text.slice(0, 2 * telegram.PIECE), telegram.PIECE - 8);
      await message(`${start}\n\n${st.messengers.continuedInFile}`, true);
      sent.push(await send((chatId) => this.api.sendText(bot.token, chatId, 'message.txt', text)));
      return;
    }
    for (const [index, part] of parts.entries()) await message(part, index === 0);
  }

  /** A file and its caption, within a turn: a caption too long for Telegram goes first, as any text, and the file bare. */
  private async captioned(bot: Stored, send: Send, file: string, caption: string, sent: TelegramMessage[]) {
    const long = caption.length > telegram.MAX_CAPTION;
    if (long) await this.sendWhole(bot, send, caption, sent);
    sent.push(await send((chatId) => this.api.sendFile(bot.token, chatId, file, long ? '' : caption)));
  }

  private remember(bot: Stored, messageId: number, sessionId: string) {
    this.about.set(`${bot.id}|${messageId}`, sessionId);
    if (this.about.size > KEPT_REPLIES) this.about.delete(this.about.keys().next().value!);
  }

  private rememberKeys(bot: Stored, messageId: number, waitKey: string) {
    this.keyMessages.set(`${bot.id}|${messageId}`, waitKey);
    if (this.keyMessages.size > KEPT_REPLIES) this.keyMessages.delete(this.keyMessages.keys().next().value!);
    bot.keyRequests = [...(bot.keyRequests ?? []), messageId].slice(-KEPT_REPLIES);
    this.write();
  }

  /** The wait a request for keys was about; '' when only the disk remembers it (before a restart): no longer awaited. */
  private keyRequestAt(bot: Stored, messageId: number): string | undefined {
    return this.keyMessages.get(`${bot.id}|${messageId}`) ?? (bot.keyRequests?.includes(messageId) ? '' : undefined);
  }
}

/** The bot's commands, in English like Telegram's own. */
export const COMMANDS = ['sessions', 'run', 'new', 'stop', 'remote', 'follow', 'mute', 'unfollow', 'reset', 'help'] as const;
/** One of the bot's commands, or /start. */
const isBotCommand = (name: string) => name === 'start' || (COMMANDS as readonly string[]).includes(name);
