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
      '2.9': {
        title: 'Your pull request, without leaving Atrium',
        items: {
          git: { title: 'The Git panel', text: 'Beside the session: what changed, the commit, the push, then the PR with its CI and comments. One click asks the agent to fix them.' },
          tools: { title: 'Sign in once, for every agent', text: 'Linear, Jira, Notion, Sentry and more: sign in once, and the tool works with Claude, Codex, Gemini and the others.' },
          accounts: { title: 'Two companies, two accounts', text: 'The same tool can have several connections. You choose which account or agent opens which.' },
          mods: { title: 'Mods ready to install', text: 'Kanban, costs, Jira, Linear, Sentry. Or describe the screen you want, and an agent builds it.' },
          mentions: { title: '@ a tool', text: 'Type @Linear or @Sentry in a message: the agent knows which one to use.' },
        },
      },
    },
    actions: { automata: 'Open automatons', mods: 'See my mods', tools: 'Plug in my tools', settings: 'Open the setting', liveSessions: 'Open the setting', dashboards: 'Open dashboards', keys: 'Open keys', accounts: 'Open accounts', devices: 'Link a phone', shortcuts: 'Open shortcuts', look: 'Pick a theme', pipelines: 'Open pipelines', connections: 'Open connections' },
  },
};
