// What Claude Code spent on this computer, read from its own transcripts (~/.claude/projects, see server/common/src/usage/) and
// priced at Anthropic's public API list prices: an estimate of what the same tokens would cost on the API, not a bill
// (a Pro or Max plan pays a flat price). Shared because the page prices and adds up the rows the server sends.

import type { AgentBucket } from './agent-usage.ts';
import { MODEL_PRICES } from './model-prices-data.ts';

/** The tokens of one or more answers, by kind: cache writes are split by how long they are kept (5 min or 1 h). */
export interface Tokens { input: number; output: number; cacheWrite5m: number; cacheWrite1h: number; cacheRead: number }

export const NO_TOKENS: Tokens = { input: 0, output: 0, cacheWrite5m: 0, cacheWrite1h: 0, cacheRead: 0 };

/** One model's spending on one local day ("YYYY-MM-DD"): `fast` answers (fast mode) are counted apart, at twice the price. */
export interface ModelDay { day: string; model: string; fast?: true; tokens: Tokens; turns: number }
/** One project's (its folder) spending on one day: tokens by model, to be priced. */
export interface ProjectDay { day: string; project: string; model: string; fast?: true; tokens: Tokens }
/** One project's spending with one model in one hour (`hour`: its start, epoch ms), for the last `RECENT_HOURS` hours. */
export interface ModelHour { hour: number; project: string; model: string; fast?: true; tokens: Tokens; turns: number }
/** Activity in one local hour of one day: minutes in which a session wrote something (agents at work, summed over sessions). */
export interface ActiveHour { day: string; hour: number; minutes: number }
/** One Claude Code conversation: its folder, when it was active, and how many minutes; sub-agents count with it. */
export interface ConversationSpan { id: string; project: string; start: number; end: number; minutes: number; days: string[] }

/**
 * The prompt cache rebuilds of one project's main conversations (sub-agents left out) with one model on one day
 * (shared/cache.ts): how many answers wrote again what was cached, and what that cost above reading it, in dollars.
 */
export interface RebuildDay { day: string; project: string; model: string; count: number; usd: number }

/** What the usage view shows, for the last `DAYS` days. `scanning`: the first reading of the transcripts is still going. */
export interface CostReport {
  generatedAt: number;
  scanning: boolean;
  models: ModelDay[];
  projects: ProjectDay[];
  /** the hours of the last day: the current hour and the 23 before it (absent from a server older than this field) */
  recent?: ModelHour[];
  hours: ActiveHour[];
  conversations: ConversationSpan[];
  /** the cache rebuilds; always sent by the server, optional only for reports written by hand in the page's tests */
  rebuilds?: RebuildDay[];
  /** the turns Snowkite saw on sessions run on another agent than Claude Code (shared/agent-usage.ts); absent from a server older than this field */
  agents?: AgentBucket[];
}

export const USAGE_DAYS = 90;
export const RECENT_HOURS = 24;
export const HOUR_MS = 3_600_000;

/** Dollars per million tokens: input, output, cache read. Cache writes are 1.25 x input for 5 min, 2 x for 1 h. */
interface Price { input: number; output: number; cacheRead: number; peak?: 'deepseek' }

/**
 * Anthropic's list prices (claude.com/pricing, as of 2026-10), by model id prefix: the first that matches wins, so
 * longer prefixes come first. Unknown models are left unpriced rather than guessed.
 * Other providers that Claude Code can reach through an Anthropic-compatible endpoint (ANTHROPIC_BASE_URL) follow.
 */
