// The sessions an automaton's run or a pipeline's agent starts with create_session (SpawnedPolicy, shared/triggers.ts):
// who decides what becomes of them, whether one may rest now, and which one a session may put to rest itself.
import type { SessionInfo } from '../shared/protocol.ts';
import { DEFAULT_SPAWNED, type SpawnedPolicy, UNSET_SPAWNED } from '../shared/triggers.ts';

/**
 * What becomes of a session that `caller` starts: its trigger's choice for a run, its pipeline's for an agent, kept as
 * any session otherwise (started by the user's own session, a bot or the external program).
 */
export function spawnedPolicy(caller: Pick<SessionInfo, 'trigger' | 'team'> | undefined, choices: { trigger?: (id: string) => SpawnedPolicy | undefined; run?: (id: string) => SpawnedPolicy | undefined }): SpawnedPolicy {
  if (caller?.trigger) return choices.trigger?.(caller.trigger.id) ?? DEFAULT_SPAWNED;
  if (caller?.team) return choices.run?.(caller.team.runId) ?? UNSET_SPAWNED;
  return 'keep';
}

type RestView = Pick<SessionInfo, 'restWhenDone' | 'state' | 'resting' | 'permissions' | 'queued' | 'subagents' | 'background' | 'pending' | 'remoteSession' | 'scheduled' | 'pausedUntil'>;

/**
 * Whether a session meant to rest once done may rest now: it waits for a message, with nothing asked of the user,
 * nothing queued or left pending (set_pending), and nothing its process still holds (sub-agents, background work, a
 * wake-up, Remote Control), nor a pause of the usage limit to resume from.
 */
export function mayRestWhenDone(info: RestView): boolean {
  return !!info.restWhenDone && info.state === 'wait' && !info.resting && info.permissions.length === 0 && !info.queued?.length
    && info.subagents.length === 0 && !info.background?.length && !info.pending?.length && !info.remoteSession && !info.scheduled && info.pausedUntil === undefined;
}

/** Why `caller` may not put `target` to rest (rest_session from a session), or null: only a session it started itself. */
export function restRefusal(caller: string, target: Pick<SessionInfo, 'id' | 'spawnedBy'> | undefined): 'unknown' | 'notYours' | null {
  if (!target) return 'unknown';
  return target.spawnedBy === caller && target.id !== caller ? null : 'notYours';
}
