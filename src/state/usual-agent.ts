import { agentOn, type Preferences, type WorkerSignIn } from '../../shared/protocol.ts';
import { crewAgent } from '../../shared/teams.ts';
import { agentClis, newSessionProvider, type WorkerCli } from '../../shared/providers.ts';

interface Home { preferences: Preferences; workerStatus: Partial<Record<WorkerCli, WorkerSignIn>>; claude: { found?: boolean } | null }

/** The agent that works when nobody says which, as the server picks it for a new session. */
export const usualAgent = ({ preferences, workerStatus, claude }: Home): WorkerCli | 'claude' =>
  newSessionProvider(preferences, agentClis(preferences).filter((cli) => workerStatus[cli] === 'ready' && agentOn(cli, preferences)), claude?.found !== false);

/** The model of the settings, which is one of Claude's: none for another agent, which has its own. */
export const usualModel = (home: Home): string => (usualAgent(home) === 'claude' ? home.preferences.model : '');

/** The agent the lead or a step of a pipeline works on. `library`: the model of its agent of the library. */
export const crewAgentOf = (chosen: Parameters<typeof crewAgent>[0], home: Home, library = ''): WorkerCli | 'claude' =>
  crewAgent({ ...chosen, model: chosen.model || library }, usualAgent(home), home.claude?.found !== false);
