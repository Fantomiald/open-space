// Which slash commands the palette offers, in which order. Pure functions.
import { EFFORTS, providerCan, type Effort, type InspectView, type ProviderCapability, type SlashCommand, type WorkerCli } from '../../shared/protocol.ts';
import { t } from '../i18n/index.ts';

/**
 * Built-in commands that make no sense when Claude Code is driven from this page (checked against the
 * commands reference, code.claude.com/docs/en/commands, and each one sent to claude -p 2.1.302):
 * - color: changes the terminal prompt bar, which does not exist here;
 * - heapdump: memory diagnostics, already hidden from Claude Code's own menu;
 * - fast: "not available in the Agent SDK";
 * - agents, extra-usage: removed and renamed (to /usage-credits); workflow-launch-exec: internal.
 * focus and rename are Open Space's own (OWN_COMMANDS), which replace Claude Code's.
 */
const UNUSABLE_HERE: ReadonlySet<string> = new Set(['color', 'heapdump', 'fast', 'agents', 'extra-usage', 'workflow-launch-exec']);

/** Commands Open Space answers with a view of its own in the session panel, instead of the text Claude Code gives -p. */
const NATIVE_VIEWS: Readonly<Record<string, InspectView>> = { mcp: 'mcp', context: 'context', usage: 'usage' };

/** The view a message asks for ("/mcp" alone), else null: only on Claude Code, which has them. */
export const nativeView = (text: string, provider?: WorkerCli | 'claude'): InspectView | null => (providerCan(provider, 'views') ? NATIVE_VIEWS[/^\/([\w-]+)$/.exec(text.trim())?.[1] ?? ''] ?? null : null);

/** The values a command takes, offered once its name is typed: without one, Claude Code only answers "Usage: …". */
const OPTIONS: Readonly<Record<string, readonly string[]>> = {
  effort: ['low', 'medium', 'high', 'xhigh', 'max', 'auto'],
  model: ['default', 'opus', 'sonnet', 'haiku', 'fable', 'opusplan', 'opus[1m]', 'sonnet[1m]', 'fable[1m]'],
  advisor: ['fable', 'opus', 'sonnet', 'off'],
  'output-style': ['default', 'Proactive', 'Concise', 'Explanatory', 'Learning'],
};

/**
 * The values an argument hint lists, when its first group offers several: "[shape · audit|polish] [target]" gives
 * shape, audit, polish. A hint naming one thing ("<model>", "[target]") gives none.
 */
export function hintValues(hint: string): string[] {
  const group = /^[[<]([^\]>]*)/.exec(hint.trim())?.[1] ?? '';
  const values = group.split(/[|·]/).map((value) => value.trim()).filter((value) => /^[\w.:-]+$/.test(value));
  return values.length > 1 ? values : [];
}

/** The name to type: a plugin's skill by its short alias when it has one ("impeccable", not "impeccable:impeccable"). */
export const typedName = (command: SlashCommand) => command.aliases?.find((alias) => !alias.includes(':')) ?? command.name;

const answersTo = (command: SlashCommand, name: string) => command.name === name || !!command.aliases?.includes(name);

/** While `text` is a command with options and its value being typed ("/effort h"): the values to suggest, else none. */
function optionSuggestions(commands: readonly SlashCommand[], text: string): SlashCommand[] {
  const typing = /^\/(\S+) (\S*)$/.exec(text);
  if (!typing) return [];
  const hint = commands.find((command) => answersTo(command, typing[1]))?.argumentHint;
  const values = OPTIONS[typing[1]] ?? (hint ? hintValues(hint) : []);
  const words = t.common.commandOptions as Readonly<Record<string, Readonly<Record<string, string>> | undefined>>;
  return values.filter((value) => value.toLowerCase().startsWith(typing[2].toLowerCase()))
    .map((value) => ({ name: `${typing[1]} ${value}`, description: words[typing[1]]?.[value] }));
}

