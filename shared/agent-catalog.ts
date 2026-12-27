/** An agent of the ACP registry Snowkite knows how to start, once its program is on this computer. */
export interface CatalogAgent {
  id: string;
  name: string;
  /** its launch line, as the custom agent's (shared/custom-command.ts) */
  command: string;
  site: string;
  /** what installs it, when its maker gives one line for it */
  install?: { unix: string; windows?: string };
  /** whether public/agents holds its logo */
  logo?: true;
}
