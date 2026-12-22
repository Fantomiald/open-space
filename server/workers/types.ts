import type { ImageFailure, ImageUpload, ToolOutput, WorkerCli, WorkerKind } from '../../shared/protocol.ts';
import type { PictureRef } from './pictures.ts';

/** What a review looks at: the work not committed yet (untracked files included), a branch against a base, or one commit. */
export type WorkerScope = { uncommitted: true } | { base: string } | { commit: string };

/** One thing a worker did, in the shape the registry writes into its session's thread. */
export type WorkerEvent =
  | { t: 'act'; id: string; tool: string; detail: string }
  /** `pictures`: where the pictures the call made are (an image generation), resolved by the run before it ends */
  | { t: 'act_done'; id: string; ok: boolean; output?: ToolOutput; pictures?: PictureRef[] }
  /** a picture an image run made, read and checked (server/workers/pictures.ts): the registry keeps it and shows it */
  | { t: 'picture'; picture: ImageUpload }
  | { t: 'say'; text: string }
  /** the run is over: `text` is its report */
  /** `capped`: stopped because it spent `maxCostUsd` */
  | { t: 'end'; ok: boolean; text: string; error?: string; cause?: ImageFailure['cause']; files: string[]; denied: number; cost?: { amount: number; currency: string }; capped?: true };

/**
 * `prompt`: the whole prompt, its diff included, instead of the one made from `task` and `scope` (a pre-review);
 * `maxCostUsd`: the run stops once the agent says it spent that many dollars (an agent that says nothing is not held).
 */
export interface WorkerRunOptions { cwd: string; kind: WorkerKind; task: string; model?: string; scope: WorkerScope; prompt?: string; maxCostUsd?: number }

export interface WorkerRun { events: AsyncIterable<WorkerEvent>; stop(): void }

export interface WorkerDriver { cli: WorkerCli; run(options: WorkerRunOptions): WorkerRun }
