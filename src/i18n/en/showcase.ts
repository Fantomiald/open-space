import type { Dictionary } from '../index.ts';

export const showcase: Dictionary['showcase'] = {
  whatsNew: {
    title: 'What’s new',
    kicker: (version: string) => `Snowkite ${version}`,
    fresh: 'New',
    history: 'Previous versions',
    back: 'Back to what’s new',
    onGitHub: 'On GitHub',
    close: 'Close',
    reopen: 'See what’s new',
    releases: {
      '3.3': {
        title: 'A new design',
        items: {
          today: { title: 'Your day at a glance', text: 'Every page now speaks the same language, and a new home page says what waits for you, what is running and what is done. The logo at the top left opens it.' },
          tabs: { title: 'Your tabs on a single bar', text: 'Tabs, tags, the pull request, Git and the tools fit on one line.' },
          sections: { title: 'Sections for your pipelines', text: 'File your pipelines and automatons like your sessions: right-click them, or drag them.' },
          lighter: { title: 'Runs that start lighter', text: 'A pipeline or an automaton can start without the Claude Code tools it does not need.' },
          mods: { title: 'Mods ready at once', text: 'GitHub, GitLab, Jira, Linear, Sentry and Costs open on their last data, then refresh.' },
        },
      },
    },
    actions: { automata: 'Open automatons', mods: 'See my mods', tools: 'Plug in my tools', settings: 'Open the setting', liveSessions: 'Open the setting', sessionTabs: 'Switch to tabs', dashboards: 'Open dashboards', keys: 'Open keys', accounts: 'Open accounts', devices: 'Link a device', shortcuts: 'Open shortcuts', look: 'Pick a theme', pipelines: 'Open pipelines', connections: 'Open connections' },
  },
};