const PRICES: readonly (readonly [string, Price])[] = [
  ['claude-fable-5-2', { input: 8, output: 40, cacheRead: 0.2 }],
  ['claude-mythos-5-2', { input: 8, output: 40, cacheRead: 0.2 }],
  ['claude-fable-5-1', { input: 10, output: 50, cacheRead: 0.25 }],
  ['claude-mythos-5-1', { input: 10, output: 50, cacheRead: 0.25 }],
  ['claude-fable-5', { input: 10, output: 50, cacheRead: 1 }],
  ['claude-mythos-5', { input: 10, output: 50, cacheRead: 1 }],
  ['claude-opus-5-6', { input: 4, output: 20, cacheRead: 0.2 }],
  ['claude-opus-5-5', { input: 4, output: 20, cacheRead: 0.2 }],
  ['claude-opus-5', { input: 5, output: 25, cacheRead: 0.5 }],
  ['claude-opus-4-8', { input: 5, output: 25, cacheRead: 0.5 }],
  ['claude-opus-4-7', { input: 5, output: 25, cacheRead: 0.5 }],
  ['claude-opus-4-6', { input: 5, output: 25, cacheRead: 0.5 }],
  ['claude-opus-4-5', { input: 5, output: 25, cacheRead: 0.5 }],
  ['claude-opus-4', { input: 15, output: 75, cacheRead: 1.5 }],
  ['claude-sonnet-5-6', { input: 2, output: 10, cacheRead: 0.1 }],
  ['claude-sonnet-5-5', { input: 2, output: 10, cacheRead: 0.1 }],
  ['claude-sonnet-5', { input: 2, output: 10, cacheRead: 0.2 }],
  ['claude-sonnet-4', { input: 3, output: 15, cacheRead: 0.3 }],
  ['claude-3-7-sonnet', { input: 3, output: 15, cacheRead: 0.3 }],
  ['claude-haiku-5-5', { input: 0.1, output: 0.5, cacheRead: 0.01 }],
  ['claude-haiku-4-5', { input: 1, output: 5, cacheRead: 0.1 }],
  ['claude-3-5-haiku', { input: 0.8, output: 4, cacheRead: 0.08 }],
  // DeepSeek (api-docs.deepseek.com/quick_start/pricing, as of 2026-12): no cache writes, a cache miss is plain input.
  ['deepseek-v4-pro', { input: 0.66, output: 1.98, cacheRead: 0.022, peak: 'deepseek' }],
  ['deepseek-v4-flash', { input: 0.15, output: 0.6, cacheRead: 0.003, peak: 'deepseek' }],
  ['deepseek-flash', { input: 0.15, output: 0.6, cacheRead: 0.003, peak: 'deepseek' }],
  // OpenRouter (openrouter.ai/api/v1/models/mistralai/mistral-5-flash/endpoints, as of 2026-12-22): the price before the
  // 50 % discount of the day, at the dearer of its two routes.
  ['mistral-5-flash', { input: 0.21, output: 0.6, cacheRead: 0.025 }],
  ['mistral-5-nano', { input: 0.105, output: 0.3, cacheRead: 0.0125 }],
];