/** Internal commands (`__name`) and MCP prompts (`mcp__server__prompt`) are not meant to be typed. */
export const isOffered = (command: SlashCommand) => !command.name.startsWith('__') && !command.name.startsWith('mcp__') && !UNUSABLE_HERE.has(command.name);

/** A plugin's command ("plugin:command"): the user's own tools, offered before Claude Code's. */
const isPlugin = (command: SlashCommand) => command.name.includes(':');

function matches(command: SlashCommand, words: string[]) {
  const text = `${command.name} ${command.description ?? ''}`.toLowerCase();
  return words.every((word) => text.includes(word));
}

/**
 * How well a command's name fits what is typed: the name itself, then a name (or a plugin command's own part, after
 * "plugin:") starting with it, then one containing it, then a match in the description only.
 */
function closeness(command: SlashCommand, word: string) {
  const name = command.name.toLowerCase();
  if (!word || name === word) return 0;
  if (name.startsWith(word) || name.split(':').pop()!.startsWith(word)) return 1;
  return name.includes(word) ? 2 : 3;
}

/** The offered commands matching `query` (every word, in the name or the description): the closest names first, the plugins' first among equals. */
export function findCommands(commands: readonly SlashCommand[], query: string): SlashCommand[] {
  const words = query.trim().toLowerCase().split(/\s+/).filter(Boolean);
  const found = commands.filter((command) => isOffered(command) && matches(command, words));
  const ordered = [...found.filter(isPlugin), ...found.filter((command) => !isPlugin(command))];
  return ordered.map((command, index) => ({ command, index, closeness: closeness(command, words[0] ?? '') }))
    .sort((a, b) => a.closeness - b.closeness || a.index - b.index).map(({ command }) => command);
}

/**
 * Open Space's own commands, done by the page (src/command/ownCommands.ts) instead of Claude Code: those it only takes
 * in a terminal, and those Open Space has a button for. `argument`: what follows the name ('none': the command alone);
 * `session`: it acts on a session, so the search palette offers it only for one.
 */
const OWN_COMMANDS = {
  btw: { argument: 'required', session: true, needs: 'aside' },
  tag: { argument: 'optional', session: true },
  'session-tag': { argument: 'none', session: true },
  rename: { argument: 'optional', session: true },
  plan: { argument: 'optional', session: true },
  review: { argument: 'optional', session: true, needs: 'slashCommands' },
  copy: { argument: 'optional', session: true },
  export: { argument: 'none', session: true },
  diff: { argument: 'none', session: true },
  cost: { argument: 'none', session: true, needs: 'views' },
  fork: { argument: 'none', session: true, aliases: ['branch'], needs: 'duplicate' },
  'remote-control': { argument: 'none', session: true, aliases: ['rc'], needs: 'remote' },
  stop: { argument: 'none', session: true },
  secret: { argument: 'optional', session: true, aliases: ['secrets', 'key', 'cle'] },
  resume: { argument: 'none', session: false },
  focus: { argument: 'none', session: false },
  stats: { argument: 'none', session: false },
  status: { argument: 'none', session: false },
  theme: { argument: 'none', session: false },
  help: { argument: 'none', session: false },
  'release-notes': { argument: 'none', session: false },
  login: { argument: 'none', session: false },
  logout: { argument: 'none', session: false },
} satisfies Record<string, { argument: 'none' | 'optional' | 'required'; session: boolean; aliases?: string[]; needs?: ProviderCapability }>;
export type OwnName = keyof typeof OWN_COMMANDS;

const offeredTo = (command: object, provider?: WorkerCli | 'claude') => !('needs' in command) || providerCan(provider, command.needs as ProviderCapability);

const isOwnName = (name: string): name is OwnName => Object.hasOwn(OWN_COMMANDS, name);

/**
 * Open Space's commands (only those that need none when there is no session) before Claude Code's, which they replace.
 * `searchKeys`: the search's shortcut as shown, which /help tells.
 */
