import { useMemo } from 'react';
import { effortsOf, speedOption } from '../../shared/agent-options.ts';
import { EFFORTS, providerCan, type Effort, type WorkerCli, type WorkerOption } from '../../shared/protocol.ts';
import { useSessions } from './sessions.ts';

const NONE: readonly WorkerOption[] = [];

export function useRunOptions(provider: WorkerCli | 'claude' | '' | undefined): { efforts: readonly Effort[]; fast: boolean } {
  const agent = provider && provider !== 'claude' ? provider : undefined;
  const options = useSessions((s) => (agent ? s.workerDetails[agent]?.options : undefined)) ?? NONE;
  return useMemo(() => (agent
    ? { efforts: effortsOf(options), fast: !!speedOption(options) }
    : { efforts: providerCan(agent, 'effort') ? EFFORTS : [], fast: providerCan(agent, 'fastMode') }), [agent, options]);
}