export function modelKey(model: string): string {
  return model.toLowerCase().replace(/^.*\//, '').replace(/^(?:[a-z]{2,6}\.)?anthropic\./, '').replace(/@.*$/, '').replace(/-v\d+:\d+$/, '').replace(/\./g, '-');
}

export const isClaudeModel = (model: string) => modelKey(model).startsWith('claude-');

const FREE: Price = { input: 0, output: 0, cacheRead: 0 };
const VARIANT = /\[\w+\]$|:[\w-]+$/;
const DATED = /-20\d{6}$/;
const EFFORT = /-(?:minimal|low|medium|high|xhigh)$/;

function listedPrice(key: string): Price | undefined {
  const plain = key.replace(VARIANT, '');
  const undated = plain.replace(DATED, '');
  const name = [plain, undated, undated.replace(EFFORT, '')].find((each) => Object.hasOwn(MODEL_PRICES, each));
  if (!name) return undefined;
  const [input, output, cacheRead] = MODEL_PRICES[name];
  return { input, output, cacheRead };
}

const priceOf = (model: string) => {
  const key = modelKey(model);
  if (key.endsWith(':free')) return FREE;
  return PRICES.find(([prefix]) => key.startsWith(prefix))?.[1] ?? listedPrice(key);
};

export const isPriced = (model: string) => priceOf(model) !== undefined;

export function isDeepSeekPeak(at: number): boolean {
  const date = new Date(at);
  const day = date.getUTCDay();
  const hour = date.getUTCHours();
  return day !== 0 && day !== 6 && ((hour >= 1 && hour < 4) || (hour >= 6 && hour < 10));
}

/** What each kind of tokens cost in dollars at the model's list price (cache writes of both lengths together), 0 for a model without one. */
export function costParts(model: string, tokens: Tokens, fast = false, at?: number): { input: number; cacheWrite: number; cacheRead: number; output: number } {
  const price = priceOf(model);
  if (!price) return { input: 0, cacheWrite: 0, cacheRead: 0, output: 0 };
  const times = (fast ? 2 : 1) * (price.peak === 'deepseek' && at !== undefined && isDeepSeekPeak(at) ? 2 : 1);
  const dollars = (count: number, perMillion: number) => ((count * perMillion) / 1_000_000) * times;
  return {
    input: dollars(tokens.input, price.input),
    cacheWrite: dollars(tokens.cacheWrite5m * 1.25 + tokens.cacheWrite1h * 2, price.input),
    cacheRead: dollars(tokens.cacheRead, price.cacheRead),
    output: dollars(tokens.output, price.output),
  };
}

/** What the tokens cost in dollars at the model's list price, 0 for a model without one. */
export function costOf(model: string, tokens: Tokens, fast = false, at?: number): number {
  const parts = costParts(model, tokens, fast, at);
  return parts.input + parts.cacheWrite + parts.cacheRead + parts.output;
}

/** What the cache saved, in dollars, against paying every cached token as plain input, its writes' extra cost taken off; 0 for a model without a price. */
export function cacheSavingsOf(model: string, tokens: Tokens, fast = false): number {
  const price = priceOf(model);
  if (!price) return 0;
  const saved = tokens.cacheRead * (price.input - price.cacheRead) - (tokens.cacheWrite5m * 0.25 + tokens.cacheWrite1h) * price.input;
  return (Math.max(0, saved) / 1_000_000) * (fast ? 2 : 1);
}

export const totalTokens = (tokens: Tokens) => tokens.input + tokens.output + tokens.cacheWrite5m + tokens.cacheWrite1h + tokens.cacheRead;

export function addTokens(sum: Tokens, more: Tokens): Tokens {
  return {
    input: sum.input + more.input, output: sum.output + more.output, cacheWrite5m: sum.cacheWrite5m + more.cacheWrite5m,
    cacheWrite1h: sum.cacheWrite1h + more.cacheWrite1h, cacheRead: sum.cacheRead + more.cacheRead,
  };
}

/** "claude-opus-5-5" as people say it: "Opus 5.5" (an unknown id is shown as it is, without "claude-"). */
export function modelName(model: string): string {
  const known = /^claude-(fable|mythos|opus|sonnet|haiku)-(\d+)(?:-(\d))?(?:-\d{8})?$/.exec(model);
  if (known) return `${known[1][0].toUpperCase()}${known[1].slice(1)} ${known[2]}${known[3] ? `.${known[3]}` : ''}`;
  const legacy = /^claude-(\d)-(\d)-(sonnet|haiku|opus)/.exec(model);
  if (legacy) return `${legacy[3][0].toUpperCase()}${legacy[3].slice(1)} ${legacy[1]}.${legacy[2]}`;
  return model.replace(/^claude-/, '');
}

/** The model's family, for its colour in the charts. */
export function modelFamily(model: string): 'fable' | 'opus' | 'sonnet' | 'haiku' | 'other' {
  const family = /(fable|mythos|opus|sonnet|haiku)/.exec(model)?.[1];
  return family === 'mythos' ? 'fable' : (family as 'fable' | 'opus' | 'sonnet' | 'haiku' | undefined) ?? 'other';
}

/** The local day of a time, "YYYY-MM-DD". */
export function dayOf(time: number): string {
  const date = new Date(time);
  return `${date.getFullYear()}-${String(date.getMonth() + 1).padStart(2, '0')}-${String(date.getDate()).padStart(2, '0')}`;
}
