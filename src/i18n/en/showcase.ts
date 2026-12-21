import type { Dictionary } from '../index.ts';

export const showcase: Dictionary['showcase'] = {
  whatsNew: {
    title: 'What’s new',
    kicker: (version: string) => `Atrium ${version}`,
    fresh: 'New',
    history: 'Previous versions',
    back: 'Back to what’s new',
    onGitHub: 'On GitHub',
    close: 'Close',
    reopen: 'See what’s new',
    releases: {
      '2.3': {
        title: 'Claude, Codex, Gemini: you choose',
        items: {
          agents: { title: 'Each session on the agent you want', text: 'Codex, Gemini, Kimi, OpenCode or your own ACP agent: they sit in the same list as your Claude accounts, in each session’s menu.' },
          handoff: { title: 'Switch agents, keep the thread', text: 'The agent taking over gets what was said before it. Claude finds its own conversation when it comes back.' },
          limit: { title: 'Claude’s limit no longer stops everything', text: 'A stopped session can go on with another agent, then come back to Claude.' },
          local: { title: 'Models on your computer', text: 'Claude Code also runs on a local model, with Ollama or LM Studio.' },
        },
        thanks: 'Thanks to gcazin and JbPons for this release.',
      },
    },
    actions: { automata: 'Open automatons', mods: 'See my mods', settings: 'Open the setting', dashboards: 'Open dashboards', keys: 'Open keys', accounts: 'Open accounts', devices: 'Link a phone', shortcuts: 'Open shortcuts', look: 'Pick a theme', pipelines: 'Open pipelines', connections: 'Open connections' },
  },
};