export function withOwnCommands(commands: readonly SlashCommand[], inSession: boolean, searchKeys: string, provider?: WorkerCli | 'claude'): SlashCommand[] {
  const words = t.common.ownCommands;
  const own = Object.entries(OWN_COMMANDS).filter(([, command]) => (inSession || !command.session) && offeredTo(command, provider))
    .map(([name, command]): SlashCommand => {
      const { description, ...more } = words[name as OwnName];
      return { name, ...more, description: typeof description === 'function' ? description(searchKeys) : description, ...('aliases' in command ? { aliases: command.aliases } : {}) };
    });
  return [...own, ...(providerCan(provider, 'slashCommands') ? commands.filter((command) => !isOwnName(command.name)) : [])];
}

/**
 * The commands of a session on an agent: the agent's own first, as a plugin's come first under Claude Code (else Open
 * Space's own fill the suggestions and push them out), those named like one of `base` hidden by it.
 */
export function sessionCommands(base: readonly SlashCommand[], agent: readonly SlashCommand[] | undefined): readonly SlashCommand[] {
  if (!agent?.length) return base;
  return [...agent.filter((command) => !base.some((each) => each.name === command.name)), ...base];
}

/** An Open Space command typed alone or with what it takes ("/tag front", "/focus"), else null: the text goes to Claude Code. */
export function ownCommand(text: string, provider?: WorkerCli | 'claude'): { name: OwnName; argument: string } | null {
  const [, typed, argument = ''] = /^\/(\S+)(?:\s+([\s\S]*))?$/.exec(text.trim()) ?? [];
  const name = typed && Object.entries(OWN_COMMANDS).find(([own, command]) => own === typed || ('aliases' in command && command.aliases.includes(typed)))?.[0];
  if (!name || !isOwnName(name) || !offeredTo(OWN_COMMANDS[name], provider)) return null;
  const takes = OWN_COMMANDS[name].argument;
  if ((takes === 'none' && argument) || (takes === 'required' && !argument.trim())) return null;
  return { name, argument: argument.trim() };
}

/** While `text` is a command name being typed ("/ki", before any space): the commands to suggest, else none. */
export function commandSuggestions(commands: readonly SlashCommand[], text: string): SlashCommand[] {
  const typing = /^\/(\S*)$/.exec(text);
  return typing ? findCommands(commands, typing[1]) : optionSuggestions(commands, text);
}

/**
 * What "/model <name>" or "/effort <level>" asks for ('' : the default), else null: Open Space changes the session
 * itself, so that it keeps the choice when its process is launched again. "/effort auto" is the default effort.
 */
export function tuning(text: string, provider?: WorkerCli | 'claude'): { model: string } | { effort: Effort | '' } | null {
  const [, command, value] = /^\/(model|effort)\s+(\S+)$/.exec(text.trim()) ?? [];
  if (command === 'effort' && !providerCan(provider, 'effort')) return null;
  if (command === 'model') return { model: value === 'default' ? '' : value };
  if (command === 'effort' && value === 'auto') return { effort: '' };
  if (command === 'effort' && (EFFORTS as readonly string[]).includes(value)) return { effort: value as Effort };
  return null;
}

/**
 * The command being typed where the caret is, at the start of the message or after a space in the middle of it
 * ("fais-le avec /impec", "/impeccable po"): where it starts and its text, else null.
 */
export function commandAt(text: string, caret: number): { start: number; typed: string } | null {
  const match = /(?:^|\s)(\/\S*(?: \S*)?)$/.exec(text.slice(0, caret));
  if (!match) return null;
  // "/a b" mid-sentence is a value only when "/a" is the whole first word (see optionSuggestions)
  return { start: caret - match[1].length, typed: match[1] };
}

/** The question of a "/btw <question>" message (empty when there is none yet), or null for any other message. */
export function asideQuestion(text: string): string | null {
  const match = /^\/btw(?:\s+([\s\S]*))?$/.exec(text.trim());
  return match ? (match[1] ?? '').trim() : null;
}
