// The one way a script runs, for a step of a pipeline and for a trigger. Its folder and its keys are checked at each run,
// the keys go in the environment and the input on stdin (never in the command's text), and what it wrote comes back with
// those keys masked. The command itself runs like a "!" command (server/shell.ts), with a time limit of its own.
import { stripVTControlCharacters } from 'node:util';
import { maskKnown } from '../shared/redact.ts';
import { MAX_SCRIPT_OUTPUT, type Script, type ScriptOutcome } from '../shared/scripts.ts';
import type { SecretEntry } from '../shared/secrets.ts';
import type { ShellRunner } from './shell.ts';

/** Whose script runs, which says what keys it may have: a trigger's, or a pipeline run's. */
export type ScriptOwner = { kind: 'trigger'; id: string } | { kind: 'run'; id: string };

/** `keys`: names only, their values are asked for at each run. `signal` stops the script and what it started. */
export type ScriptRequest = Script & { cwd: string; input?: string; signal?: AbortSignal; owner: ScriptOwner };

/** `output`: both streams as they came; `stdout` apart. */
export type ScriptResult = ScriptOutcome & { stdout: string };

export type RunScript = (request: ScriptRequest) => Promise<ScriptResult>;

/** Nothing was started: the folder is not allowed, or a key the script asks for (`key`) is not there. */
export class ScriptRefused extends Error {
  readonly reason: 'folder' | 'key';
  readonly key?: string;

  constructor(reason: 'folder' | 'key', message: string, key?: string) {
    super(message);
    this.reason = reason;
    this.key = key;
  }
}

export interface ScriptsOptions {
  runShell: ShellRunner;
  /** the real path of a folder of the allowed roots, otherwise null (server/paths.ts) */
  allowedFolder: (cwd: string) => string | null;
  /** the saved keys this owner may use in this folder; more than the names asked for is fine */
  keysOf: (owner: ScriptOwner, names: readonly string[], cwd: string) => readonly SecretEntry[];
}

/** The longest a key can be written in a text: as it is, in an address, in a JSON string or in base64 (shared/redact.ts). */
const writtenLength = (value: string) => Math.max(encodeURIComponent(value).length, JSON.stringify(value).length, Math.ceil(Buffer.byteLength(value) / 3) * 4);

/** What may be kept and shown of a stream: no control sequence, none of the keys, the last characters. */
function clean(text: string, keys: readonly string[]): string {
  const masked = maskKnown(stripVTControlCharacters(text), keys);
  // the runner cut the start of a long output ("…"), maybe inside a key: what is left of that one goes too. After the
  // masking, so that this cut cannot split a whole key
  const from = keys.length && text.startsWith('…') ? Math.max(...keys.map(writtenLength)) : 0;
  return masked.slice(from).slice(-MAX_SCRIPT_OUTPUT);
}

export function createScripts({ runShell, allowedFolder, keysOf }: ScriptsOptions) {
  const quitting = new AbortController();
  const running = new Set<Promise<ScriptResult>>();

  /** The keys the script asks for, as environment variables; throws when one is missing, naming it and never a value. */
  function environmentOf({ owner, keys }: ScriptRequest, folder: string): Record<string, string> {
    const saved = keys.length ? keysOf(owner, keys, folder) : [];
    return Object.fromEntries(keys.map((name) => {
      const value = saved.find((entry) => entry.name === name)?.value;
      // a NUL character cannot be in a variable, and Node's error for it would quote the value
      if (!value || value.includes('\0')) throw new ScriptRefused('key', `The script needs the key ${name}, and there is none to give it.`, name);
      return [name, value];
    }));
  }

  async function execute(request: ScriptRequest, signal: AbortSignal): Promise<ScriptResult> {
    const folder = allowedFolder(request.cwd);
    if (!folder) throw new ScriptRefused('folder', `The script's folder is gone or not one of the allowed folders: ${request.cwd}`);
    const env = environmentOf(request, folder);
    if (signal.aborted) return { code: null, ms: 0, output: '', stdout: '', stopped: true };
    const result = await runShell(request.command, folder, signal, { input: request.input ?? '', timeoutMs: request.minutes * 60_000, env });
    const keys = Object.values(env);
    const kept = { ms: result.ms, output: clean(result.output, keys), stdout: clean(result.stdout, keys) };
    // a script that was stopped has no exit code, even if it then exited by itself: 0 would read as a success
    if (result.timedOut) return { ...kept, code: null, timedOut: true };
    if (result.stopped) return { ...kept, code: null, stopped: true };
    return { ...kept, code: result.code };
  }

  return {
    run(request: ScriptRequest): Promise<ScriptResult> {
      const signal = AbortSignal.any([quitting.signal, ...(request.signal ? [request.signal] : [])]);
      const done = execute(request, signal);
      running.add(done);
      const forget = () => running.delete(done);
      done.then(forget, forget);
      return done;
    },
    /** Stops every running script and resolves once they ended; none starts after it (Atrium is quitting). */
    async stopAll(): Promise<void> {
      quitting.abort();
      await Promise.allSettled(running);
    },
  };
}
