/**
 * The launch line of the custom agent (Preferences.customCommand), split the way a shell would but without running one:
 * leading NAME=value words are environment, then the program and its arguments. Quotes group words, nothing is expanded
 * ($VAR, ~ and * stay as typed) and an unquoted shell operator refuses the line.
 */
export interface CustomCommand { env: Record<string, string>; program: string; args: string[] }
export type CustomCommandError = 'empty' | 'operator' | 'unclosed' | 'noProgram';
export type CustomCommandResult = { ok: true; command: CustomCommand } | { ok: false; error: CustomCommandError };

export const MAX_CUSTOM_COMMAND = 1000;
const OPERATORS = new Set(['|', '&', ';', '<', '>', '(', ')', '`', '\n', '\r']);
const ASSIGNMENT = /^([A-Za-z_][A-Za-z0-9_]*)=([\s\S]*)$/;

/** Words of the line: [text, quoted]. Backslash only escapes a space, a quote or a backslash, so a Windows path stays as typed in single quotes. */
function words(line: string): { words: string[]; error?: CustomCommandError } {
  const found: string[] = [];
  let current = '';
  let started = false;
  let quote: '"' | "'" | null = null;
  for (let index = 0; index < line.length; index++) {
    const char = line[index];
    if (quote === "'") {
      if (char === "'") quote = null;
      else current += char;
      continue;
    }
    if (quote === '"') {
      const next = line[index + 1];
      if (char === '\\' && (next === '"' || next === '\\')) { current += next; index++; } else if (char === '"') quote = null;
      else current += char;
      continue;
    }
    if (char === '"' || char === "'") { quote = char; started = true; continue; }
    if (OPERATORS.has(char) || (char === '$' && line[index + 1] === '(')) return { words: found, error: 'operator' };
    if (char === '\\' && [' ', '"', "'", '\\'].includes(line[index + 1] ?? '')) { current += line[index + 1]; started = true; index++; continue; }
    if (char === ' ' || char === '\t') {
      if (started || current) { found.push(current); current = ''; started = false; }
      continue;
    }
    current += char;
  }
  if (quote) return { words: found, error: 'unclosed' };
  if (started || current) found.push(current);
  return { words: found };
}

export function parseCustomCommand(line: string): CustomCommandResult {
  const trimmed = line.trim();
  if (!trimmed) return { ok: false, error: 'empty' };
  const split = words(trimmed);
  if (split.error) return { ok: false, error: split.error };
  const env: Record<string, string> = {};
  let index = 0;
  for (; index < split.words.length; index++) {
    const assignment = ASSIGNMENT.exec(split.words[index]);
    if (!assignment) break;
    env[assignment[1]] = assignment[2];
  }
  const [program, ...args] = split.words.slice(index);
  if (!program) return { ok: false, error: 'noProgram' };
  return { ok: true, command: { env, program, args } };
}
