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
      '3.1': {
        title: 'Show the agent what you want changed',
        items: {
          element: { title: 'An element of the page in your message', text: 'In a session’s browser, click an element of your page: the agent gets its picture and its description, and you say what to change.' },
          resume: { title: 'Work that was cut goes on', text: 'Snowkite stopped in the middle of something? At the next start, your sessions and pipelines go on.' },
          forges: { title: 'GitHub and GitLab as mods', text: 'What waits for you in every repository: pull requests to review, your own, and your issues. A session opens in the right folder.' },
          servers: { title: 'Your servers in sight', text: 'Each server a session started shows its port, and stops in one click. Run the project’s commands from Tools.' },
          files: { title: 'Find and compare faster', text: 'Open a file by its name, search the whole project or the terminal, and compare in two columns.' },
        },
      },
    },
    actions: { automata: 'Open automatons', mods: 'See my mods', tools: 'Plug in my tools', settings: 'Open the setting', liveSessions: 'Open the setting', sessionTabs: 'Switch to tabs', dashboards: 'Open dashboards', keys: 'Open keys', accounts: 'Open accounts', devices: 'Link a device', shortcuts: 'Open shortcuts', look: 'Pick a theme', pipelines: 'Open pipelines', connections: 'Open connections' },
  },
};
