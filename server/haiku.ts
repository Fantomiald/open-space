import { spawn } from 'node:child_process';
import os from 'node:os';
import { claudeCommand, type ClaudeBinary } from './claude-process.ts';
import { asString, isJson } from './json.ts';
import { signalTree } from './process-tree.ts';

const TIME_LIMIT_MS = 30_000;

export const haikuArgs = (systemPrompt: string, message: string): string[] => [
  '-p', '--no-session-persistence', '--model', 'haiku', '--output-format', 'json',
  '--setting-sources', 'project', '--strict-mcp-config', '--disable-slash-commands', '--system-prompt', systemPrompt,
  '--', message,
];

export function readHaikuAnswer(output: string): string | null {
  let result: unknown;
  try { result = JSON.parse(output); } catch { return null; }
  return !isJson(result) || result.is_error ? null : asString(result.result);
}

export const askHaiku = (binary: ClaudeBinary, environment: NodeJS.ProcessEnv, args: string[]): Promise<string | null> => new Promise((resolve) => {
  const child = spawn(...claudeCommand(binary.path, args), { cwd: os.tmpdir(), env: environment, stdio: ['ignore', 'pipe', 'ignore'], detached: process.platform !== 'win32', windowsHide: true });
  let output = '';
  const limit = setTimeout(() => { signalTree(child.pid, 'SIGTERM'); resolve(null); }, TIME_LIMIT_MS);
  child.stdout.on('data', (chunk: Buffer) => { output += chunk.toString(); });
  child.on('close', () => { clearTimeout(limit); resolve(output); });
  child.on('error', () => { clearTimeout(limit); resolve(null); });
});
