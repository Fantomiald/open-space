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
      '3.6': {
        title: 'All your agents, live',
        items: {
          swarm: { title: 'The Swarm page', text: 'Your pipelines, your sessions and their sub-agents work before your eyes, around the logo. One click opens the conversation, and you reply while the others keep going.' },
          keys: { title: 'Tabs from the keyboard', text: '⌘T for a new request, ⌘W to close, ⌘⇧T to reopen, ⌘1 to ⌘9 to go from one to another. Ctrl instead of ⌘ on Windows and Linux.' },
          rename: { title: 'Rename a tab', text: 'Double-click the tab. A name too long for it runs to its end under the pointer.' },
          point: { title: 'Show an element of the simulator', text: 'Click a button or a text on the screen: your agent knows which one you mean, as in the browser.' },
          icons: { title: 'Clearer icons', text: 'Those of the rail all weigh the same, and each side panel has its own.' },
        },
      },
    },
    actions: { swarm: 'Open Swarm', automata: 'Open automations', mods: 'See my mods', tools: 'Plug in my tools', settings: 'Open the setting', liveSessions: 'Open the setting', sessionTabs: 'Switch to tabs', dashboards: 'Open dashboards', keys: 'Open keys', accounts: 'Open accounts', devices: 'Link a device', shortcuts: 'Open shortcuts', look: 'Pick a theme', pipelines: 'Open pipelines', connections: 'Open connections', notch: 'Open the setting', memory: 'Open the memory' },
  },
};
