import { agentClis, agentOn, type WorkerCli } from '../../shared/protocol.ts';
import { newSessionProvider } from '../../shared/providers.ts';
import { t } from '../i18n/index.ts';
import { useSessions } from '../state/sessions.ts';
import { agentName } from '../state/agent-name.ts';

/** The agents Snowkite found (signed in or not) and that are on, then the one a saved trigger or pipeline names even if it is gone or off. */
function useAgentChoices(chosen: WorkerCli | undefined) {
  const workerStatus = useSessions((s) => s.workerStatus);
  const preferences = useSessions((s) => s.preferences);
  const found = agentClis(preferences).filter((cli) => (workerStatus[cli] && agentOn(cli, preferences)) || cli === chosen);
  return { found, name: (cli: WorkerCli | 'claude') => agentName(cli, preferences) };
}

/** Whether a trigger or pipeline agent has any other agent to work on than Claude Code. */
export function useOffersAgents(chosen: WorkerCli | undefined) {
  return useAgentChoices(chosen).found.length > 0;
}

/** What something new works on when nobody says: the user's own choice, else an agent that is ready. */
export function useUsualAgent(): WorkerCli | 'claude' {
  const workerStatus = useSessions((s) => s.workerStatus);
  const preferences = useSessions((s) => s.preferences);
  const claudeFound = useSessions((s) => s.claude?.found !== false);
  return newSessionProvider(preferences, agentClis(preferences).filter((cli) => workerStatus[cli] === 'ready' && agentOn(cli, preferences)), claudeFound);
}

/** Which agent runs work on: Claude (nothing saved) or one of the agents found. */
export function AgentSelect({ value, onChange }: { value: WorkerCli | undefined; onChange: (provider: WorkerCli | undefined) => void }) {
  const { found, name } = useAgentChoices(value);
  return (
    <select value={value ?? 'claude'} aria-label={t.composer.tune.provider} onChange={(e) => onChange(e.target.value === 'claude' ? undefined : (e.target.value as WorkerCli))}>
      {(['claude', ...found] as const).map((cli) => <option key={cli} value={cli}>{name(cli)}</option>)}
    </select>
  );
}

/** The agent of a pipeline's lead or step: the default one (nothing saved), Claude or another. */
export function CrewAgentSelect({ chosen, agent, onChange }: { chosen: WorkerCli | 'claude' | undefined; /** the one it works on */ agent: WorkerCli | 'claude'; onChange: (provider: WorkerCli | 'claude' | undefined) => void }) {
  const usual = useUsualAgent();
  const claudeFound = useSessions((s) => s.claude?.found !== false);
  const value = chosen ?? (agent === usual ? undefined : agent);
  const { found, name } = useAgentChoices(value === 'claude' ? undefined : value);
  const listed = claudeFound || value === 'claude' ? ['claude' as const, ...found] : found;
  return (
    <select value={value ?? ''} aria-label={t.composer.tune.provider} onChange={(e) => onChange((e.target.value || undefined) as WorkerCli | 'claude' | undefined)}>
      <option value="">{t.composer.tune.usualAgent(name(usual))}</option>
      {listed.map((cli) => <option key={cli} value={cli}>{name(cli)}</option>)}
    </select>
  );
}

/** The model of an agent: one of the models it listed, else a name typed (what a session does in its tune menu). */
export function AgentModel({ provider, value, onChange }: { provider: WorkerCli; value: string; onChange: (model: string) => void }) {
  const models = useSessions((s) => s.workerDetails[provider]?.models);
  if (models?.length) {
    return (
      <select value={value} aria-label={t.composer.tune.model} onChange={(e) => onChange(e.target.value)}>
        <option value="">{t.composer.tune.agentDefault}</option>
        {models.map((model) => <option key={model.id} value={model.id}>{model.name || model.id}</option>)}
        {value && !models.some((model) => model.id === value) && <option value={value}>{value}</option>}
      </select>
    );
  }
  return <input type="text" value={value} maxLength={80} placeholder={t.composer.tune.agentDefault} aria-label={t.composer.tune.model} autoComplete="off" spellCheck={false} onChange={(e) => onChange(e.target.value.trim())} />;
}
