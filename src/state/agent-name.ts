import { providerName, type Preferences, type WorkerCli } from '../../shared/protocol.ts';
import { t } from '../i18n/index.ts';

/** An agent's name on the page: an added one by the name it was given, else « Agent perso » in the page's language. */
export const agentName = (cli: WorkerCli | 'claude', preferences?: Pick<Preferences, 'agents'>): string => providerName(cli, preferences, t.common.accounts.agents.custom);
