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
      '3.4': {
        title: 'Your agents always in sight',
        items: {
          notch: { title: 'In the notch of your Mac', text: 'The notch of your Mac says who is working and who waits for you. Allow, answer or start a session without leaving your app. Without a notch, it is a small pill.' },
          memory: { title: 'One memory for all your agents', text: 'Claude, Codex and Gemini follow the same rules and keep the same notes on a project. Read and correct them in the settings.' },
          recruit: { title: 'An agent that recruits', text: 'In a pipeline, an agent splits the work, then picks how many agents it takes and their model. What comes next waits for all of them.' },
          icon: { title: 'Pick your icon', text: 'On a Mac, five icons for the Dock: Dark, Light, Graphite, Midnight and Ember.' },
          blocks: { title: 'Each column in its own block', text: 'The list, each session, the pipelines and the settings have their own frame: you see where one ends and the next begins.' },
        },
      },
    },
    actions: { automata: 'Open automations', mods: 'See my mods', tools: 'Plug in my tools', settings: 'Open the setting', liveSessions: 'Open the setting', sessionTabs: 'Switch to tabs', dashboards: 'Open dashboards', keys: 'Open keys', accounts: 'Open accounts', devices: 'Link a device', shortcuts: 'Open shortcuts', look: 'Pick a theme', pipelines: 'Open pipelines', connections: 'Open connections', notch: 'Open the setting', memory: 'Open the memory' },
  },
};
