import { providerName, type WorkerCli } from '../../shared/protocol.ts';
import { t } from '../i18n/index.ts';

/** An agent's name on the page: the custom agent by its owner's name, else « Agent perso » in the page's language, never "Custom". */
export const agentName = (cli: WorkerCli | 'claude', preferences?: { customName?: string }): string => providerName(cli, preferences, t.common.accounts.agents.custom);
