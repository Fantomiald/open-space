// The messengers: a chat app (Telegram, Discord or Slack) where the user follows and drives Snowkite from the phone. A bot the
// user made sends what the sessions wait for (with buttons to answer), what they finished and the files they send;
// the user answers, writes to a session, or asks in plain words a small agent that drives Snowkite (server/src/messengers/).

export const MESSENGER_KINDS = ['telegram', 'discord', 'slack'] as const;
export type MessengerKind = (typeof MESSENGER_KINDS)[number];
export const MESSENGER_NAMES: Record<MessengerKind, string> = { telegram: 'Telegram', discord: 'Discord', slack: 'Slack' };
export const isMessengerKind = (value: unknown): value is MessengerKind => (MESSENGER_KINDS as readonly unknown[]).includes(value);

/** A bot as the page sees it: never its token. */
export interface Messenger {
  id: string;
  kind: MessengerKind;
  name: string;
  /** its @username, once Telegram said it */
  username: string | null;
  /** where it is added to a server, once Discord said it */
  install?: string;
  /** where its private chat opens */
  chat?: string;
  /** a chat is linked: only that one is listened to */
  linked: boolean;
  /** what to send it (`/start <code>`) to link the chat, while none is */
  linkCode: string | null;
  /** it hears of every session, not only the runs of the triggers that name it */
  allSessions: boolean;
  /** what its agent passes on that is not a copy of the user's words reaches a session marked as relayed */
  markRelayed: boolean;
  /** the model of the agent answering plain words ('' : Haiku) */
  model: string;
  /** why it cannot reach Telegram now: its token refused, another program reading the same bot, no network, or its chat refusing its messages (the bot blocked) */
  problem: MessengerProblem | null;
}

/** What the user gives to add a bot, or to change one (the token only when adding or replacing it). */
export interface MessengerInput { kind?: MessengerKind; name: string; token?: string; appToken?: string; allSessions: boolean; markRelayed?: boolean; model: string }

export type MessengerProblem = 'token' | 'elsewhere' | 'network' | 'chat';

export const MESSENGER_ID = /^[a-z0-9]{8,32}$/;
export const MAX_MESSENGERS = 10;
export const MAX_MESSENGER_NAME = 40;
/** The token @BotFather gives: the bot's number, a colon, then its secret. */
export const TELEGRAM_TOKEN = /^\d{5,16}:[\w-]{30,80}$/;
const TOKENS: Record<MessengerKind, RegExp> = { telegram: TELEGRAM_TOKEN, discord: /^[\w-]{20,40}\.[\w-]{5,10}\.[\w-]{20,80}$/, slack: /^xoxb-[\w-]{20,250}$/ };
const SLACK_APP_TOKEN = /^xapp-[\w-]{20,250}$/;
/** The agent's model by default: quick and cheap, enough to understand a request and call Snowkite's tools. */
export const MESSENGER_MODEL = 'haiku';
/** The models its agent switches to when asked (set_model). */
export const MESSENGER_MODELS = ['haiku', 'sonnet', 'opus'] as const;
const MODEL_NAME = /^[\w.[\]-]{0,80}$/;

export const FOLLOW_MODES = ['follow', 'unfollow', 'mute'] as const;
export type FollowMode = (typeof FOLLOW_MODES)[number];

export type MessengerError = 'token' | 'appToken' | 'model' | 'tooMany' | 'unknown';

const isRecord = (value: unknown): value is Record<string, unknown> => typeof value === 'object' && value !== null && !Array.isArray(value);

/** A bot's input from the page; `adding`: a token is then required. */
export function parseMessengerInput(raw: unknown, adding: boolean): { input: MessengerInput } | { error: MessengerError } {
  if (!isRecord(raw)) return { error: 'token' };
  const kind = raw.kind === undefined ? 'telegram' : raw.kind;
  if (!isMessengerKind(kind)) return { error: 'unknown' };
  // a bot without a name is called after its app
  const name = (typeof raw.name === 'string' ? raw.name.trim().slice(0, MAX_MESSENGER_NAME) : '') || MESSENGER_NAMES[kind];
  const token = typeof raw.token === 'string' ? raw.token.trim() : undefined;
  const appToken = kind === 'slack' && typeof raw.appToken === 'string' ? raw.appToken.trim() : undefined;
  const connecting = adding || !!token || !!appToken;
  if (connecting && !TOKENS[kind].test(token ?? '')) return { error: 'token' };
  if (connecting && kind === 'slack' && !SLACK_APP_TOKEN.test(appToken ?? '')) return { error: 'appToken' };
  const model = typeof raw.model === 'string' ? raw.model.trim() : '';
  if (!MODEL_NAME.test(model)) return { error: 'model' };
  return { input: { kind, name, ...(token ? { token } : {}), ...(appToken ? { appToken } : {}), allSessions: raw.allSessions === true, markRelayed: raw.markRelayed === true, model } };
}

/** The bots a trigger names, as given: known ids only, without doubles. */
export function parseMessengerIds(raw: unknown): string[] | null {
  if (!Array.isArray(raw) || raw.length > MAX_MESSENGERS || !raw.every((id) => typeof id === 'string' && MESSENGER_ID.test(id))) return null;
  return [...new Set(raw as string[])];
}
