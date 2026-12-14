// What every worker CLI adapter (codex.ts, agy.ts) turns its output into, and how a run is driven (run.ts).
import type { ToolOutput, WorkerCli, WorkerKind } from '../../shared/protocol.ts';

/** What a review looks at: the work not committed yet (untracked files included), a branch against a base, or one commit. */
export type WorkerScope = { uncommitted: true } | { base: string } | { commit: string };

/** One thing a worker did, in the shape the registry writes into its session's thread. */
export type WorkerEvent =
  | { t: 'act'; id: string; tool: string; detail: string }
  | { t: 'act_done'; id: string; ok: boolean; output?: ToolOutput }
  | { t: 'say'; text: string }
  /** the files it changed, relative to its folder */
  | { t: 'files'; paths: string[] }
  /** how many commands its CLI refused to run */
  | { t: 'denied'; count: number }
  /** the run is over: `text` is its report */
  | { t: 'end'; ok: boolean; text: string; error?: string; tokens: number };

export interface WorkerRunOptions { cwd: string; kind: WorkerKind; task: string; model?: string; scope: WorkerScope; diff?: string }

export interface WorkerRun { events: AsyncIterable<WorkerEvent>; stop(): void }

export interface WorkerDriver { cli: WorkerCli; run(options: WorkerRunOptions): WorkerRun }

/** The start of `text`, at most `max` characters, with an ellipsis when it was cut. */
export const clip = (text: string, max: number) => (text.length > max ? `${text.slice(0, max)}…` : text);
