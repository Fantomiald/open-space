// A tag for a new session, from its first message (Preferences.autoTag): one or two words, asked of Haiku in a
// `claude -p` of its own, outside any folder so that no settings, hooks, plugins or MCP servers are loaded. Checked
// with 2.1.309: about 4 s and less than a cent per tag, through the user's own Claude Code login.
import { spawn } from 'node:child_process';
import os from 'node:os';
import { claudeCommand, type ClaudeBinary } from './claude-process.ts';
import { signalTree } from './process-tree.ts';
import { asString, isJson } from './json.ts';
import { foldTag, MAX_TAG } from '../shared/tags.ts';

/** The tag for a first message, or null when it has no subject yet or the call failed. */
export type Tagger = (message: string, rule?: string, choices?: readonly string[]) => Promise<string | null>;

const TIME_LIMIT_MS = 30_000;
/** Enough of a long message to tell what it is about. */
const MAX_MESSAGE = 2000;
/** Past this many words the model wrote a sentence (« Je n'ai pas assez de contexte… »), not a tag. */
const MAX_WORDS = 5;
/** What the model answers for a message without a subject (a greeting). */
const NO_TAG = '-';

const SYSTEM_PROMPT = 'Give a short tag naming what a request is about, like a label on a folder. Answer only the tag: one word if it ' +
  'can be said in one, two at most, lowercase, no punctuation, in the request\'s language. Name the thing worked on, not the action: ' +
  '"refonte du paywall de l’app" gives "paywall", "fix the login crash on Android" gives "login". If the request has no subject ' +
  `yet (a greeting, "are you there?") or you are unsure, answer ${NO_TAG}. Never answer with a sentence`;

/**
 * The prompt with the tags of the user's sections (shared/list-sections.ts), the one that fits answered as it is spelled,
 * and the user's rule (Preferences.autoTagRule), which wins when it applies.
 */
export function tagPrompt(rule: string, choices: readonly string[] = []): string {
  const sections = choices.length
    ? `. The user files their sessions in sections by these tags: ${choices.map((choice) => JSON.stringify(choice)).join(', ')}. ` +
      'When the request belongs to one of them, answer that tag exactly as written, whatever its length'
    : '';
  if (!rule) return `${SYSTEM_PROMPT}${sections}`;
  return `${SYSTEM_PROMPT}${sections}. The user's own rule for their tags follows. When it applies to the request, it wins over the above, ` +
    `capitals included; otherwise ignore it:\n${rule}`;
}

export function buildTagArgs(message: string, rule = '', choices: readonly string[] = []): string[] {
  return [
    '-p', '--no-session-persistence', '--model', 'haiku', '--output-format', 'json',
    '--setting-sources', 'project', '--strict-mcp-config', '--disable-slash-commands', '--system-prompt', tagPrompt(rule, choices),
    '--', `Request:\n${message.slice(0, MAX_MESSAGE)}`,
  ];
}

const plainWords = (text: string) => text.replace(/[^\p{L}\p{N}\s-]/gu, ' ').split(/\s+/).filter((word) => word && word !== NO_TAG);

/** The tag of `choices` the answer names, whatever its case, accents or quotes. */
const chosenTag = (answer: string, choices: readonly string[]) => {
  const named = foldTag(plainWords(answer).join(' '));
  return named ? choices.find((choice) => foldTag(plainWords(choice).join(' ')) === named) : undefined;
};

/** The model's answer as a tag: two words at most, without quotes or punctuation; null for none. Capitals are kept only under the user's rule (a ticket key, « PROJ-1576 »). */
export function cleanTag(answer: string, keepCase = false): string | null {
  const words = plainWords(keepCase ? answer : answer.toLowerCase());
  if (words.length > MAX_WORDS) return null;
  const tag = words.slice(0, 2).join(' ').slice(0, MAX_TAG).trim();
  return tag || null;
}

/** The answer in the output of `claude -p --output-format json`. */
export function readTagOutput(output: string, keepCase = false, choices: readonly string[] = []): string | null {
  let result: unknown;
  try { result = JSON.parse(output); } catch { return null; }
  if (!isJson(result) || result.is_error) return null;
  const answer = asString(result.result);
  return chosenTag(answer, choices) ?? cleanTag(answer, keepCase);
}

export function createTagger(binary: ClaudeBinary, environment: NodeJS.ProcessEnv): Tagger {
  return (message, rule = '', choices = []) => new Promise((resolve) => {
    const child = spawn(...claudeCommand(binary.path, buildTagArgs(message, rule, choices)), { cwd: os.tmpdir(), env: environment, stdio: ['ignore', 'pipe', 'ignore'], detached: process.platform !== 'win32', windowsHide: true });
    let output = '';
    const limit = setTimeout(() => { signalTree(child.pid, 'SIGTERM'); resolve(null); }, TIME_LIMIT_MS);
    child.stdout.on('data', (chunk: Buffer) => { output += chunk.toString(); });
    child.on('close', () => { clearTimeout(limit); resolve(readTagOutput(output, Boolean(rule), choices)); });
    child.on('error', () => { clearTimeout(limit); resolve(null); });
  });
}
