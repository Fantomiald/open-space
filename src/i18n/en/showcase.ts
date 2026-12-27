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
      '2.14': {
        title: 'Your sessions in tabs',
        items: {
          tabs: { title: 'Open sessions as tabs', text: 'All your sessions in one bar, sorted by section. Choose between windows and tabs in the settings.' },
          next: { title: 'The next one waiting for you', text: '⌘J, or Ctrl+J, opens the next session waiting for your answer. A setting can also open it as soon as you have answered.' },
          rail: { title: 'A rail of your own', text: 'Drag your pinned mods into the order you want, and right-click to hide the pages you don’t use.' },
          simulator: { title: 'Time left on a launch', text: 'The simulator says how long is left, from the last launches of the same app.' },
          icons: { title: '84 more icons for mods', text: 'Look for a word in the mod’s settings: ticket, cart, coffee…' },
        },
      },
    },
    actions: { automata: 'Open automatons', mods: 'See my mods', tools: 'Plug in my tools', settings: 'Open the setting', liveSessions: 'Open the setting', sessionTabs: 'Switch to tabs', dashboards: 'Open dashboards', keys: 'Open keys', accounts: 'Open accounts', devices: 'Link a device', shortcuts: 'Open shortcuts', look: 'Pick a theme', pipelines: 'Open pipelines', connections: 'Open connections' },
  },
};
